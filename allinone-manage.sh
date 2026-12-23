#!/usr/bin/env bash
# ==============================================================================
# qingci-web All-in-One 单容器一键部署 / 平滑升级 / 失败自动回滚脚本
#
# 用法：
#   ./allinone-manage.sh init      # 交互式初始化配置并启动 All-in-One 容器
#   ./allinone-manage.sh upgrade   # 升级前自动备份数据库 → 拉取镜像 → 探活（失败自动回滚）
#   ./allinone-manage.sh backup    # 立即对容器内 MySQL 与 secrets.env 做一次本地快照
#   ./allinone-manage.sh status    # 查看容器健康状态与端口映射
#   ./allinone-manage.sh logs      # 追踪容器日志
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

COMPOSE_FILE="${COMPOSE_FILE:-docker-compose.allinone.yml}"
ENV_FILE="${ENV_FILE:-.env.allinone}"
SERVICE_NAME="qingci"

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
    tr -dc 'a-zA-Z0-9' </dev/urandom | head -c 24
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
    warn "容器未运行，跳过数据库升级前快照。"
    return 0
  fi
  local ts
  ts="$(date +%Y%m%d-%H%M%S)"
  local snap_path="/data/pre-upgrade-backups/mysql-${ts}.sql.gz"
  info "正在导出内置 MySQL 快照至容器内 ${snap_path} ..."
  docker exec "$cid" sh -c "
    set -eu
    mkdir -p /data/pre-upgrade-backups
    . /data/secrets.env
    mysqldump --socket=/run/mysqld/mysqld.sock -u root -p\"\${MYSQL_ROOT_PASSWORD}\" --single-transaction --routines --triggers \"\${MYSQL_DATABASE:-qingci_web}\" | gzip > '${snap_path}'
    chmod 600 '${snap_path}'
    # 仅保留最近 5 份升级前快照，避免占满磁盘
    ls -1t /data/pre-upgrade-backups/mysql-*.sql.gz 2>/dev/null | tail -n +6 | xargs -r rm -f
  "
  ok "数据库快照已保存：${snap_path}"
}

cmd_init() {
  require_docker
  info "初始化 qingci-web All-in-One 部署配置 (${ENV_FILE})"
  read -r -p "站点主域名 (如 example.com，默认 localhost): " domain
  domain="${domain:-localhost}"
  read -r -p "HTTP 宿主机映射端口 (默认 80): " http_port
  http_port="${http_port:-80}"
  read -r -p "HTTPS 宿主机映射端口 (默认 443): " https_port
  https_port="${https_port:-443}"
  read -r -p "内置 MySQL 缓冲池大小 (1G内存建议 128M，默认 256M): " bp
  bp="${bp:-256M}"
  local setup_token
  setup_token="$(gen_token)"

  cat > "$ENV_FILE" <<EOF
IMAGE_TAG=latest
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
  info "首次初始化引导口令 SETUP_TOKEN=${setup_token}（建完管理员后可从 ${ENV_FILE} 删除）"

  compose pull || warn "拉取远端镜像失败，将尝试使用本地镜像启动"
  compose up -d
  local cid
  cid="$(compose ps -q "$SERVICE_NAME")"
  wait_healthy "$cid" 120
  ok "部署完成！访问 http://${domain}:${http_port}/admin/setup 完成初始化。"
  warn "请务必在登录后前往「后台 → 备份」导出 FERNET_KEY 灾备密钥包离线保存！"
}

cmd_upgrade() {
  require_docker
  local prev_cid prev_image backup_tag
  prev_cid="$(compose ps -q "$SERVICE_NAME" 2>/dev/null || true)"
  prev_image=""
  backup_tag="qingci-web-allinone:rollback-$(date +%Y%m%d%H%M%S)"

  if [[ -n "$prev_cid" ]]; then
    prev_image="$(docker inspect --format='{{.Image}}' "$prev_cid")"
    docker tag "$prev_image" "$backup_tag"
    info "已标记当前运行镜像用于失败回滚：${backup_tag}"
    snapshot_db
  fi

  info "正在拉取最新镜像..."
  compose pull
  info "正在平滑重建容器..."
  compose up -d --remove-orphans

  local new_cid
  new_cid="$(compose ps -q "$SERVICE_NAME")"
  if wait_healthy "$new_cid" 120; then
    ok "升级成功并已通过健康检查！"
    if [[ -n "$prev_image" ]]; then
      docker rmi "$backup_tag" >/dev/null 2>&1 || true
    fi
  else
    err "新版本启动异常！正在尝试自动回滚..."
    if [[ -n "$prev_image" ]]; then
      local target_img
      target_img="$(compose config --images | head -n 1)"
      docker tag "$backup_tag" "$target_img"
      compose up -d --no-build --force-recreate
      local rb_cid
      rb_cid="$(compose ps -q "$SERVICE_NAME")"
      if wait_healthy "$rb_cid" 90; then
        warn "已自动回滚至升级前镜像，请通过 ./allinone-manage.sh logs 排查原因。"
      else
        err "自动回滚后仍未健康，请人工介入排查！"
      fi
    fi
    exit 1
  fi
}

cmd_status() {
  require_docker
  compose ps
}

cmd_logs() {
  require_docker
  compose logs -f --tail=200 "$SERVICE_NAME"
}

case "${1:-}" in
  init)    cmd_init ;;
  upgrade) cmd_upgrade ;;
  backup)  require_docker; snapshot_db ;;
  status)  cmd_status ;;
  logs)    cmd_logs ;;
  *)
    echo "用法: $0 {init|upgrade|backup|status|logs}"
    exit 1
    ;;
esac
