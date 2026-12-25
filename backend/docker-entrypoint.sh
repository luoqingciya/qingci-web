#!/bin/sh
set -eu

export MALLOC_ARENA_MAX="${MALLOC_ARENA_MAX:-2}"

if [ "${RUN_MIGRATIONS:-true}" = "true" ]; then
  echo "[qingci-api] running qingci-gateway migrate..."
  qingci-gateway migrate
fi

# 只为项目自带的独立搜索服务自动初始化，外部实例由管理员显式重建。
if [ "${MEILI_ENABLED:-false}" = true ] && [ "${MEILI_URL:-}" = http://meilisearch:7700 ]; then
  qingci-gateway rebuild-search --if-missing || echo "[qingci-api] search initialization failed; check the engine and run rebuild-search" >&2
fi

export GATEWAY_BIND="${GATEWAY_BIND:-${WEBSSH_BIND:-0.0.0.0:8001}}"
exec qingci-gateway
