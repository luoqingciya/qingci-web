#!/usr/bin/env bash
# 由升级和统一运维入口加载。状态文件只包含允许公开给后台管理员的元数据。
qc_now() { date -u +%FT%TZ; }
qc_log() {
  printf '%s %s %s\n' "$(qc_now)" "$action" "$*" >>"$backup_root/operations.log"
}
qc_note() { printf '%s\n' "$*"; qc_log "$*"; }
qc_state_init() {
  command -v jq >/dev/null || { qc_warn '宿主机需要安装 jq'; return 1; }
  [[ ! -L .backups && ! -L "$backup_root" && ! -L .qingci-ops && ! -L "$state_dir" ]] ||
    { qc_warn '备份或状态目录不能是软链接'; return 1; }
  mkdir -p -- "$backup_root" "$state_dir"
  chmod 700 "$backup_root"
  chmod 755 "$state_dir"
  if [[ -f "$backup_root/operations.log" ]]; then
    tail -n 500 "$backup_root/operations.log" > "$backup_root/log.tmp"
    mv "$backup_root/log.tmp" "$backup_root/operations.log"
  fi
  qc_log "开始 $previous → $target"
}
qc_id() { [[ $1 =~ ^(manual-)?v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)-[[:alnum:]]{8}$ ]]; }
qc_listing() {
  local d id kind integrity stamp size version
  for d in "$backup_root"/{v*,manual-v*}; do
    id=${d##*/}
    qc_id "$id" && [[ -d "$d" && ! -L "$d" && -f "$d/SHA256SUMS" ]] || continue
    version=${id#manual-}; version=${version%-*}
    kind=upgrade
    [[ "$id" != manual-* ]] || kind=manual
    integrity=unknown; stamp=''
    if [[ -e "$d/verified" ]]; then
      stamp=$(date -ur "$d/verified" +%FT%TZ)
      integrity=verified
    fi
    if [[ -f "$d/failed" ]]; then integrity=failed; stamp=$(date -ur "$d/failed" +%FT%TZ); fi
    size=$(du -sb "$d" | cut -f1)
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$id" "$version" "$kind" "$size" \
      "$(date -ur "$d/SHA256SUMS" +%FT%TZ)" "$stamp" "$integrity"
  done
}
qc_report() (
  set -eo pipefail
  local result=$1 old=/dev/null prev='' id tmp current_id
  [[ ! -s "$state_dir/status.json" ]] || old="$state_dir/status.json"
  if [[ -s "$backup_root/pair" ]]; then
    read -r id current_id < "$backup_root/pair"
    if qc_id "$id" && qc_id "$current_id" && [[ "$current_id" == "$active"-* && -s "$backup_root/$id/volume" &&
        ! -e "$backup_root/$id/failed" && ! -s "$backup_root/pending" &&
        $(<"$backup_root/$id/volume") == "$volume" ]]; then prev=${id%-*}; fi
  fi
  tmp=$(mktemp "$state_dir/.status-XXXXXXXX")
  qc_listing | jq -Rsn --slurpfile old "$old" --arg current "$active" --arg previous "$prev" \
      --arg at "$(qc_now)" --arg status "$result" --arg action "$action" --arg subject "${subject:-$active}" '
    (inputs | split("\n") | map(select(length>0) | split("\t") |
       {id:.[0], version:.[1], kind:.[2], size_bytes:(.[3]|tonumber), created_at:.[4],
       verified_at:(if .[5]=="" then null else .[5] end),integrity:.[6]}) | sort_by(.created_at) | reverse) as $list |
    {current:$current, previous:(if $previous!="" and $previous!=$current then $previous else null end),
      updated_at:(if ($action|IN("restore","rollback","upgrade")) then $at else $old[0].updated_at end),
      status:(if ($action|IN("restore","rollback","upgrade")) then $status else $old[0].status end), snapshots:$list,
      last_restore:(if $action=="restore" or $action=="rollback" then
        {version:$subject,kind:$action,at:$at,status:$status} else $old[0].last_restore end),
      last_drill:(if $action=="drill" then {version:$subject,at:$at,status:$status} else $old[0].last_drill end)}' >"$tmp"
  chmod 644 "$tmp"
  mv -f "$tmp" "$state_dir/status.json"
)
qc_finish() {
  local rc=$1 result=success
  if (( rc != 0 )) || [[ ${warning:-0} == 1 ]]; then result=failed; fi
  qc_log "$result $active 耗时 $((SECONDS-started)) 秒"
  qc_report "$result" || qc_warn '无法更新后台运维状态'
}
qc_integrity() (
  set -euo pipefail
  local d=$1 f
  [[ -d "$d" && ! -L "$d" ]] || exit 1
  cd "$d"
  [[ -f SHA256SUMS && ! -L SHA256SUMS ]] || exit 1
  for f in version volume config.tar.gz volume-files.tar.gz images; do
    [[ -f "$f" && ! -L "$f" ]] || exit 1
  done
  local -a files=(version volume images config.tar.gz)
  if [[ -e mysql.sql.gz ]]; then
    [[ -f mysql.sql.gz && ! -L mysql.sql.gz ]] || exit 1
    files+=(mysql.sql.gz)
  elif [[ "$mode" == allinone || "$local_db" == 1 ]]; then exit 1; fi
  files+=(volume-files.tar.gz)
  # 严格按已知文件重算清单，拒绝缺项、额外路径以及软链接。
  sha256sum "${files[@]}" | cmp -s - SHA256SUMS || exit 1
  tar -tzf config.tar.gz >/dev/null || exit 1
)
qc_validate() {
  if qc_integrity "$1"; then
    rm -f -- "$1/failed"
    touch "$1/verified"
  else
    touch "$1/failed"
    qc_warn "快照校验失败 $1"
    return 1
  fi
}
qc_preflight() {
  local mem free needed bytes docker_mem usage min_disk=${QINGCI_MIN_FREE_MB:-512} min_ram=${QINGCI_MIN_MEMORY_MB:-128}
  [[ "$min_disk" =~ ^[0-9]{1,8}$ && "$min_ram" =~ ^[0-9]{1,8}$ ]] || return 1
  docker_mem=$(docker info --format '{{.MemTotal}}')
  [[ "$docker_mem" =~ ^[1-9][0-9]+$ ]] || return 1
  mem=$(awk '/MemAvailable/ {print int($2/1024)}' /proc/meminfo)
  free=$(df -Pm . | awk 'NR==2{print $4}')
  if [[ "$action" == rollback || "$action" == restore ]]; then
    if ! docker exec "$old_cid" curl --noproxy '*' -fsS --max-time 10 http://127.0.0.1:8001/api/v1/health/db >/dev/null 2>&1; then
      rescue=1
      qc_note '原服务无法探活，保留原卷，使用已校验快照执行隔离恢复'
    fi
  fi
  if [[ "$rescue" == 1 ]]; then
    usage=$(du -sm "$chosen" | cut -f1)
  else
    usage=$(docker exec "$old_cid" sh -ec '
    cd "$1"
    for dir in uploads certs sites drops git-backups mysql; do
      if [ -d "$dir" ]; then du -sk "$dir"; fi
    done' size "${mount_path%/uploads}" | awk '{s+=$1} END{print int(s/1024)+1}')
    if [[ "$local_db" == 1 ]]; then
      local sql_usage
      sql_usage=$(docker exec "$(qc_dc ps -q mysql)" du -sm /var/lib/mysql | cut -f1)
      [[ $sql_usage =~ ^[0-9]+$ ]]
      usage=$((usage + sql_usage))
    fi
  fi
  bytes=0
  if [[ -n "${archive:-}" ]]; then bytes=$(stat -c %s "$archive"); fi
  needed=$((10#$min_disk + usage * 2 + bytes * 2 / 1048576))
  qc_note "预检 磁盘可用 ${free} MiB，预计需要 ${needed} MiB，内存可用 ${mem} MiB"
  (( free >= needed && mem >= 10#$min_ram && docker_mem / 1048576 >= 10#$min_ram )) ||
    { qc_warn '磁盘或内存不足，停止操作'; return 1; }
  if [[ "$rescue" != 1 ]]; then
    docker exec "$old_cid" curl --noproxy '*' -fsS --max-time 10 http://127.0.0.1:8001/api/v1/health/db >/dev/null
  fi
}

qc_site() {
  domain=$(qingci_env_value "$env_file" SITE_DOMAIN)
  domain=${domain:-localhost}
  [[ "$domain" =~ ^[[:alnum:]][[:alnum:].-]*$ ]] || { qc_warn 'SITE_DOMAIN 格式不正确'; return 1; }
  git_host="git.${domain#www.}"
  blog_host="blog.${domain#www.}"
  share_host="share.${domain#www.}"
  admin_host="admin.${domain#www.}"
  web_addr=127.0.0.1
  [[ "$mode" == allinone ]] || web_addr=web
}
qc_web_get() {
  local host=$1 path=$2 scheme=http port=80 dest=$web_addr
  shift 2
  if [[ " $tls_hosts " == *" $host "* ]]; then
    scheme=https; port=443
    if [[ "$mode" == compose ]]; then dest="$host"; fi
  fi
  docker exec "$new_cid" curl --noproxy '*' --connect-to "$host:$port:$dest:$port" -fsS \
    --max-time 10 "$@" "$scheme://$host$path"
}
qc_detect_tls() {
  local cid=$1 host certs=''
  qc_site
  if [[ "$mode" == allinone ]]; then
    certs=$(docker exec "$cid" sh -c 'for f in /data/certs/*/fullchain.pem; do
      if [ -s "$f" ]; then openssl x509 -in "$f" -noout -ext subjectAltName; fi
    done') || return 1
  fi
  for host in "$domain" "$admin_host" "$git_host" "$blog_host" "$share_host"; do
    if [[ " ${QINGCI_HTTPS_HOSTS:-} " == *" $host "* ]] ||
       tr ' ,' '\n' <<<"$certs" | grep -Fxi -e "DNS:$host" -e "DNS:*.${host#*.}" >/dev/null; then
      [[ " $tls_hosts " == *" $host "* ]] || tls_hosts+=" $host"
    fi
  done
}
# Verify Vite's entry, styles and preloads through the same virtual host.
# A missing asset may otherwise return the SPA fallback with status 200.
qc_assets() {
  local host=$1 html=$2 attr path response js=0 css=0
  local pattern='(src|href)="(/assets/[a-zA-Z0-9_-]+\.(js|css))"'
  while [[ "$html" =~ $pattern ]]; do
    attr=${BASH_REMATCH[1]}
    path=${BASH_REMATCH[2]}
    html=${html#*"${BASH_REMATCH[0]}"}
    response=$(qc_web_get "$host" "$path" --compressed -o /dev/null -w '%{http_code} %{size_download} %{content_type}') ||
      { qc_warn "$host$path 加载失败"; return 1; }
    if [[ ! $response =~ ^200[[:space:]][1-9][0-9]*[[:space:]] ]]; then
      qc_warn "$host$path 响应异常"; return 1
    fi
    case "$path:${response%%;*}" in
      *.js:*' application/javascript'|*.js:*' text/javascript') if [[ $attr == src ]]; then js=1; fi ;;
      *.css:*' text/css') css=1 ;;
      *) qc_warn "$host$path 资源类型不符"; return 1 ;;
    esac
  done
  ((js && css)) || { qc_warn "$host 缺少入口脚本或样式"; return 1; }
}
qc_card() {
  local html
  html=$(qc_web_get "$1" "$2" -A Twitterbot -w '\n%{http_code}') || return 1
  if [[ $html != *$'\n200' || $html == *'<div id="app"'* ]] ||
     ! grep -Eq 'property="og:title" content="[^"]+"' <<<"$html" ||
     ! grep -Eq 'property="og:image" content="https?://[^"]+"' <<<"$html" ||
     ! grep -Eq 'rel="canonical" href="https?://[^"]+"' <<<"$html"; then
    qc_warn "$1$2 分享预览异常"
    return 1
  fi
}
qc_deep() {
  local body host result alternate modules area enabled page slug
  qc_detect_tls "$new_cid" || return 1
  # 根域和 www 可互为主站。只接受一次站内首页跳转，仍从原服务取页面并校验 TLS。
  alternate="www.$domain"
  if [[ $domain == www.* ]]; then alternate=${domain#www.}; fi
  for host in "$domain" "$admin_host"; do
    body=$(qc_web_get "$host" / -w '\n%{http_code} %{redirect_url}') || return 1
    result=${body##*$'\n'}
    if [[ $host == "$domain" && $result =~ ^30[1278][[:space:]] ]]; then
      case "${result#* }" in
        "https://$alternate/") tls_hosts+=" $alternate" ;;
        "http://$alternate/") [[ " $tls_hosts " != *" $host "* ]] || { qc_warn '主站跳转降级到 HTTP'; return 1; } ;;
        *) qc_warn '主站跳转目标不在根域与 www 之间'; return 1 ;;
      esac
      domain=$alternate
      host=$alternate
      body=$(qc_web_get "$domain" / -w '\n%{http_code} %{redirect_url}') || return 1
      result=${body##*$'\n'}
    fi
    [[ "$result" == '200 '* && "$body" == *'<div id="app"'* ]] || { qc_warn "$host 未返回站点入口"; return 1; }
    qc_assets "$host" "$body" || return 1
  done
  qc_web_get "$admin_host" /api/v1/auth/setup/status | jq -e '.code==0 and (.data.initialized|type=="boolean")' >/dev/null || return 1
  modules=$(qc_web_get "$domain" /api/v1/platform/modules) || return 1
  page=$(qc_web_get "$domain" '/api/v1/blog/posts?page_size=1') || return 1
  jq -e '.code==0 and (.data.items|type=="array")' <<<"$page" >/dev/null || return 1
  for area in home blog share; do
    host=$domain
    if [[ $area != home ]]; then
      enabled=$(jq -r --arg k "enable_$area" 'if .code==0 and (.data[$k]|type=="boolean") then .data[$k] else error("模块配置无效") end' <<<"$modules") || return 1
      [[ $enabled == true ]] || continue
      host=$blog_host
      if [[ $area == share ]]; then host=$share_host; fi
      body=$(qc_web_get "$host" / -w '\n%{http_code} %{redirect_url}') || return 1
      [[ $body == *$'\n200 ' && $body == *'<div id="app"'* ]] || { qc_warn "$host 页面异常"; return 1; }
      qc_assets "$host" "$body" || return 1
    fi
    qc_card "$host" / || return 1
    if [[ $area == blog ]]; then
      slug=$(jq -r '.data.items[0].slug // empty | @uri' <<<"$page") || return 1
      if [[ -n $slug ]]; then qc_card "$host" "/$slug" || return 1; fi
    fi
  done
  body=$(qc_web_get "$domain" '/api/v1/search?q=qingci&type=post&limit=1') || return 1
  jq -e '.code==0 and (.data.total|type=="number" and .>=0)' <<<"$body" >/dev/null || return 1
  if [[ " $tls_hosts " == *" $git_host "* ]]; then
    [[ $(qc_web_get "$git_host" /healthz) == ok ]] || return 1
  else
    docker exec "$new_cid" curl --noproxy '*' -fsS --max-time 10 -H "Host: $git_host" -H 'X-Forwarded-Proto: https' \
      http://127.0.0.1:8001/healthz | grep -Fx ok >/dev/null || return 1
  fi
  qc_note "业务验证通过 首页、后台、入口资源、已启用的博客与生活分享、分享卡片、文章、搜索、Git。HTTPS 域名 ${tls_hosts:-无}"
}

qc_bundle() {
  local pack dir sum name
  pack=$(realpath "$1")
  name=${pack##*/}; dir=${pack%/*}
  [[ "$name" =~ ^qingci-web-(v[0-9]+\.[0-9]+\.[0-9]+)-deploy\.tar\.gz$ ]] || return 1
  bundle_tag=${BASH_REMATCH[1]}
  qc_stable "$bundle_tag"
  bundle_image="$dir/qingci-web-$bundle_tag-linux-amd64-$mode.tar.gz"
  for file in "$pack" "$bundle_image"; do
    sum=$(awk -v n="${file##*/}" '$2==n {print $1; i++} END{exit i!=1}' "$dir/SHA256SUMS")
    [[ "$sum" =~ ^[0-9a-f]{64}$ && $(sha256sum < "$file" | cut -d' ' -f1) == "$sum" ]] ||
      { qc_warn "文件校验失败 $file"; return 1; }
  done
  [[ $(tar -xOzf "$pack" ./VERSION) == "$bundle_tag" ]]
  QC_BUNDLE=$pack
}
qc_apply_bundle() (
  local stage file
  stage=$(mktemp -d ./.upgrade-XXXXXXXX)
  trap 'rm -rf -- "$stage"' EXIT
  tar --no-same-owner -xzf "$QC_BUNDLE" -C "$stage"
  [[ -s "$stage/VERSION" && -s "$stage/deploy/upgrade.sh" && -s "$stage/qingci.sh" ]] ||
    { qc_warn '请使用包含统一运维入口的新版部署包'; exit 1; }
  # 仅覆盖发行版清单中的文件，环境、站点自定义覆盖文件和状态目录始终不参与。
  for file in qingci.sh allinone-manage.sh install-offline.sh docker-setup.sh docker-compose{,.allinone,.files,.files-api}.yml \
              deploy/{compose-files,ops,upgrade,recovery}.sh IMAGES.sha256 VERSION; do
    [[ -f "$stage/$file" && ! -L "$stage/$file" ]]
    mv -f -- "$stage/$file" "$file"
  done
  for file in docs deploy/openresty deploy/licenses; do
    if [[ -d "$stage/$file" ]]; then mkdir -p "$file"; cp -a "$stage/$file/." "$file/"; fi
  done
)
