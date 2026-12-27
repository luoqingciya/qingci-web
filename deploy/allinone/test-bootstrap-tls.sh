#!/usr/bin/env bash
# 使用本地一体化镜像和临时 CA 测试，不访问真实域名或已有数据卷。
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
image=${1:-qingci-web-allinone:local}
docker image inspect "$image" >/dev/null
work=$(mktemp -d)
export COMPOSE_PROJECT_NAME="qingci-tls-$(openssl rand -hex 6)"
export COMPOSE_FILE=docker-compose.allinone.yml ENV_FILE=.env.allinone QINGCI_OFFLINE=1
# 防止本地开发环境变量覆盖临时部署的域名、认证源和服务配置。
unset QINGCI_CERT_FILE QINGCI_KEY_FILE SITE_DOMAIN RP_ID RP_ORIGIN APP_ENV SETUP_TOKEN MEILI_ENABLED FILE_BROWSER_SOURCE
compose() { docker compose --env-file "$ENV_FILE" -f "$COMPOSE_FILE" "$@"; }
cleanup() {
  if [[ -f "$work/.env.allinone" ]]; then compose down -v; fi
  rm -rf -- "$work"
}
trap cleanup EXIT
mkdir -p "$work/deploy"
cp deploy/compose-files.sh "$work/deploy/"
cp allinone-manage.sh "$work/"
sed "s|^    image: .*|    image: $image|" docker-compose.allinone.yml > "$work/$COMPOSE_FILE"
cd "$work"
# 仅绑定本机，使用 Docker 动态分配的端口。
printf 'example.test\n127.0.0.1:0\n127.0.0.1:0\n128M\nn\n' | bash allinone-manage.sh init >init.log
grep -q '内置 HTTPS 尚未通过验证' init.log
if grep -Eq 'https://admin.example.test/setup|SETUP_TOKEN=' init.log; then exit 1; fi

openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1 \
  -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign,cRLSign' \
  -addext 'subjectKeyIdentifier=hash' -subj /CN=TestCA -keyout ca.key -out ca.crt
docker cp ca.crt "$(compose ps -q qingci)":/usr/local/share/ca-certificates/test.crt
compose exec -T qingci sh -ec 'chmod 644 /usr/local/share/ca-certificates/test.crt; update-ca-certificates >/dev/null'
for name in example.test admin.example.test; do
  openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -keyout "$name.key" -subj "/CN=$name" -out req.pem
  openssl x509 -req -in req.pem -CA ca.crt -CAkey ca.key -CAcreateserial -days 1 \
    -extfile <(printf 'subjectAltName=DNS:%s\nauthorityKeyIdentifier=keyid:always\n' "$name") -out "$name.pem"
done
reject() {
  if bash allinone-manage.sh https "$@"; then echo '意外接受无效输入或覆盖已有证书' >&2; exit 1; fi
}
reject example.test.pem example.test.key
reject admin.example.test.pem example.test.key
compose exec -T qingci test ! -e /data/certs/admin.example.test
bash allinone-manage.sh https admin.example.test.pem admin.example.test.key
reject admin.example.test.pem admin.example.test.key
compose restart qingci
compose up -d --no-build --pull never --wait --wait-timeout 180
bash allinone-manage.sh status | grep '内置 HTTPS 正常'
port=$(compose port qingci 443)
curl --noproxy '*' --resolve "admin.example.test:${port##*:}:127.0.0.1" --cacert ca.crt \
  -fsS "https://admin.example.test:${port##*:}/api/v1/auth/setup/status" | grep '"requires_token":true'

# A multi-domain certificate can serve the default app, static sites and a proxy.
# Exercise reload twice to catch stale and duplicate 443 vhosts.
openssl x509 -req -in req.pem -CA ca.crt -CAkey ca.key -CAcreateserial -days 1 \
  -extfile <(printf 'subjectAltName=DNS:first.example.test,DNS:second.example.test,DNS:app.example.test,DNS:proxy.example.test,DNS:admin.example.test,DNS:git.example.test\nauthorityKeyIdentifier=keyid:always\n') -out multi.pem
cid=$(compose ps -q qingci)
compose exec -T qingci mkdir -p /data/certs/multi
docker cp multi.pem "$cid":/data/certs/multi/fullchain.pem
docker cp admin.example.test.key "$cid":/data/certs/multi/privkey.pem
compose exec -T qingci sh -ec '
  for slug in first second; do
    mkdir -p "/data/sites/$slug"
    echo "$slug" > "/data/sites/$slug/index.html"
    echo "$slug|$slug.example.test|0|0|0|index.html|0" >>/data/certs/.static-sites.tsv
  done
  echo "proxy.example.test|http://127.0.0.1:8001|0|20|0" >/data/certs/.proxy-rules.tsv
  qingci-reload-nginx
  qingci-reload-nginx
  grep -Fq "server_name app.example.test;" /etc/nginx/conf.d/ssl-auto.conf
  nginx -t
' >nginx-test.log 2>&1 || { cat nginx-test.log; exit 1; }
if grep -qi 'conflicting server name' nginx-test.log; then cat nginx-test.log; exit 1; fi
curl --retry 3 --retry-all-errors --noproxy '*' --resolve "git.example.test:${port##*:}:127.0.0.1" --cacert ca.crt \
  -fsS "https://git.example.test:${port##*:}/healthz" | grep -Fx ok
for slug in first second; do
  curl --retry 3 --retry-all-errors --noproxy '*' --resolve "$slug.example.test:${port##*:}:127.0.0.1" --cacert ca.crt \
    -fsS "https://$slug.example.test:${port##*:}/" | grep -Fx "$slug"
done

# 在一次性实例中用同一张 SAN 证书测试真实 Git HTTPS 认证及分块推送。
admin="https://admin.example.test:${port##*:}"
client=(curl -q --noproxy '*' -fsS --cacert ca.crt --resolve "admin.example.test:${port##*:}:127.0.0.1"
  -H "Origin: $admin" -H 'Content-Type: application/json')
printf '{"username":"backupcheck","display_name":"Test","password":"Jv!5%s","setup_token":"%s"}' \
  "$(openssl rand -hex 18)" "$(sed -n 's/^SETUP_TOKEN=//p' "$ENV_FILE")" >setup.json
"${client[@]}" -c cookies -d @setup.json "$admin/api/v1/auth/setup" -o /dev/null
"${client[@]}" -b cookies -X PUT -d '{"mode":"local"}' "$admin/api/v1/git-backup/mode" -o /dev/null
"${client[@]}" -b cookies -d '{"mode":"local","slug":"sample"}' "$admin/api/v1/git-backup/repos" |
  jq -er '.data.token | select(startswith("qgit_"))' >credential
printf '#!/bin/sh\ncat "$TEST_CREDENTIAL"\n' >askpass
chmod 700 askpass
export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_COUNT=0
export GIT_ASKPASS="$PWD/askpass" TEST_CREDENTIAL="$PWD/credential" GIT_SSL_CAINFO="$PWD/ca.crt"
git init -q -b main source
openssl rand -out source/sample.bin 2097152
git -C source add sample.bin
git -C source -c user.name=Test -c user.email=test@example.invalid commit -qm initial
git -C source -c credential.helper= -c http.proxy= -c http.followRedirects=false \
  -c "http.curloptResolve=git.example.test:${port##*:}:127.0.0.1" \
  push -q "https://git@git.example.test:${port##*:}/sample.git" main
"${client[@]}" -b cookies "$admin/api/v1/git-backup/status" | jq -e '.data.repos[0] | .has_data and .pending' >/dev/null
test "$(git -C source rev-parse main)" = "$(compose exec -T -u appuser qingci git -C /data/git-backups/repos/sample/mirror.git rev-parse main)"
echo 'Git HTTPS 推送通过'
