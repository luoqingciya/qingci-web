#!/usr/bin/env bash
# 只向新建的卷导入。演练不连接生产网络、不给数据库发布端口。
qc_pair() {
  local a b
  if [[ -s "$backup_root/pending" ]]; then
    [[ "$action" == rollback ]] || { qc_warn '上次升级未完成，已阻止清理'; return 1; }
    read -r a <"$backup_root/pending"
    qc_id "$a" && [[ "$a" == v* ]] || return 1
    before="$backup_root/$a"
    return 0
  fi
  [[ -f "$backup_root/pair" ]] || { qc_warn '尚无已记录的两版快照，拒绝推测回滚版本'; return 1; }
  read -r a b <"$backup_root/pair"
  qc_id "$a" && qc_id "$b" && [[ "$a" == v* && "$b" == "$active"-* ]] ||
    { qc_warn '回滚记录与当前运行版本不匹配'; return 1; }
  before="$backup_root/$a"; after="$backup_root/$b"; previous=${a%-*}
}
qc_snapshot_for() {
  local id=$1
  if [[ -z "$id" ]]; then
    id=$(qc_listing | sort -k5,5r | awk 'NR==1{print $1}')
  fi
  qc_id "$id" || { qc_warn '未找到快照，请用 list 查看快照 ID'; return 1; }
  chosen="$backup_root/$id"
  [[ -d "$chosen" && ! -L "$chosen" ]] || return 1
  qc_validate "$chosen"
  subject=$(<"$chosen/version")
  qc_stable "$subject" && [[ "${id#manual-}" == "$subject"-* ]] || return 1
}
qc_create_volume() {
  local key=$1 name
  name=$(docker volume create --label qingci.recovery="$token" "qc-$token-$key")
  [[ "$name" == "qc-$token-$key" ]]
  fresh[$key]=$name
  printf '  %s:\n    name: %s\n    external: true\n' "$key" "$name" >>"$stage/overlay"
}
qc_stage_cleanup() {
  local rc=$? name
  if [[ -n "$db" ]]; then docker rm -fv "$db" >/dev/null || true; fi
  if [[ "$switching" == 1 ]]; then
    qc_warn '还原验证未通过，切回原配置和原数据卷'
    cp -p -- "$stage/original/"* "$PWD/" || qc_warn '恢复原编排失败'
    cp -p -- "$stage/original/$env_file" "$env_file" || qc_warn '恢复原配置失败'
    if [[ ! -e "$stage/original/$overlay" ]]; then rm -f -- "$overlay"; fi
    qingci_compose_files "$mode" "$env_file"
    if [[ "$attempted" == 1 ]]; then
      IMAGE_TAG="$active" qc_dc up -d --pull never --no-build --wait --wait-timeout 240 ||
        qc_warn '切回原服务失败，请按运维日志中的安全快照检查配置和卷'
    fi
  fi
  if [[ "$committed" != 1 ]]; then
    for name in "${fresh[@]}"; do
      if [[ $(docker volume inspect -f '{{index .Labels "qingci.recovery"}}' "$name") == "$token" ]]; then
        docker volume rm "$name" >/dev/null || qc_warn "保留仍在使用的卷 $name"
      fi
    done
  fi
  rm -rf -- "$stage"
  return "$rc"
}
qc_restore_files() {
  local key
  local -a mounts=()
  if [[ "$mode" == allinone ]]; then
    qc_create_volume qingci_data
    mounts+=(-v "${fresh[qingci_data]}:/data")
  else
    for key in uploads certs sites drops git_backups; do
      qc_create_volume "${key}_data"
      mounts+=(-v "${fresh[${key}_data]}:/app/${key//_/-}")
    done
    qc_create_volume mysql_data
    if [[ "$enabled" == *meilisearch* ]]; then qc_create_volume meili_data; fi
  fi
  gzip -dc "$chosen/volume-files.tar.gz" |
    docker run --rm -i --pull never --network none --user 0 "${mounts[@]}" \
      --entrypoint sh "$app_image" -ec '
        cd "$1"
        tar -xpf -
        test -d uploads
        if [ "$1" = /data ]; then test -s secrets.env; fi
      ' restore "${mount_path%/uploads}"
}
qc_db_sql() {
  docker exec -i "$db" sh -ec '
    if [ -n "${MYSQL_ROOT_PASSWORD:-}" ]; then export MYSQL_PWD="$MYSQL_ROOT_PASSWORD"; fi
    exec mysql --protocol=socket -uroot --binary-mode --batch -N "$@"
  ' sql "$@"
}
qc_restore_sql() {
  local database=qingci_web i expected actual rev image
  if [[ "$mode" == allinone ]]; then
    # 在无网络的隔离容器内建空库。正式启动由原镜像使用已还原的 secrets.env 配置账号。
    db=$(docker run -d --network none --pull never --user 0 -v "${fresh[qingci_data]}:/data" \
      --entrypoint sh "$app_image" -ec '
        mkdir -p /run/mysqld /data/mysql
        chown mysql:mysql /run/mysqld /data/mysql
        mysqld --initialize-insecure --datadir=/data/mysql --user=mysql
        exec mysqld --user=mysql --datadir=/data/mysql --skip-networking --performance-schema=OFF --innodb-buffer-pool-size=128M
      ')
    for i in {1..90}; do
      if qc_db_sql -e 'SELECT 1' >/dev/null 2>&1; then break; fi
      sleep 1
    done
    qc_db_sql -e 'CREATE DATABASE qingci_web CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci'
  else
    # 只传递原编排中 MySQL 自己的初始化变量，不把整个站点环境传给演练容器。
    image=$(docker inspect -f '{{.Image}}' "$(qc_container mysql)")
    docker compose --env-file "$stage/config/$env_file" "${QC_COMPOSE[@]}" config --format json |
      jq -er '.services.mysql.environment | to_entries[] |
        select(.key|IN("MYSQL_DATABASE","MYSQL_USER","MYSQL_PASSWORD","MYSQL_ROOT_PASSWORD")) |
        select(.value|contains("\n")|not) | "\(.key)=\(.value)"' >"$stage/db.env"
    database=$(qingci_env_value "$stage/db.env" MYSQL_DATABASE)
    [[ "$database" =~ ^[A-Za-z0-9_]+$ ]]
    db=$(docker run -d --network none --pull never --env-file "$stage/db.env" -v "${fresh[mysql_data]}:/var/lib/mysql" \
      "$image" --performance-schema=OFF --innodb-buffer-pool-size=128M)
    for i in {1..100}; do
      if docker exec "$db" sh -c 'test "$(cat /proc/1/comm)" = mysqld' &&
         qc_db_sql "$database" -e 'SELECT 1' >/dev/null 2>&1; then break; fi
      sleep 1
    done
  fi
  gzip -dc "$chosen/mysql.sql.gz" | qc_db_sql "$database"
  expected=$(gzip -dc "$chosen/mysql.sql.gz" | grep -c '^CREATE TABLE ')
  actual=$(qc_db_sql "$database" -e 'SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=DATABASE() AND table_type="BASE TABLE"')
  rev=$(qc_db_sql "$database" -e 'SELECT version_num FROM alembic_version')
  [[ "$expected" == "$actual" && -n "$rev" ]]
  qc_note "隔离还原已验证 $subject，$actual 张表，数据库版本 $rev"
  docker stop -t 90 "$db" >/dev/null
  docker rm -v "$db" >/dev/null
  db=''
}
qc_check_plan() {
  # 在启动迁移前核对 Compose 最终解析的挂载、数据库地址和项目名。
  local project
  project=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' "$old_cid")
  IMAGE_TAG="$subject" qc_dc config --format json |
    jq -e --arg project "$project" --arg prefix "qc-$token-" --arg mode "$mode" '
      def fresh($service; $target; $key):
        .volumes[$key].name == ($prefix+$key) and
        any(.services[$service].volumes[]; .target==$target and .type=="volume" and .source==$key);
      .name==$project and
      if $mode=="allinone" then
        fresh("qingci";"/data";"qingci_data") and
        (.services.qingci.environment | (.DATABASE_URL // "")=="" and (.EMBEDDED_MYSQL // "true")=="true")
      else
        fresh("mysql";"/var/lib/mysql";"mysql_data") and
        fresh("api";"/app/uploads";"uploads_data") and fresh("api";"/app/sites";"sites_data") and
        fresh("api";"/app/certs";"certs_data") and fresh("api";"/app/drops";"drops_data") and
        fresh("api";"/app/git-backups";"git_backups_data") and
        fresh("web";"/data/uploads";"uploads_data") and fresh("web";"/etc/nginx/certs";"certs_data") and
        (.services.api.environment.DATABASE_URL | test("^mysql://[^/@]+@mysql(:3306)?/[a-zA-Z0-9_]+([?].*)?$"))
      end' >/dev/null || { qc_warn '恢复编排指向非预期项目、数据卷或数据库，停止切换'; return 1; }
}
qc_read_config() {
  local file
  mkdir "$stage/config" "$stage/original"
  [[ "$env_file" != */* && ! -L "$env_file" ]] || { qc_warn '恢复仅支持部署目录内的环境文件'; return 1; }
  tar -tzf "$chosen/config.tar.gz" >"$stage/files"
  while IFS= read -r file; do
    [[ "$file" == "$env_file" || "$file" =~ ^docker-compose([.][a-zA-Z0-9_-]+)*[.]ya?ml$ ]] ||
      { qc_warn '自定义配置路径需手工核对后还原'; return 1; }
    [[ -f "$file" && ! -L "$file" ]] || return 1
    cp -p -- "$file" "$stage/original/$file"
    tar -xOzf "$chosen/config.tar.gz" -- "$file" >"$stage/config/$file"
    [[ -s "$stage/config/$file" ]]
  done <"$stage/files"
  [[ -s "$stage/config/$env_file" ]]
  if [[ -f "$overlay" ]]; then cp -p -- "$overlay" "$stage/original/$overlay"; fi
}
qc_rehearse() (
  set -euo pipefail
  local db='' switching=0 attempted=0 committed=0 token stage service id file safety
  local app_image="${repos[${services[0]}]}:$subject" overlay="docker-compose.qingci-restore-$mode.yml"
  local -A fresh=()
  [[ "$mode" == allinone || "$local_db" == 1 ]] || { qc_warn '外部数据库请通过原数据库服务隔离恢复'; exit 1; }
  [[ -f "$chosen/mysql.sql.gz" && "$can_clean" == 1 ]] || { qc_warn '仅支持官方固定版本和内置数据库快照'; exit 1; }
  for service in "${services[@]}"; do
    id=$(docker image inspect -f '{{.Id}}' "${repos[$service]}:$subject")
    grep -Fxq "$service $id" "$chosen/images" || { qc_warn '本地镜像与快照不匹配'; exit 1; }
  done
  token=$(od -An -N12 -tx1 /dev/urandom | tr -d ' ')
  stage=$(mktemp -d "$backup_root/stage-XXXXXXXX")
  trap qc_stage_cleanup EXIT
  printf 'volumes:\n' >"$stage/overlay"
  qc_read_config
  qc_restore_files
  qc_restore_sql
  if [[ "$action" == drill ]]; then exit 0; fi
  if [[ "$rescue" != 1 ]]; then
    safety=$(mktemp -d "$backup_root/manual-$active-XXXXXXXX")
    qc_snapshot "$active" "$old_cid" "$safety"
  fi
  qc_note "切换前保留原卷 $volume，安全快照 ${safety:-原服务异常，未创建}"
  switching=1
  while IFS= read -r file; do
    if [[ "$file" != "$overlay" ]]; then mv -- "$stage/config/$file" "$file"; fi
  done <"$stage/files"
  sed -i '/^IMAGE_TAG=/d' "$env_file"
  printf '\nIMAGE_TAG=%s\n' "$subject" >>"$env_file"
  mv -- "$stage/overlay" "$overlay"
  qingci_compose_files "$mode" "$env_file"
  target=$subject
  new_cids=(); new_ids=()
  volume=${fresh[qingci_data]:-${fresh[uploads_data]:-}}
  db_volume=${fresh[mysql_data]:-}
  qc_check_plan
  attempted=1
  IMAGE_TAG="$target" qc_dc up -d --pull never --no-build --wait --wait-timeout 240
  qc_verify
  qc_deep
  committed=1
  switching=0
  qc_note "已切换至 $target，当前业务卷 $volume，旧卷留存供应急恢复"
)
qc_maintenance() {
  local chosen='' arg=${1:-}
  case "$action" in
    check) qc_preflight; qc_verify; qc_deep ;;
    list) qc_listing | sort -k5,5r ;;
    backup)
      qc_stable "$active" || { qc_warn '请先将镜像固定到正式版本'; return 1; }
      chosen=$(mktemp -d "$backup_root/manual-$active-XXXXXXXX")
      qc_snapshot "$active" "$old_cid" "$chosen" ;;
    verify)
      if [[ -n "$arg" ]]; then qc_snapshot_for "$arg"
      else
        local d
        for d in "$backup_root"/{v*,manual-v*}; do
          if qc_id "${d##*/}"; then qc_snapshot_for "${d##*/}"; fi
        done
        [[ -n "$chosen" ]] || { qc_warn '没有可验证的快照'; return 1; }
      fi
      qc_note '快照校验通过' ;;
    cleanup)
      case "$#:$arg" in 1:--dry-run) dry_run=1 ;; 0:) ;; *) return 2 ;; esac
      qc_pair
      qc_cleanup ;;
    rollback|restore|drill)
      if [[ "$action" == rollback ]]; then
        [[ $# == 1 && "$arg" == --yes ]] || { qc_warn '切换会中断服务并回到升级前的数据，请使用 rollback --yes 确认'; return 2; }
        qc_pair
        arg=${before##*/}
      elif [[ "$action" == restore ]]; then
        [[ $# == 2 && $2 == --yes ]] || { qc_warn '请指定快照 ID 并用 --yes 确认恢复'; return 2; }
      fi
      qc_snapshot_for "$arg"
      if [[ "$action" == rollback ]]; then [[ $(<"$chosen/volume") == "$volume" ]]; fi
      qc_preflight
      qc_rehearse
      if [[ "$action" != drill ]]; then
        active=$subject
        volume=$(qc_volume "$(qc_container "${services[0]}")" "$mount_path")
        rm -f -- "$backup_root/pending" "$backup_root/pair"
      fi ;;
  esac
}
