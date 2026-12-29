#!/usr/bin/env bash
# 仅使用本地分容器 Web 镜像和回环接口，模拟外部 TLS 代理与 API。
set -euo pipefail
image=${1:-qingci-web-web:local}
for env in production development; do
  docker run --rm --pull never --network none -i --entrypoint /bin/sh \
    -e APP_ENV="$env" -e SITE_DOMAIN=WWW.Localhost:5173 -e TRUSTED_PROXY_CIDRS=127.0.0.1,::1 "$image" -se <<'CHECK'
/docker-entrypoint.d/15-trusted-proxies.sh
/docker-entrypoint.d/16-camera-policy.sh
/docker-entrypoint.d/17-git-host.sh
sed -i 's/worker_processes  auto;/worker_processes  1;/' /etc/nginx/nginx.conf
sed -i 's/api:8001/127.0.0.1:8001/' /etc/nginx/conf.d/git.conf
sed -i 's/set $api_host api;/set $api_host 127.0.0.1;/' /etc/nginx/conf.d/default.conf
cat >/etc/nginx/conf.d/test-upstream.conf <<'NGINX'
server {
    listen 127.0.0.1:8001;
    access_log off;
    location = /api/v1/git-backup/repos/demo/run {
        if ($host != admin.localhost) { return 400; }
        if ($http_cookie != "test-session=1") { return 401; }
        return 200 "archive";
    }
    location / {
        if ($host != git.localhost) { return 400; }
        if ($http_authorization != "Bearer test") { return 401; }
        if ($http_x_github_oidc != "test-oidc") { return 401; }
        return 200 "$http_x_forwarded_proto";
    }
}
NGINX
nginx -t
nginx
request() {
    wget -q -O- --header='Host: git.localhost' --header='Authorization: Bearer test' \
      --header='X-GitHub-OIDC: test-oidc' "$@"
}
url=http://127.0.0.1
cd /usr/share/nginx/html
entry=$(grep -Eo '/assets/index-[a-zA-Z0-9_-]+\.js' index.html | head -1)
test -n "$entry"
gzip -dc ".$entry.gz" | cmp - ".$entry"
wget -S -O /dev/null --header='Host: www.localhost' --header='Accept-Encoding: gzip' \
    "$url$entry" 2>/tmp/entry-headers
grep -iq 'Content-Encoding: gzip' /tmp/entry-headers
grep -iq 'Cache-Control: public, max-age=31536000, immutable' /tmp/entry-headers
grep -iq 'Vary: Accept-Encoding' /tmp/entry-headers
if wget -q -O /dev/null --header='Host: www.localhost' "$url$entry.gz"; then exit 1; fi
test "$(wget -q -O- --post-data=x --header='Host: admin.localhost' --header='Cookie: test-session=1' \
    "$url/api/v1/git-backup/repos/demo/run")" = archive
for path in /api /api/health /api/v2/health; do
    wget -S -O /dev/null --header='Host: admin.localhost' "$url$path" 2>&1 | grep -q '404 Not Found'
done
test "$(request --header='X-Forwarded-Proto: https' "$url/healthz")" = https
if request --header='X-Forwarded-Proto: https' "$url/api/v1/" 2>/dev/null; then exit 1; fi
if [ "$APP_ENV" = development ]; then
    test "$(request "$url/healthz")" = http
    if request --header='X-Forwarded-For: 203.0.113.40' "$url/healthz" 2>/dev/null; then exit 1; fi
elif request "$url/healthz" 2>/dev/null; then
    exit 1
fi
nginx -s quit
echo "Git 入口代理验证通过 ($APP_ENV)"
CHECK
done
