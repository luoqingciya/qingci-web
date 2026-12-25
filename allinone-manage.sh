#!/usr/bin/env bash
# ==============================================================================
# qingci-web All-in-One 单容器一键部署 / 备份升级 / 失败自动回滚脚本
#
# 用法：
#   ./allinone-manage.sh init      # 交互式初始化配置并启动 All-in-One 容器
#   ./allinone-manage.sh https /path/fullchain.pem /path/privkey.pem  # 首次导入后台证书
#   ./allinone-manage.sh upgrade   # 升级前自动备份数据库 → 拉取镜像 → 探活（失败自动回滚）
#   ./allinone-manage.sh backup    # 立即在容器数据卷内保存 MySQL 快照
#   ./allinone-manage.sh status    # 查看容器健康状态与端口映射
#   ./allinone-manage.sh logs      # 追踪容器日志
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

COMPOSE_FILE="${COMPOSE_FILE:-docker-compose.allinone.yml}"
ENV_FILE="${ENV_FILE:-.env.allinone}"
SERVICE_NAME="qingci"
if [[ -s VERSION ]]; then read -r release_tag <VERSION; else release_tag=v1.3.8; fi
release_tag="${QINGCI_RELEASE_TAG:-$release_tag}"
[[ "$release_tag" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ ]] || { echo "镜像标签格式不正确" >&2; exit 2; }
umask 077

info()  { printf '\033[36m[INFO]\033[0m %s\n' "$*"; }
ok()    { printf '\033[32m[ OK ]\033[0m %s\n' "$*"; }
warn()  { printf '\033[33m[WARN]\033[0m %s\n' "$*"; }
err()   { printf '\033[31m[ERR ]\033[0m %s\n' "$*" >&2; }

compose() {
  if [[ -f "$ENV_FILE" ]]; then
    docker compose --env-file "$ENV_FILE" -f "$COMPOSE_FILE" "$@"
  else
    docker compose -f "$COMPOSE_FILE" "$@"
  fi
}

require_docker() {
  if ! command -v docker >/dev/null 2>&1; then
    err "未检测到 docker，请先安装 Docker Engine。"
    exit 1
  fi
  if ! docker compose version >/dev/null 2>&1; then
    err "未检测到 docker compose 插件，请升级 Docker。"
    exit 1
  fi
}

gen_token() {
  if command -v openssl >/dev/null 2>&1; then
    openssl rand -hex 16
  else
    od -An -N24 -tx1 /dev/urandom | tr -d ' \n'
  fi
}

wait_healthy() {
  local cid="$1"
  local timeout="${2:-90}"
  local elapsed=0
  info "等待容器健康检查通过（最长 ${timeout}s）..."
  while (( elapsed < timeout )); do
    local status
    status="$(docker inspect --format='{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "$cid" 2>/dev/null || echo "missing")"
    if [[ "$status" == "healthy" ]]; then
      ok "容器已就绪 (healthy)"
      return 0
    fi
    if [[ "$status" == "exited" || "$status" == "dead" || "$status" == "missing" ]]; then
      err "容器异常退出 (status=$status)"
      return 1
    fi
    sleep 3
    elapsed=$((elapsed + 3))
  done
  err "等待容器健康检查超时 (${timeout}s)"
  return 1
}

snapshot_db() {
  local cid
  cid="$(compose ps -q "$SERVICE_NAME" 2>/dev/null || true)"
  if [[ -z "$cid" ]]; then
    err "未找到运行中的容器，无法备份。"
    return 1
  fi
  local ts
  ts="$(date +%Y%m%d-%H%M%S)"
  local snap_path="/data/pre-upgrade-backups/mysql-${ts}.sql.gz"
  info "正在导出内置 MySQL 快照至容器内 ${snap_path} ..."
  docker exec "$cid" bash -euo pipefail -c '
    umask 077
    mkdir -p /data/pre-upgrade-backups
    . /data/secrets.env
    MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysqldump --socket=/run/mysqld/mysqld.sock -u root \
      --single-transaction --routines --triggers --no-tablespaces "${MYSQL_DATABASE:-qingci_web}" | gzip > "$1.tmp"
    gzip -t "$1.tmp"
    mv "$1.tmp" "$1"
    ls -1t /data/pre-upgrade-backups/mysql-*.sql.gz | tail -n +6 | xargs -r rm --
  ' backup "$snap_path"
  ok "数据库快照已保存：${snap_path}"
}

prepare_image() {
  compose config -q
  if [[ "${QINGCI_OFFLINE:-0}" = 1 ]]; then
    docker image inspect "$(compose config --images)" >/dev/null
  else
    compose pull "$SERVICE_NAME"
  fi
}

admin_origin() {
  compose exec -T "$SERVICE_NAME" printenv RP_ORIGIN
}

check_https() {
  local origin="$1" host
  [[ "$origin" =~ ^https://([a-zA-Z0-9.-]+)(:[0-9]+)?$ ]] || return 1
  host="${BASH_REMATCH[1]}"
  compose exec -T "$SERVICE_NAME" curl --noproxy '*' --max-time 5 -fsS -o /dev/null \
    --resolve "$host:443:127.0.0.1" "https://$host/setup"
}

https_hint() {
  warn "内置 HTTPS 尚未通过验证。端口映射和容器健康检查不能确认 TLS 已启用。"
  info "已有证书可执行 bash allinone-manage.sh https /路径/fullchain.pem /路径/privkey.pem"
  info "也支持 bash allinone-manage.sh https /路径/admin.zip。使用外部反代时，请在反代配置并验证 HTTPS。"
}

cmd_https() {
  require_docker
  [[ -s "$ENV_FILE" ]] || { err "请先运行 init"; return 1; }
  if (( $# < 1 || $# > 2 )); then
    err "用法: $0 https <证书链 PEM> <私钥 PEM> 或 $0 https <证书 ZIP>"
    return 1
  fi
  local file origin program
  for file in "$@"; do
    [[ -f "$file" && -r "$file" && -s "$file" ]] || { err "无法读取 $file"; return 1; }
  done
  origin="$(admin_origin)"
  [[ "$origin" == https://* ]] || { err "请先配置 HTTPS 的 RP_ORIGIN 并重建容器"; return 1; }
  program="$(cat deploy/allinone/bootstrap_tls.py)"
  # 只通过标准输入传输证书与私钥。容器 exec 需重新加载入口脚本生成的密钥。
  {
    cat -- "$1"
    if (( $# == 2 )); then printf '\0'; cat -- "$2"; fi
  } | compose exec -T "$SERVICE_NAME" sh -eu -c '
    cd /app
    set -a
    . /data/secrets.env
    set +a
    unset MYSQL_ROOT_PASSWORD
    export MEILI_MASTER_KEY="${MEILI_MASTER_KEY:-${EMBEDDED_SEARCH_KEY:-}}"
    exec gosu appuser python -c "$1" "$2"
  ' bootstrap "$program" "$#"
  ok "已验证内置 HTTPS。请确认 DNS 和防火墙后访问 ${origin}/setup"
}

cmd_init() {
  [[ ! -e "$ENV_FILE" ]] || { err "已存在 $ENV_FILE，请使用 upgrade 或 start。"; exit 1; }
  require_docker
  info "初始化 qingci-web All-in-One 部署配置 (${ENV_FILE})"
  read -r -p "站点主域名 (如 example.com，默认 localhost): " domain
  domain="${domain:-localhost}"
  domain="${domain#www.}"
  [[ "$domain" =~ ^[a-zA-Z0-9][a-zA-Z0-9.-]*$ ]] || { err "请仅输入根域名"; exit 1; }
  read -r -p "HTTP 宿主机映射端口 (默认 80): " http_port
  http_port="${http_port:-80}"
  read -r -p "HTTPS 宿主机映射端口 (默认 443): " https_port
  https_port="${https_port:-443}"
  read -r -p "内置 MySQL 缓冲池大小 (默认 128M，大站点可填 256M 或更高): " bp
  bp="${bp:-128M}"
  read -r -p "启用内置 Meilisearch？[Y/n] " use_search
  local search=true
  case "$use_search" in n|N|no|NO) search=false ;; esac
  local origin="https://admin.$domain"
  local cert="${QINGCI_CERT_FILE:-}" key="${QINGCI_KEY_FILE:-}"
  if [[ "$domain" = localhost ]]; then
    origin=http://admin.localhost
    [[ "$http_port" = 80 ]] || origin="http://admin.localhost:${http_port##*:}"
  else
    if [[ -t 0 && -z "$cert" ]]; then
      read -r -p "后台证书链 PEM 或 ZIP 的绝对路径（回车跳过，外部反代可跳过）: " cert
      if [[ -n "$cert" && "${cert,,}" != *.zip ]]; then
        read -r -p "对应私钥 PEM 的绝对路径: " key
      fi
    fi
    if [[ "${https_port##*:}" != 443 && ( -n "$cert" || "$https_port" != *:* ) ]]; then
      origin="https://admin.$domain:${https_port##*:}"
    fi
  fi
  local setup_token
  setup_token="$(gen_token)"

  cat > "$ENV_FILE" <<EOF
IMAGE_TAG=$release_tag
QINGCI_IPV6=${QINGCI_IPV6:-false}
TRUSTED_PROXY_CIDRS=${TRUSTED_PROXY_CIDRS:-}
MEILI_ENABLED=$search
MEILI_URL=http://127.0.0.1:7700
MEILI_MAX_INDEXING_MEMORY=128MiB
SEARCH_INDEX_SHARES=false
RP_ID=admin.$domain
RP_ORIGIN=$origin
APP_ENV=production
APP_NAME=qingci-web
SITE_DOMAIN=${domain}
HTTP_BIND=${http_port}
HTTPS_BIND=${https_port}
FORCE_HTTPS=false
SETUP_TOKEN=${setup_token}
MYSQL_BUFFER_POOL_SIZE=${bp}
UVICORN_WORKERS=2
LOG_TIMEZONE=Asia/Shanghai
EOF
  chmod 600 "$ENV_FILE"
  ok "配置已写入 ${ENV_FILE}"
  info "请在服务器私下查看 ${ENV_FILE} 中的 SETUP_TOKEN，建完管理员后可删除。请勿截图分享。"

  cmd_start
  if [[ "$domain" = localhost ]]; then
    ok "本地初始化地址 ${origin}/setup"
  elif [[ -n "$cert" ]]; then
    cmd_https "$cert" ${key:+"$key"}
  elif check_https "$origin" 2>/dev/null; then
    ok "已验证内置 HTTPS，初始化地址 ${origin}/setup"
  else
    https_hint
  fi
  warn "请务必在登录后前往「后台 → 备份」导出 FERNET_KEY 灾备密钥包离线保存！"
}

cmd_start() {
  require_docker
  [[ -s "$ENV_FILE" ]] || { err "请先运行 init"; exit 1; }
  prepare_image
  compose up -d --no-build --pull never
  wait_healthy "$(compose ps -q "$SERVICE_NAME")" 240
}

cmd_upgrade() {
  require_docker
  [[ -s "$ENV_FILE" ]] || { err "请在原部署目录升级，缺少 $ENV_FILE"; exit 1; }
  local cid previous backup_tag old_target
  cid="$(compose ps -q "$SERVICE_NAME")"
  [[ -n "$cid" ]] || { err "原容器未运行，无法备份和升级"; exit 1; }
  previous="$(docker inspect --format='{{.Image}}' "$cid")"
  old_target="$(compose config --images)"
  backup_tag="qingci-web-allinone:rollback-$(date +%Y%m%d%H%M%S)"
  docker tag "$previous" "$backup_tag"
  snapshot_db
  info "升级至 $release_tag，保留回退镜像 $backup_tag"
  IMAGE_TAG="$release_tag" prepare_image
  if IMAGE_TAG="$release_tag" compose up -d --no-build --pull never &&
      wait_healthy "$(compose ps -q "$SERVICE_NAME")" 240; then
    if grep -q '^IMAGE_TAG=' "$ENV_FILE"; then
      sed -i "s/^IMAGE_TAG=.*/IMAGE_TAG=$release_tag/" "$ENV_FILE"
    else
      printf '\nIMAGE_TAG=%s\n' "$release_tag" >> "$ENV_FILE"
    fi
    ok "升级成功，已记录镜像标签 $release_tag。"
  else
    err "启动失败，正在回退应用镜像。数据库如需恢复，请使用升级前快照。"
    docker tag "$backup_tag" "$old_target"
    compose up -d --no-build --pull never --force-recreate
    wait_healthy "$(compose ps -q "$SERVICE_NAME")" 180
    exit 1
  fi
}

cmd_status() {
  require_docker
  compose ps
  local origin
  origin="$(admin_origin 2>/dev/null || true)"
  if [[ "$origin" == https://* ]]; then
    if check_https "$origin"; then
      ok "内置 HTTPS 正常，后台地址 $origin"
    else
      https_hint
    fi
  fi
}

cmd_logs() {
  require_docker
  compose logs -f --tail=200 "$SERVICE_NAME"
}

case "${1:-}" in
  init)    cmd_init ;;
  https)   shift; cmd_https "$@" ;;
  start)   cmd_start ;;
  reindex) require_docker; compose exec -T qingci /usr/local/bin/qingci-reindex ;;
  upgrade) cmd_upgrade ;;
  backup)  require_docker; snapshot_db ;;
  status)  cmd_status ;;
  logs)    cmd_logs ;;
  *)
    echo "用法: $0 {init|https|start|upgrade|backup|reindex|status|logs}"
    exit 1
    ;;
esac
