#!/usr/bin/env bash
# 仅使用本次命令创建的临时服务，开发和生产数据库均不参与。
set -euo pipefail
cd "$(dirname "$0")"
workers=${TEST_WORKERS:-6}
[[ "$workers" =~ ^[1-6]$ ]] || { echo 'TEST_WORKERS 应为 1 到 6' >&2; exit 2; }
.venv/bin/python -c 'import xdist, qingci_accel'
IP2REGION_XDB=$(bash tests/prepare_xdb.sh)
export IP2REGION_XDB
mysql_id=
search_id=
cleanup() {
  for id in "$mysql_id" "$search_id"; do
    if [[ -n "$id" ]]; then docker rm -fv "$id" >/dev/null || true; fi
  done
}
trap cleanup EXIT

password=$(openssl rand -hex 24)
MEILI_TEST_KEY=$(openssl rand -hex 24)
export MEILI_TEST_KEY
mysql_id=$(docker run -d -p 127.0.0.1::3306 --tmpfs /var/lib/mysql:rw,size=1200m \
  -e MYSQL_ROOT_PASSWORD="$(openssl rand -hex 24)" -e MYSQL_DATABASE=qingci_web_test \
  -e MYSQL_USER=test -e MYSQL_PASSWORD="$password" mysql:8.4.11 --innodb-buffer-pool-size=128M)
search_id=$(docker run -d -p 127.0.0.1::7700 -e MEILI_ENV=production \
  -e MEILI_MASTER_KEY="$MEILI_TEST_KEY" -e MEILI_NO_ANALYTICS=true \
  -e MEILI_MAX_INDEXING_MEMORY=128MiB -e MEILI_MAX_INDEXING_THREADS=1 getmeili/meilisearch:v1.12.8)
mysql_addr=$(docker port "$mysql_id" 3306/tcp)
search_addr=$(docker port "$search_id" 7700/tcp)
export TEST_DATABASE_URL="mysql+asyncmy://test:$password@$mysql_addr/qingci_web_test"
export MEILI_TEST_URL="http://$search_addr"
for _ in {1..90}; do
  if docker exec "$mysql_id" sh -ec 'MYSQL_PWD=$MYSQL_PASSWORD mysql -h127.0.0.1 -utest -e "SELECT 1"' >/dev/null 2>&1 &&
     curl --noproxy '*' -fs "$MEILI_TEST_URL/health" >/dev/null; then
    docker exec -i "$mysql_id" sh -ec 'MYSQL_PWD=$MYSQL_ROOT_PASSWORD mysql -uroot' <tests/worker_databases.sql
    .venv/bin/python -m pytest -n "$workers" --dist=worksteal -ra "$@"
    exit 0
  fi
  sleep 1
done
echo "临时 MySQL 或 Meilisearch 在 90 秒内未就绪" >&2
exit 1
