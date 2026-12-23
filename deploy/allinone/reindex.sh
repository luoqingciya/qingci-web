#!/bin/sh
# docker exec 不继承启动脚本生成的环境变量，按启动时的方式读取持久化配置。
set -eu
cd /app
set -a
. "${DATA_DIR:-/data}/secrets.env"
set +a
export MEILI_ENABLED="${MEILI_ENABLED:-true}"
export MEILI_URL="${MEILI_URL:-http://127.0.0.1:7700}"
if [ "$MEILI_ENABLED" != true ]; then echo 'Meilisearch 未启用' >&2; exit 1; fi
if [ "$MEILI_URL" = http://127.0.0.1:7700 ]; then
  export MEILI_MASTER_KEY="${EMBEDDED_SEARCH_KEY:?缺少内置搜索密钥}"
fi
export SITE_DOMAIN="${SITE_DOMAIN:-localhost}"
export RP_ID="${RP_ID:-${SITE_DOMAIN%%:*}}"
export RP_ORIGIN="${RP_ORIGIN:-https://$SITE_DOMAIN}"
if [ -z "${DATABASE_URL:-}" ]; then
  enc=$(python -c 'import os,urllib.parse; print(urllib.parse.quote(os.environ["MYSQL_PASSWORD"],safe=""))')
  export DATABASE_URL="mysql+asyncmy://${MYSQL_USER:-qingci_web}:$enc@127.0.0.1:3306/${MYSQL_DATABASE:-qingci_web}"
fi
exec gosu appuser python -m app.cli rebuild-search
