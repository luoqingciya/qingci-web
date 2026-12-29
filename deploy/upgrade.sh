#!/usr/bin/env bash
# 由三个 Docker 升级入口加载。作用域只限当前部署、对应服务和可确认版本的资源。
# 旧版取自正在运行的容器，部署包解开时 VERSION 已经是目标版。
source ./deploy/ops.sh
qc_dc() { docker compose --env-file "$env_file" "${QC_COMPOSE[@]}" "$@"; }
qc_warn() { printf '[WARN] %s\n' "$*" >&2; }
qc_stable() { [[ "$1" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; }
qc_older() {
  qc_stable "$1" && qc_stable "$2" && [[ "$1" != "$2" ]] &&
    [[ $(printf '%s\n' "$1" "$2" | LC_ALL=C sort -V | head -1) == "$1" ]]
}
qc_expired() { [[ "$1" != "$previous" ]] && qc_older "$1" "$target"; }

qc_volume() {
  docker inspect -f "{{range .Mounts}}{{if eq .Destination \"$2\"}}{{.Name}}{{end}}{{end}}" "$1"
}

qc_mysql_volume() {
  local id
  id=$(qc_container mysql) || return 1
  [[ -n "$id" ]] || { qc_warn '内置 MySQL 未运行，无法校验原数据卷'; return 1; }
  qc_volume "$id" /var/lib/mysql
}
qc_container() {
  if [[ $action == restore || $action == rollback ]]; then qc_dc ps -aq "$1"
  else qc_dc ps -q "$1"; fi
}

# 升级快照独立于手动备份。分容器外部数据库仍沿用数据库服务自身的备份机制。
qc_snapshot() (
  local version=$1 cid=$2 dest=$3 service sql_cid='' files=() i data_dir=/app
  [[ -n "$dest" && "${dest%/*}" == "$backup_root" && -d "$dest" && ! -L "$dest" ]] || exit 1
  # 失败时仅丢弃本次新建目录中的未完成文件，不轮换任何已有快照。
  trap 'qc_warn "未能完成 $version 的升级快照"
    rm -f -- "$dest"/{version,volume,images,verified,failed,config.tar.gz,volume-files.tar.gz,mysql.sql.gz,SHA256SUMS}
    rmdir -- "$dest"' EXIT
  printf '%s\n' "$version" >"$dest/version"
  printf '%s\n' "$volume" >"$dest/volume"
  for service in "${services[@]}"; do
    if [[ "$version" == "$active" && -n "${new_ids[$service]:-}" ]]; then
      printf '%s %s\n' "$service" "${new_ids[$service]}"
    else
      printf '%s %s\n' "$service" "${old_ids[$service]}"
    fi
  done > "$dest/images"
  for ((i=1; i<${#QC_COMPOSE[@]}; i+=2)); do files+=("${QC_COMPOSE[i]}"); done
  tar -czf "$dest/config.tar.gz" -- "$env_file" "${files[@]}"
  if [[ "$mode" == allinone ]]; then
    sql_cid=$cid
    data_dir=/data
  elif [[ "$local_db" == 1 ]]; then
    sql_cid=$(qc_dc ps -q mysql)
    [[ -n "$sql_cid" ]] || { qc_warn '无法备份内置 MySQL'; return 1; }
  fi
  # 不归档正在写入的 MySQL 数据文件。早期版本可能尚未创建 Git 等功能目录。
  docker exec "$cid" sh -ec '
    cd "$1"
    set -- uploads
    if [ "$PWD" = /data ]; then set -- "$@" secrets.env; fi
    for dir in certs sites drops git-backups; do
      if [ -d "$dir" ]; then set -- "$@" "$dir"; fi
    done
    tar -cf - "$@"
  ' backup "$data_dir" | gzip -1 >"$dest/volume-files.tar.gz"
  tar -tzf "$dest/volume-files.tar.gz" >/dev/null
  if [[ -n "$sql_cid" ]]; then
    docker exec "$sql_cid" sh -ec '
      if [ "$1" = allinone ]; then . /data/secrets.env; fi
      MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysqldump -uroot --single-transaction --routines --triggers \
        --hex-blob --no-tablespaces --set-gtid-purged=OFF "${MYSQL_DATABASE:-qingci_web}"
    ' backup "$mode" | gzip -1 >"$dest/mysql.sql.gz"
    gzip -dc "$dest/mysql.sql.gz" | tail -n 5 | grep -q '^-- Dump completed'
  fi
  (cd "$dest" && sha256sum version volume images *.gz >SHA256SUMS)
  qc_validate "$dest"
  trap - EXIT
  qc_note "备份已写入 $dest"
)

qc_verify() {
  local service id ref health cid running wanted
  for service in "${services[@]}"; do
    id=$(qc_dc ps -q "$service") || return 1
    [[ -n "$id" && "$id" == "${new_cids[$service]:-$id}" ]] || return 1
    [[ $(docker inspect -f '{{.State.Health.Status}}' "$id") == healthy ]] || return 1
    ref=$(docker inspect -f '{{.Config.Image}}' "$id") || return 1
    [[ "${ref##*:}" == "$target" ]] || return 1
    [[ "$ref" == "${repos[$service]}:$target" ]] || can_clean=0
    running=$(docker inspect -f '{{.Image}}' "$id") || return 1
    wanted=$(docker image inspect -f '{{.Id}}' "$ref") || return 1
    [[ -n "$running" && "$running" == "$wanted" ]] || return 1
    new_cids[$service]=$id
    new_ids[$service]=$running
    if [[ "$service" == "${services[0]}" ]]; then cid=$id; fi
  done
  local mounted
  mounted=$(qc_volume "$cid" "$mount_path") || return 1
  [[ "$mounted" == "$volume" ]] || return 1
  if [[ "$local_db" == 1 ]]; then
    mounted=$(qc_mysql_volume) || return 1
    [[ "$mounted" == "$db_volume" ]] || return 1
  fi
  health=$(docker exec "$cid" curl --noproxy '*' -fsS --max-time 10 http://127.0.0.1:8001/api/v1/health) || return 1
  if qc_stable "$target"; then [[ "$health" == *"\"version\":\"${target#v}\""* ]] || return 1; fi
  docker exec "$cid" curl --noproxy '*' -fsS --max-time 10 http://127.0.0.1:8001/api/v1/health/db >/dev/null || return 1
  new_cid=$cid
}

# 只回收结构完整且归属相同数据卷的备份。目录有额外文件、链接或未知内容时整体跳过。
qc_retire_backup() {
  local dir=$1 kind=$2 file
  local -a files=()
  for file in "$dir"/* "$dir"/.[!.]* "$dir"/..?*; do
    [[ -f "$file" && ! -L "$file" ]] || return 0
    case "${file##*/}" in
      volume|version|images|verified|failed|config.tar.gz|mysql.sql.gz|volume-files.tar.gz|SHA256SUMS) ;;
      deployment.tar.gz|deployment.list|data.tar|data.list|old-image|old-container|volume-name|image|revision|\
      auth.sha256|auth.sql|env.sha256|env-stable.sha256|volume.sha256|after-volume.sha256|\
      count.sql|counts.tsv|after-counts.tsv|restore-counts.tsv|restore-check.log|tables.txt|\
      mysql-rows.sha256|rehearsal.tsv|upgrade.log|nginx-check.log|unit)
        [[ "$kind" == legacy ]] || return 0 ;;
      *) return 0 ;;
    esac
    files+=("$file")
  done
  qc_count "$dir"
  if [[ "$dry_run" != 1 ]]; then rm -- "${files[@]}" && rmdir -- "$dir"; fi
}

qc_clean_backups() {
  local d version marker
  for d in "$backup_root"/v*-*; do
    [[ -d "$d" && ! -L "$d" && "$d" != "$before" && "$d" != "$after" ]] || continue
    [[ "${d##*/}" =~ ^(v[0-9]+\.[0-9]+\.[0-9]+)-[[:alnum:]]{8}$ ]] || continue
    version=${BASH_REMATCH[1]}
    [[ -f "$d/SHA256SUMS" && -f "$d/config.tar.gz" && -f "$d/version" && -f "$d/volume" ]] || continue
    [[ ! -L "$d/version" && ! -L "$d/volume" && $(<"$d/version") == "$version" && $(<"$d/volume") == "$volume" ]] || continue
    [[ "$version" == "$target" ]] || qc_older "$version" "$target" || continue
    qc_retire_backup "$d" managed || return 1
  done
  if [[ "$mode" == compose ]]; then
    for d in .env.before-v*; do
      [[ -f "$d" && ! -L "$d" && "$d" =~ ^\.env\.before-v[0-9]+\.[0-9]+\.[0-9]+-[0-9]{10}$ ]] || continue
      version=$(qingci_env_value "$d" IMAGE_TAG) || continue
      if qc_expired "$version"; then qc_unlink "$d" || return 1; fi
    done
    return 0
  fi
  # 历史服务器备份 before-vX 指向升级前的实际版本，不能按目录名决定去留。
  local root="${PWD}-backups"
  [[ -d "$root" && ! -L "$root" ]] || return 0
  for d in "$root"/{before,current}-v*; do
    [[ -d "$d" && ! -L "$d" && "${d##*/}" =~ ^(before|current)-v[0-9]+\.[0-9]+\.[0-9]+-[0-9]{8}T[0-9]{6}Z(-[[:alnum:]]{4})?$ ]] || continue
    marker="$d/volume"
    [[ -f "$marker" ]] || marker="$d/volume-name"
    [[ -f "$marker" && ! -L "$marker" && $(<"$marker") == "$volume" ]] || continue
    [[ -f "$d/SHA256SUMS" && -f "$d/mysql.sql.gz" && -f "$d/deployment.tar.gz" && ! -L "$d/deployment.tar.gz" ]] || continue
    version=$(tar -xOzf "$d/deployment.tar.gz" ./VERSION 2>/dev/null || tar -xOzf "$d/deployment.tar.gz" VERSION 2>/dev/null) || continue
    if qc_expired "$version"; then qc_retire_backup "$d" legacy || return 1; fi
  done
}

qc_clean_packages() {
  local file version
  for file in qingci-web-v*-deploy.tar.gz qingci-web-v*-linux-amd64-"$mode".tar.gz; do
    [[ -f "$file" && ! -L "$file" ]] || continue
    version=${file#qingci-web-}
    if qc_expired "${version%%-*}" && [[ "$file" =~ ^qingci-web-v[0-9]+\.[0-9]+\.[0-9]+-(deploy|linux-amd64-$mode)\.tar\.gz$ ]]; then
      qc_unlink "$file" || return 1
    fi
  done
}

qc_clean_images() {
  local refs ref id others service used tag shared
  local -A expired_ids=()
  refs=$(docker image ls --format '{{.Repository}}:{{.Tag}}') || return 1
  others=$(docker ps -a --no-trunc --format '{{.ID}} {{.Image}}') || return 1
  for service in "${services[@]}"; do
    # 共享宿主机可能还有另一套站点，其回滚镜像并不一定有运行中的容器。
    shared=$(awk -v repo="${repos[$service]}:" -v me="${new_cids[$service]}" \
        '$1!=me && index($2,repo)==1 {print $1; exit}' <<<"$others") || return 1
    if [[ -n "$shared" ]]; then
      qc_warn "其他项目使用 ${repos[$service]}，跳过此仓库的镜像清理"
      continue
    fi
    while IFS= read -r ref; do
      [[ "${ref%:*}" == "${repos[$service]}" ]] || continue
      tag=${ref##*:}
      qc_expired "$tag" || continue
      id=$(docker image inspect -f '{{.Id}}' "$ref") || return 1
      [[ -n "$id" && "$id" != "${old_ids[$service]}" && "$id" != "${new_ids[$service]}" ]] || continue
      used=$(docker ps -aq --filter "ancestor=$id") || return 1
      [[ -z "$used" ]] || continue
      expired_ids[$id]=1
      qc_remove_tag "$ref" "$id" || return 1
    done <<<"$refs"
  done
  [[ "$mode" == allinone ]] || return 0
  while IFS= read -r ref; do
    [[ "$ref" =~ ^qingci-web-allinone:rollback-[0-9]{14}$ ]] || continue
    id=$(docker image inspect -f '{{.Id}}' "$ref") || return 1
    [[ -n "$id" && -n "${expired_ids[$id]:-}" ]] || continue
    qc_remove_tag "$ref" "$id" || return 1
  done <<<"$refs"
}

qc_count() {
  local bytes
  bytes=$(du -sb -- "$1" | cut -f1) || return 1
  file_bytes=$((file_bytes + bytes))
  qc_note "${verb} $1 ($bytes B)"
}
qc_unlink() {
  qc_count "$1" || return 1
  if [[ "$dry_run" != 1 ]]; then rm -- "$1"; fi
}
qc_remove_tag() {
  local size
  if [[ -z "${seen[$2]:-}" ]]; then
    size=$(docker image inspect -f '{{.Size}}' "$1") || return 1
    [[ $size =~ ^[0-9]+$ ]] || return 1
    image_bytes=$((image_bytes + size))
    seen[$2]=1
  fi
  qc_note "${verb}镜像 $1"
  if [[ "$dry_run" != 1 ]]; then docker image rm "$1"; fi
}
qc_cleanup() {
  local id service file_bytes=0 image_bytes=0 verb=清理
  local -A seen=()
  [[ "$dry_run" != 1 ]] || verb=预览
  for id in "$before" "$after"; do
    if [[ "$dry_run" == 1 ]]; then qc_integrity "$id"; else qc_validate "$id"; fi
    [[ $(<"$id/volume") == "$volume" ]]
  done
  [[ $(<"$before/version") == "$previous" && $(<"$after/version") == "$target" ]]
  [[ $(qingci_env_value "$env_file" IMAGE_TAG) == "$target" ]]
  qc_older "$previous" "$target"
  qc_verify
  [[ "$can_clean" == 1 ]]
  for service in "${services[@]}"; do
    id=$(docker image inspect -f '{{.Id}}' "${repos[$service]}:$previous")
    grep -Fxq "$service $id" "$before/images"
    grep -Fxq "$service ${new_ids[$service]}" "$after/images"
    old_ids[$service]=$id
  done
  qc_deep
  shopt -s nullglob
  qc_clean_backups
  qc_clean_packages
  qc_clean_images
  qc_note "${verb}完成，保留 $target 和 $previous。文件 $file_bytes B，镜像逻辑大小 $image_bytes B（共享层不一定释放）"
}
qc_finalize() {
  after=$(mktemp -d "$backup_root/$target-XXXXXXXX")
  qc_snapshot "$target" "$new_cid" "$after"
  printf '%s %s\n' "${before##*/}" "${after##*/}" > "$backup_root/pair.tmp"
  mv "$backup_root/pair.tmp" "$backup_root/pair"
  rm -f -- "$backup_root/pending"
  if [[ ${QINGCI_AUTO_CLEANUP:-1} == 1 ]]; then qc_cleanup; else qc_note '按设置跳过清理'; fi
}

# 各入口统一取得项目锁，识别运行版本及数据卷。
qc_open() {
  local id ref component service version file
  [[ "$target" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ && -s "$env_file" && ! -L "$env_file" ]] ||
    { qc_warn "请检查目标版本和原配置文件 $env_file"; exit 1; }
  exec 9<.
  flock -n 9 || { qc_warn '部署目录正在升级，无法取得锁'; exit 1; }
  qingci_compose_files "$mode" "$env_file"
  for file in "${QC_COMPOSE[@]}"; do
    [[ "$file" != -f ]] || continue
    if [[ "$env_file" == */* || -L "$file" || ! "$file" =~ ^docker-compose([.][a-zA-Z0-9_-]+)*[.]ya?ml$ ]]; then
      can_clean=0
      qc_warn '自定义编排路径需手动还原，禁用自动清理'
      break
    fi
  done
  IMAGE_TAG="$target" qc_dc config -q
  if [[ "$mode" == compose ]]; then
    services=(api web)
    mount_path=/app/uploads
    enabled=$(qc_dc config --services)
    if grep -Fxq mysql <<<"$enabled"; then
      local_db=1
      db_volume=$(qc_mysql_volume)
      [[ -n "$db_volume" ]] || can_clean=0
    fi
  fi
  for service in "${services[@]}"; do
    id=$(qc_container "$service")
    [[ -n "$id" && "$id" != *$'\n'* ]] || { qc_warn "请先确认原服务 $service 正在运行"; exit 1; }
    ref=$(docker inspect -f '{{.Config.Image}}' "$id")
    old_refs[$service]=$ref
    old_ids[$service]=$(docker inspect -f '{{.Image}}' "$id")
    component=$service
    [[ "$service" != qingci ]] || component=allinone
    repos[$service]="ghcr.io/luoqingciya/qingci-web-$component"
    version=${ref##*:}
    [[ "${ref%:*}" == "${repos[$service]}" ]] && qc_stable "$version" || can_clean=0
    if [[ "$service" == "${services[0]}" ]]; then
      old_cid=$id
      previous=$version
      volume=$(qc_volume "$id" "$mount_path")
    elif [[ "$previous" != "$version" ]]; then
      can_clean=0
    fi
  done
  active=$previous
  if [[ "$action" != upgrade ]]; then target=$active; fi
  [[ -n "$volume" ]] || can_clean=0
  qc_state_init
  trap 'qc_finish $?' EXIT
}
qingci_upgrade() (
  set -euo pipefail
  umask 077
  local mode=$1 env_file=$2 target=$3 archive=${4:-} previous='' volume='' new_cid=''
  local service id ref version before after tmp component old_cid can_clean=1
  local backup_root=".backups/$mode" mount_path=/data local_db=0 db_volume='' enabled
  local -a services=(qingci)
  local -A repos=() old_ids=() new_ids=() new_cids=() old_refs=()
  local action=${5:-upgrade} state_dir=".qingci-ops/$mode" active started=$SECONDS warning=0 tls_hosts='' dry_run=0 subject='' rescue=0
  qc_open
  if [[ "$action" != upgrade ]]; then
    source ./deploy/recovery.sh
    qc_maintenance "${@:6}"
    exit 0
  fi
  if [[ $can_clean == 1 && "$previous" == "$target" && $(qingci_env_value "$env_file" IMAGE_TAG) == "$target" ]] &&
      (qc_verify && qc_deep); then
    printf '已运行健康版本 %s，无需重复升级或轮换备份。\n' "$target"
    exit 0
  fi
  [[ -n "$volume" ]] && qc_older "$previous" "$target" || can_clean=0
  qc_preflight
  qc_detect_tls "$old_cid"
  qc_stable "$previous" || previous=unknown
  before=$(mktemp -d "$backup_root/$previous-XXXXXXXX")
  qc_snapshot "$previous" "$old_cid" "$before"
  if [[ -n "${QC_BUNDLE:-}" ]]; then
    qc_apply_bundle
    qingci_compose_files "$mode" "$env_file"
    IMAGE_TAG="$target" qc_dc config -q
  fi
  # 重拉相同/可变标签时，需保证旧容器被替换后仍然有可供回退的本地镜像。
  if [[ $mode == allinone && ( "$previous" == unknown || "$previous" == "$target" ) ]]; then
    docker tag "${old_ids[qingci]}" "qingci-web-allinone:rollback-$(date +%Y%m%d%H%M%S)"
  fi
  if [[ -n "$archive" ]]; then
    docker load --input "$archive"
  elif [[ "${QINGCI_OFFLINE:-0}" != 1 ]]; then
    IMAGE_TAG="$target" qc_dc pull
  fi
  if [[ $can_clean == 1 ]]; then
    printf '%s\n' "${before##*/}" >"$backup_root/pending.tmp"
    mv "$backup_root/pending.tmp" "$backup_root/pending"
  fi
  if IMAGE_TAG="$target" qc_dc up -d --no-build --pull never --wait --wait-timeout 240 && qc_verify && qc_deep; then
    active=$target
    tmp=$(mktemp "$env_file.XXXXXXXX")
    if grep -q '^IMAGE_TAG=' "$env_file"; then
      sed "s/^IMAGE_TAG=.*/IMAGE_TAG=$target/" "$env_file" >"$tmp"
    else
      cat "$env_file" >"$tmp"
      printf '\nIMAGE_TAG=%s\n' "$target" >>"$tmp"
    fi
    mv -- "$tmp" "$env_file"
    printf '已验证运行版本 %s、健康状态及数据库。\n' "$target"
  else
    qc_warn "升级验证失败，保留全部回滚资源。数据库恢复使用 $before。"
    if [[ "$mode" == allinone ]]; then
      qc_warn '尝试恢复原应用镜像。跨数据库版本回退仍需恢复匹配的快照。'
      docker tag "${old_ids[qingci]}" "${old_refs[qingci]}"
      IMAGE_TAG="${old_refs[qingci]##*:}" qc_dc up -d --no-build --pull never --force-recreate --wait --wait-timeout 180
    fi
    exit 1
  fi
  if [[ $can_clean != 1 ]]; then
    qc_warn '未启用清理、非正向升级或版本归属不明确，保留所有回滚资源。'
    exit 0
  fi
  # 清理失败只告警，不能触发已经通过验证的服务回退。
  set +e
  (set -e; qc_finalize)
  if (( $? != 0 )); then warning=1; qc_warn '升级成功，备份复核或旧版本清理未完成，请检查上方输出。'; fi
)
