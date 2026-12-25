#!/usr/bin/env bash
# docker exec 不继承容器入口动态生成的连接信息。只把所需变量交给普通用户。
set -euo pipefail
umask 077
set -a
# shellcheck disable=SC1090
. "${DATA_DIR:-/data}/secrets.env"
set +a
if [[ -z "${DATABASE_URL:-}" ]]; then
  # 每个字节都可百分号编码，避免密码中的 @、# 或引号破坏数据库 URL。
  enc=$(printf '%s' "${MYSQL_PASSWORD:?缺少数据库密码}" | od -An -v -tx1 | tr -d ' \n' | sed 's/../%&/g')
  export DATABASE_URL="mysql://${MYSQL_USER:-qingci_web}:$enc@127.0.0.1:3306/${MYSQL_DATABASE:-qingci_web}"
fi
unset MYSQL_ROOT_PASSWORD MYSQL_PASSWORD
export SITE_DOMAIN="${SITE_DOMAIN:-localhost}"
export RP_ID="${RP_ID:-${SITE_DOMAIN%%:*}}"
export RP_ORIGIN="${RP_ORIGIN:-https://$SITE_DOMAIN}"
export CERT_DIR="${CERT_DIR:-/data/certs}"
export CERT_RELOAD_CMD="${CERT_RELOAD_CMD:-sudo -n /usr/local/bin/qingci-reload-nginx}"
if [[ "${1:-}" = bootstrap-tls && "${2:-}" =~ ^[12]$ && $# = 2 ]]; then
  exec gosu appuser /usr/local/bin/qingci-gateway bootstrap-tls "$2"
fi
if (( $# )); then echo '无效的维护命令' >&2; exit 2; fi
export MEILI_ENABLED="${MEILI_ENABLED:-true}"
export MEILI_URL="${MEILI_URL:-http://127.0.0.1:7700}"
if [[ "$MEILI_ENABLED" != true ]]; then echo 'Meilisearch 未启用' >&2; exit 1; fi
if [[ "$MEILI_URL" = http://127.0.0.1:7700 ]]; then
  export MEILI_MASTER_KEY="${EMBEDDED_SEARCH_KEY:?缺少内置搜索密钥}"
fi
exec gosu appuser /usr/local/bin/qingci-gateway rebuild-search
