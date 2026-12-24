#!/bin/sh
set -eu

export MALLOC_ARENA_MAX="${MALLOC_ARENA_MAX:-2}"

if [ "${RUN_MIGRATIONS:-true}" = "true" ]; then
  echo "[qingci-api] running alembic upgrade head..."
  alembic upgrade head
fi

# 只为项目自带的独立搜索服务自动初始化，外部实例由管理员显式重建。
if [ "${MEILI_ENABLED:-false}" = true ] && [ "${MEILI_URL:-}" = http://meilisearch:7700 ]; then
  python -m app.cli rebuild-search --if-missing || echo "[qingci-api] search initialization failed; check the engine and run rebuild-search" >&2
fi

# 与 Web 容器和健康检查统一使用内网 IPv4。单进程 Uvicorn 绑定 :: 时可能只接受 IPv6。
# 客户端 IPv6 仍由 Nginx 接收并通过请求头转交。
API_HOST="${API_HOST:-0.0.0.0}"
if [ -r /proc/net/if_inet6 ]; then
  DEFAULT_WEBSSH_BIND="[::]:8001"
else
  DEFAULT_WEBSSH_BIND="0.0.0.0:8001"
fi
GATEWAY_BIND="${GATEWAY_BIND:-${WEBSSH_BIND:-$DEFAULT_WEBSSH_BIND}}"

# Nginx 直接调用两个服务，任一进程退出时让容器重启，避免半数接口一直返回 502。
export QINGCI_RUST_ROUTES=1
echo "[qingci-api] starting Rust gateway on ${GATEWAY_BIND}..."
GATEWAY_BIND="${GATEWAY_BIND}" /usr/local/bin/qingci-gateway &
gateway_pid=$!

uvicorn app.main:app \
  --host "${API_HOST}" \
  --port 8000 \
  --workers "${UVICORN_WORKERS:-2}" \
  --proxy-headers \
  --forwarded-allow-ips="${FORWARDED_ALLOW_IPS:-*}" &
api_pid=$!

shutdown() {
  kill -TERM "$gateway_pid" "$api_pid" 2>/dev/null || true
  wait "$gateway_pid" 2>/dev/null || true
  wait "$api_pid" 2>/dev/null || true
}
trap 'shutdown; exit 0' TERM INT
while kill -0 "$gateway_pid" 2>/dev/null && kill -0 "$api_pid" 2>/dev/null; do
  sleep 2
done
shutdown
exit 1
