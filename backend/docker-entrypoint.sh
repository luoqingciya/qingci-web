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

# 自动探测容器内核是否启用 IPv6：启用时监听 ::（Linux 双栈同时承接 IPv4 + IPv6），
# 纯 IPv4 宿主机自动降级回 0.0.0.0。
if [ -r /proc/net/if_inet6 ]; then
  DEFAULT_API_HOST="::"
  DEFAULT_WEBSSH_BIND="[::]:8001"
else
  DEFAULT_API_HOST="0.0.0.0"
  DEFAULT_WEBSSH_BIND="0.0.0.0:8001"
fi

API_HOST="${API_HOST:-$DEFAULT_API_HOST}"
GATEWAY_BIND="${GATEWAY_BIND:-${WEBSSH_BIND:-$DEFAULT_WEBSSH_BIND}}"

if [ -x /usr/local/bin/qingci-gateway ]; then
  echo "[qingci-api] starting rust gateway (public read + webssh) on ${GATEWAY_BIND}..."
  GATEWAY_BIND="${GATEWAY_BIND}" /usr/local/bin/qingci-gateway &
fi

exec uvicorn app.main:app \
  --host "${API_HOST}" \
  --port 8000 \
  --workers "${UVICORN_WORKERS:-2}" \
  --proxy-headers \
  --forwarded-allow-ips="${FORWARDED_ALLOW_IPS:-*}"
