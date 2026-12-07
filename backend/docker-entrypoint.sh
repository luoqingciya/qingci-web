#!/bin/sh
set -eu

if [ "${RUN_MIGRATIONS:-true}" = "true" ]; then
  echo "[qingci-api] running alembic upgrade head..."
  alembic upgrade head
fi

if [ -x /usr/local/bin/qingci-webssh ]; then
  echo "[qingci-api] starting rust webssh gateway on ${WEBSSH_BIND:-0.0.0.0:8001}..."
  WEBSSH_BIND="${WEBSSH_BIND:-0.0.0.0:8001}" /usr/local/bin/qingci-webssh &
fi

exec uvicorn app.main:app \
  --host 0.0.0.0 \
  --port 8000 \
  --workers "${UVICORN_WORKERS:-2}" \
  --proxy-headers \
  --forwarded-allow-ips="${FORWARDED_ALLOW_IPS:-*}"
