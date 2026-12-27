#!/usr/bin/env bash
# 使用一次性 MySQL 运行全部 Rust 测试。额外参数转发给网关 cargo test。
set -Eeuo pipefail
umask 077
cd "$(dirname "${BASH_SOURCE[0]}")"
for tool in cargo docker openssl git; do
    command -v "$tool" >/dev/null || { echo "缺少 $tool" >&2; exit 1; }
done
work=$(mktemp -d)
mysql_id=
cleanup() {
    if [[ -n "$mysql_id" ]]; then docker rm -fv "$mysql_id" >/dev/null || true; fi
    rm -rf -- "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# 连接地址仅来自刚创建的容器，不读取本机数据库配置。
password=$(openssl rand -hex 24)
mysql_id=$(docker run --rm -d -p 127.0.0.1::3306 --tmpfs /var/lib/mysql:rw,size=1200m \
    -e MYSQL_ROOT_PASSWORD="$(openssl rand -hex 24)" -e MYSQL_DATABASE=qingci_web_test \
    -e MYSQL_USER=test -e MYSQL_PASSWORD="$password" mysql:8.4.11 --innodb-buffer-pool-size=128M \
    --performance-schema="${MYSQL_PERFORMANCE_SCHEMA:-OFF}" --key-buffer-size=1M --temptable-max-ram=128M)
addr=$(docker port "$mysql_id" 3306/tcp)
[[ "$addr" =~ ^127\.0\.0\.1:[0-9]+$ ]] || { echo '测试数据库端口解析失败' >&2; exit 1; }
export TEST_DATABASE_URL="mysql://test:$password@$addr/qingci_web_test"
export DATABASE_URL="$TEST_DATABASE_URL" APP_ENV=development GATEWAY_BIND=127.0.0.1:8001
export SECRET_KEY FERNET_KEY
SECRET_KEY=$(openssl rand -hex 48)
FERNET_KEY=$(openssl rand -base64 32 | tr '+/' '-_')
export SITE_DOMAIN=localhost RP_ID=localhost RP_ORIGIN=http://localhost:5173 SETUP_TOKEN=''
export AI_ENABLED=false AI_API_KEY='' MEILI_ENABLED=false SMTP_HOST='' NOTIFY_EMAIL=''
export UPLOAD_DIR="$work/uploads" LOG_DIR="$work/logs" SITES_DIR="$work/sites" DROPS_DIR="$work/drops" CERT_DIR="$work/certs"
export GIT_BACKUP_DIR="$work/git-backups"
for ((i=0; ; i++)); do
    if docker exec "$mysql_id" sh -ec 'MYSQL_PWD=$MYSQL_PASSWORD mysql -h127.0.0.1 -utest qingci_web_test -e "SELECT 1"' >/dev/null 2>&1; then break; fi
    (( i < 90 )) || { echo '测试数据库启动超时' >&2; exit 1; }
    sleep 1
done
cargo run --manifest-path gateway/Cargo.toml --locked --bin qingci-gateway -- migrate
cargo test --manifest-path rust/Cargo.toml --locked
cargo test --manifest-path gateway/Cargo.toml --locked "$@"
printf 'Rust 后端测试完成，耗时 %s 秒\n' "$SECONDS"
