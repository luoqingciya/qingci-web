#!/usr/bin/env bash
# 本地镜像、匿名数据卷和容器回环地址。无需真实域名、外网或现有部署。
set -euo pipefail
image=${1:-qingci-web-allinone:local}
docker run --rm --pull never --network none -i --entrypoint /bin/bash "$image" -se <<'CHECK'
set -uo pipefail
trap 'echo "重定向测试失败，行号 $LINENO" >&2' ERR
printf 'SITE_DOMAIN=WWW.Original.test:80\nBLOCK_IP_DIRECT=true\n' >/etc/qingci/runtime.env
: >/etc/nginx/snippets/trusted-proxies.conf
sed -i 's/worker_processes  auto;/worker_processes  1;/' /etc/nginx/nginx.conf
mkdir -p /data/certs/test /data/sites/site
cd /data/certs
echo 'SITE_DOMAIN=example.test' >.runtime.env
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1 \
  -subj /CN=example.test -addext 'subjectAltName=DNS:example.test,DNS:*.example.test,DNS:legacy.test,DNS:admin.original.test' \
  -keyout test/privkey.pem -out test/fullchain.pem
echo "site" >/data/sites/site/index.html
echo "site|static.example.test|0|0|0|index.html|0" >.static-sites.tsv
echo "server { listen 127.0.0.1:8090; listen 127.0.0.1:8001; return 200 proxy; }" >/etc/nginx/conf.d/test-upstream.conf
echo "proxy.example.test|http://127.0.0.1:8090|0|20|0" >.proxy-rules.tsv
cat >.redirects.tsv <<'RULES'
www.example.test|/Old|/new|301
www.example.test|/items+(1).html|https://docs.test/v2?lang=zh&n=1#intro|302
www.example.test|/文章|/blog|302
example.test|/*|https://docs.test/home|301
example.test|/old|https://docs.test/page|302
static.example.test|/old|/new|301
proxy.example.test|/old|https://docs.test/proxy|302
legacy.test|/start|https://docs.test/legacy|302
plain.test|/|https://docs.test/plain|302
admin.example.test|/*|https://docs.test/invalid|302
admin.example.test|/|https://docs.test/invalid|302
admin.example.test|/login|https://docs.test/invalid|302
admin.example.test|/certs/|https://docs.test/invalid|302
admin.example.test|/setup|https://docs.test/invalid|302
admin.example.test|/dashboard|https://docs.test/invalid|302
admin.example.test|/old|/certs|302
admin.original.test|/LOGIN/|https://docs.test/invalid|302
admin.original.test|/old|/certs|302
www.example.test|/bad|/foo;return|301
www.example.test|/bad|/$request_uri|301
www.example.test|/bad|//invalid.test|301
RULES

request() {
  local url=$1 host=${1#*://}
  host=${host%%/*}
  curl --silent --globoff --max-time 3 --noproxy '*' --cacert test/fullchain.pem \
    --resolve "$host:80:127.0.0.1" --resolve "$host:443:127.0.0.1" \
    -o /dev/null -w '%{http_code} %{redirect_url}' "$url"
}
expect() {
  local actual
  for _ in {1..30}; do
    actual=$(request "$1" || true)
    [[ "$actual" == "$2 ${3:-}" ]] && return 0
    sleep 0.1
  done
  echo "$1 应返回 $2 ${3:-}，实际 $actual" >&2
  return 1
}
expect_camera() {
  local host=${1#*://} headers policy
  host=${host%%/*}
  headers=$(curl -sSI --max-time 3 --noproxy '*' --cacert test/fullchain.pem \
    --resolve "$host:80:127.0.0.1" --resolve "$host:443:127.0.0.1" "$1")
  policy=$(grep -i '^permissions-policy:' <<<"$headers")
  if [[ $policy != *"camera=($2)"* || $policy != *"microphone=()"* || $policy == *$'\n'* ]]; then
    echo "$1 应返回 camera=($2) 和 microphone=()，实际 $policy" >&2
    return 1
  fi
  if [[ $2 == self ]]; then
    grep -Eq '^HTTP/[^ ]+ 200' <<<"$headers"
    grep -Eiq '^content-security-policy:.*img-src [^;]*blob:' <<<"$headers"
  fi
}

qingci-reload-nginx
nginx -t >/tmp/test.log 2>&1
if grep -qi 'conflicting server name' /tmp/test.log; then cat /tmp/test.log; exit 1; fi
nginx >/dev/null 2>&1
for scheme in http https; do
  expect "$scheme://www.example.test/Old?token=ignored" 301 "$scheme://www.example.test/new"
  expect "$scheme://www.example.test/old" 200
  expect "$scheme://www.example.test/items+(1).html?token=ignored" 302 'https://docs.test/v2?lang=zh&n=1#intro'
  expect "$scheme://www.example.test/%E6%96%87%E7%AB%A0" 302 "$scheme://www.example.test/blog"
  expect "$scheme://www.example.test/bad" 200
  expect "$scheme://example.test/old" 302 https://docs.test/page
  expect "$scheme://example.test/different/path?secret=test" 301 https://docs.test/home
  for path in / /login /certs/ /setup /dashboard /other; do
    expect "$scheme://admin.example.test$path" 200
  done
  expect "$scheme://admin.original.test/LOGIN/" 200
  expect "$scheme://admin.original.test/old" 302 "$scheme://admin.original.test/certs"
  expect "$scheme://admin.example.test/old" 302 "$scheme://admin.example.test/certs"
  for path in api/health _qingci_auth nginx-health .well-known/acme-challenge/test; do
    [[ $(request "$scheme://example.test/$path") != *docs.test* ]]
  done
  expect "$scheme://static.example.test/old" 301 "$scheme://static.example.test/new"
  expect "$scheme://static.example.test/" 200
  expect "$scheme://proxy.example.test/old" 302 https://docs.test/proxy
  expect "$scheme://proxy.example.test/" 200
  for path in / /portal '/cube?from=home' /index.html; do
    expect_camera "$scheme://www.example.test$path" self
  done
  for host in admin blog share exam other static proxy; do
    expect_camera "$scheme://$host.example.test/" ''
  done
  for path in /s/example/ /uploads/example.svg /assets/example.js /api/health; do
    expect_camera "$scheme://www.example.test$path" ''
  done
  expect "$scheme://legacy.test/start" 302 https://docs.test/legacy
  expect "$scheme://legacy.test/" 404
done
expect http://unlisted.test/start 000
echo 'FORCE_HTTPS=true' >>.runtime.env
qingci-reload-nginx
expect http://www.example.test/Old 301 https://www.example.test/Old
expect https://www.example.test/Old 301 https://www.example.test/new
expect http://plain.test/ 302 https://docs.test/plain
expect http://plain.test/unmatched 404
expect http://127.0.0.1/nginx-health 200

# 配置校验失败时继续使用旧规则，随后可清空规则并热重载。
sha256sum /etc/nginx/conf.d/{redirects-auto,camera-policy}.conf >/tmp/previous.sha256
: >.redirects.tsv
echo 'SITE_DOMAIN=WWW.EXAMPLE.TEST:443' >>.runtime.env
echo 'invalid;' >/etc/nginx/conf.d/test-broken.conf
if qingci-reload-nginx >/tmp/test.log 2>&1; then exit 1; fi
unlink /etc/nginx/conf.d/test-broken.conf
sha256sum -c /tmp/previous.sha256
expect https://www.example.test/Old 301 https://www.example.test/new
qingci-reload-nginx
expect https://www.example.test/Old 200
expect_camera https://www.example.test/cube self
expect_camera https://example.test/cube ''
nginx -s quit
echo "重定向规则验证通过"
CHECK
