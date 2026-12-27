#!/bin/sh
# 两种部署均使用网关启动时的根域。变更 SITE_DOMAIN 后需同步重建网关与代理。
set -eu
domain=${SITE_DOMAIN:-localhost}
host=$(printf '%s' "${domain%%:*}" | tr '[:upper:]' '[:lower:]')
host=${host%.}
case "$host" in
    www.*|admin.*|blog.*|share.*|exam.*) host=${host#*.} ;;
esac
case "$host" in
    ''|*[!a-z0-9.-]*|.*|*.|*..*) host='' ;;
    *) host="git.$host" ;;
esac
if [ "${1:-}" = --host ]; then
    printf '%s' "$host"
    exit 0
fi

# Compose Web 由外部代理终止 TLS。未配置可信上游时不接受明文推送。
dest=/etc/nginx/conf.d/git.conf
: > "$dest"
[ -n "$host" ] || exit 0
cat > "$dest" <<NGINX
server {
    listen 80;
    listen [::]:80;
    server_name $host;
    resolver 127.0.0.11 valid=30s ipv6=off;
    set \$qc_git_upstream api:8001;
    include /etc/nginx/snippets/qingci-git-locations.conf;
}
NGINX
