#!/usr/bin/env bash
# 使用指定的网关二进制、一次性 MySQL 和本机模拟 S3，不依赖 DNS、线上配置或 GitHub。
set -Eeuo pipefail
umask 077
for tool in git docker curl node openssl jq timeout cmp; do
  command -v "$tool" >/dev/null || { echo "缺少 $tool" >&2; exit 1; }
done
root=$(cd "$(dirname "$0")/../.." && pwd)
target=${CARGO_TARGET_DIR:-$root/backend/target}
binary=$(realpath -m "${1:-$target/debug/qingci-gateway}")
[[ -x $binary ]] || { echo "请先编译 Rust 网关或传入可执行文件路径" >&2; exit 1; }
work=$(mktemp -d)
work=$(realpath "$work")
cid= gateway= mock=
stop_process() {
  if [[ -n $1 ]]; then kill "$1" 2>/dev/null || true; wait "$1" 2>/dev/null || true; fi
}
cleanup() {
  stop_process "$gateway"
  stop_process "$mock"
  if [[ -n $cid ]]; then docker rm -fv "$cid" >/dev/null 2>&1 || true; fi
  rm -r -- "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'echo "Git 备份测试失败，行号 $LINENO，最近的 HTTP 状态 ${status:-无}" >&2' ERR
mkdir "$work/app"
cd "$work/app"
password=$(openssl rand -hex 24)
cid=$(docker run --rm -d -p 127.0.0.1::3306 --tmpfs /var/lib/mysql:rw,size=1200m \
  -e MYSQL_ROOT_PASSWORD="$(openssl rand -hex 24)" -e MYSQL_DATABASE=qingci_web_test \
  -e MYSQL_USER=test -e MYSQL_PASSWORD="$password" mysql:8.4.11 \
  --innodb-buffer-pool-size=128M --performance-schema=OFF)
addr=$(docker port "$cid" 3306/tcp)
[[ $addr =~ ^127\.0\.0\.1:[0-9]+$ ]]

# 仅接收签名、对象路径和内容长度正确的请求。fail 文件模拟服务暂不可用。
node --input-type=module >mock.log 2>&1 <<'JS' &
import {createServer} from 'node:http'
import {createHash, createHmac, randomBytes} from 'node:crypto'
import {writeFileSync, appendFileSync, existsSync} from 'node:fs'
import {setTimeout as sleep} from 'node:timers/promises'
const config = {
  enabled: true, interval_hours: 1, region: 'us-east-1', bucket: 'backups', prefix: 'archive', path_style: true,
  access_key: randomBytes(16).toString('hex'), secret_key: randomBytes(32).toString('hex')
}
const hash = value => createHash('sha256').update(value).digest('hex')
const mac = (key, value) => createHmac('sha256', key).update(value).digest()
const server = createServer(async (req, res) => {
  const chunks = []
  for await (const chunk of req) chunks.push(chunk)
  const data = Buffer.concat(chunks)
  const time = req.headers['x-amz-date'] || ''
  const scope = [time.slice(0,8), config.region, 's3', 'aws4_request']
  const names = ['host','x-amz-content-sha256','x-amz-date']
  const headers = names.map(name => name + ':' + req.headers[name] + '\n').join('')
  const canonical = [req.method, req.url, '', headers, names.join(';'), hash(data)].join('\n')
  const sign = ['AWS4-HMAC-SHA256', time, scope.join('/'), hash(canonical)].join('\n')
  const signature = mac(scope.reduce(mac, 'AWS4' + config.secret_key), sign).toString('hex')
  const expected = 'AWS4-HMAC-SHA256 Credential=' + config.access_key + '/' + scope.join('/') +
    ', SignedHeaders=' + names.join(';') + ', Signature=' + signature
  if (req.headers.authorization !== expected || req.headers['x-amz-content-sha256'] !== hash(data))
    return res.writeHead(403).end()
  if (req.method === 'HEAD' && req.url === '/backups') {
    appendFileSync('requests', 'HEAD\n')
    return res.writeHead(200).end()
  }
  if (req.method !== 'PUT' || !req.url.startsWith('/backups/archive/demo/') ||
      !req.url.endsWith('.bundle') || Number(req.headers['content-length']) !== data.length)
    return res.writeHead(400).end()
  if (existsSync('fail')) {
    appendFileSync('requests', 'FAIL\n')
    return res.writeHead(503).end(config.secret_key)
  }
  writeFileSync('latest.bundle', data)
  writeFileSync('latest.key', decodeURIComponent(req.url.slice('/backups/'.length)))
  appendFileSync('requests', 'PUT\n')
  if (existsSync('hold')) {
    writeFileSync('awaiting-receipt', '')
    while (existsSync('hold')) await sleep(25)
  }
  res.writeHead(200, {ETag: '"ok"'}).end()
})
server.listen(0, '127.0.0.1', () => {
  config.endpoint = 'http://127.0.0.1:' + server.address().port
  writeFileSync('storage.json', JSON.stringify(config))
})
JS
mock=$!
for ((i=0; ;i++)); do
  kill -0 "$mock"
  if docker exec "$cid" sh -ec 'MYSQL_PWD=$MYSQL_PASSWORD mysql -h127.0.0.1 -utest qingci_web_test -e "SELECT 1"' >/dev/null 2>&1; then break; fi
  (( i < 90 )) || { echo "临时数据库启动超时" >&2; exit 1; }
  sleep 1
done
jq -er '.access_key, .secret_key' storage.json >hidden
port=$(node -e 'const s=require("node:net").createServer().listen(0,"127.0.0.1",()=>{console.log(s.address().port);s.close()})')
admin="http://admin.localhost:$port"
host="http://git.localhost:$port"
setup=$(openssl rand -hex 24)
dir="$work/git"
run=(env -i PATH="$PATH" HOME="$work" APP_ENV=development SITE_DOMAIN=localhost \
  RP_ID=admin.localhost RP_ORIGIN="$admin" CORS_ORIGINS="$admin" GATEWAY_BIND="127.0.0.1:$port" \
  GIT_BACKUP_DIR="$dir" DATABASE_URL="mysql://test:$password@$addr/qingci_web_test" \
  SECRET_KEY="$(openssl rand -hex 48)" FERNET_KEY="$(openssl rand -base64 32 | tr '+/' '-_')" \
  SETUP_TOKEN="$setup" "$binary")
client=(curl -q -sS --noproxy '*' --max-time 30 --resolve "git.localhost:$port:127.0.0.1" \
  --resolve "admin.localhost:$port:127.0.0.1")
start_gateway() {
  "${run[@]}" serve >>gateway.log 2>&1 &
  gateway=$!
  for _ in {1..100}; do
    kill -0 "$gateway"
    if "${client[@]}" -f "$host/healthz" >/dev/null 2>&1; then return; fi
    sleep 0.1
  done
  echo "网关启动超时" >&2
  exit 1
}
"${run[@]}" migrate
start_gateway
request() {
  local method=$1 url=$2
  shift 2
  echo "$method $url"
  status=$("${client[@]}" -X "$method" "$url" -D headers -o body -w '%{http_code}' "$@")
}
admin_request() {
  local method=$1 path=$2
  shift 2
  request "$method" "$admin/api/v1/$path" -H @session -H "Origin: $admin" -H 'Content-Type: application/json' "$@"
}
api() {
  admin_request "$@"
  [[ $status == 2?? ]]
  jq -e '.code == 0' body >/dev/null
}
no_secrets() {
  if grep -qFf hidden "$@"; then echo '检测到明文凭据泄漏' >&2; exit 1; else [[ $? == 1 ]]; fi
}
repo=git-backup/repos/demo
meta="$dir/repos/demo/repo.json"
check_status() {
  api GET git-backup/status
  no_secrets body headers
  jq -e "$1" body >/dev/null
}
issued() {
  grep -Eiq '^cache-control: .*no-store' headers
  jq -er '.data.token | select(startswith("qgit_"))' body >"$1"
  cat "$1" >>hidden
  no_secrets "$meta"
}

request GET "$admin/api/v1/git-backup/status"
[[ $status == 401 ]]
touch session
printf '{"username":"releasecheck","display_name":"Git backup test","password":"Qx!9%s","setup_token":"%s"}' \
  "$(openssl rand -hex 18)" "$setup" >setup.json
api POST auth/setup --data-binary @setup.json
sed -nE 's/^[Ss]et-[Cc]ookie: (qingci_session=[^;]+);.*/Cookie: \1/p' headers >session
[[ -s session ]]
request GET "$host/api/v1/git-backup/status" -H @session
[[ $status == 404 ]]
request GET "$admin/demo.git/info/refs?service=git-receive-pack"
[[ $status == 404 ]]
check_status '.data.host == "git.localhost" and .data.mode == "actions"'
api PUT git-backup/storage --data-binary @storage.json
no_secrets body "$dir/storage.json"
# 同一目标可以保留凭据，更换目标必须重填，避免将旧凭据发送到别处。
jq 'del(.access_key, .secret_key)' storage.json >keep.json
api PUT git-backup/storage --data-binary @keep.json
jq '.bucket = "another-bucket"' keep.json >changed.json
admin_request PUT git-backup/storage --data-binary @changed.json
[[ $status == 4?? ]]
api POST git-backup/test -d '{}'
grep -qx HEAD requests
check_status '.data.storage | .configured and .has_credentials and .enabled'

unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_COUNT=0
printf '#!/bin/sh\ncat "$TEST_CREDENTIAL"\n' >askpass
chmod 700 askpass
export GIT_ASKPASS="$PWD/askpass"
git init -q -b main src
git -C src config user.name Test
git -C src config user.email test@example.invalid
echo hello >src/note
git -C src add note
git -C src commit -qm initial
git -C src branch other
git -C src tag -a v1 -m tag
git -C src bundle create ../input.bundle --branches --tags
remote="http://git@git.localhost:$port/demo.git"
remote_git() {
  local token=$1
  shift
  TEST_CREDENTIAL="$PWD/$token" timeout 30 git -C src -c credential.helper= -c http.proxy= \
    -c http.version=HTTP/1.1 -c http.postBuffer=1048576 \
    -c http.followRedirects=false -c "http.curloptResolve=git.localhost:$port:127.0.0.1" "$@"
}
push() { remote_git "$1" push -q "$remote" main other refs/tags/v1; }
reject_push() {
  printf 'Authorization: Basic %s\n' "$(printf 'git:%s' "$(cat "$1")" | openssl base64 -A)" >basic
  request GET "$host/demo.git/info/refs?service=git-receive-pack" -H @basic
  [[ $status == 401 ]]
  if push "$1" >reject.log 2>&1; then echo '错误地接受了无效凭据' >&2; exit 1; fi
  no_secrets body headers reject.log
}
reject_actions() {
  printf 'Authorization: Bearer %s\n' "$(cat "$1")" >bearer
  request PUT "$host/actions/demo.bundle" -H @bearer --upload-file input.bundle
  [[ $status == "$2" ]]
  no_secrets body
}
admin_request POST git-backup/repos -d '{"slug":"demo","mode":"local"}'
[[ $status == 409 ]]
api POST git-backup/repos -d '{"slug":"demo","mode":"actions","github_repo":"example/project"}'
issued actions
reject_push actions
reject_actions actions 403 # 缺少 GitHub OIDC
check_status '.data.repos[0] | .has_token and (.has_data | not)'
api PUT git-backup/mode -d '{"mode":"local"}'
check_status '.data.mode == "local" and (.data.repos[0].has_token | not)'
reject_push actions
api POST "$repo/rotate" -d '{}'
issued local1
reject_actions local1 401
push local1
if remote_git local1 ls-remote "$remote" >reject.log 2>&1; then echo '意外允许拉取仓库' >&2; exit 1; fi
check_status '.data.repos[0] | .has_data and .pending and .last_push_at'
[[ ! -e latest.bundle ]]

# 失败时不丢暂存数据，手动重试后必须能恢复分支和带注释的标签。
verify_backup() {
  local expected_main=${2:-main} pending=${3:-false}
  check_status '.data.repos[0] | .last_backup_at and .last_key and (.last_bytes > 0) and (.last_error | not)'
  [[ $(jq -r '.data.repos[0].pending' body) == "$pending" ]]
  [[ $(jq -r '.data.repos[0].last_key' body) == "$(cat latest.key)" ]]
  [[ $(jq -r '.data.repos[0].last_bytes' body) == "$(wc -c <latest.bundle)" ]]
  git clone -q -b main "$PWD/latest.bundle" "$1"
  [[ $(git -C "$1" rev-parse main) == "$(git -C src rev-parse "$expected_main")" ]]
  [[ $(git -C "$1" rev-parse origin/other) == "$(git -C src rev-parse other)" ]]
  [[ $(git -C "$1" rev-parse v1) == "$(git -C src rev-parse v1)" ]]
}
touch fail
admin_request POST "$repo/run" -d '{}'
[[ $status == [45]?? ]]
no_secrets body
grep -qx FAIL requests
check_status '.data.repos[0] | .pending and (.last_error | contains("503")) and (.last_backup_at | not)'
rm fail
api POST "$repo/run" -d '{}'
verify_backup manual

# 同一个周期中先添加再删除标签，最终与上一次成功备份完全一致。
# 以短暂的分支/标签变更验证真实 Git 接收链路，不需要等待一小时。
previous_key=$(cat latest.key)
remote_git local1 push -q "$remote" main:refs/tags/transient
check_status '.data.repos[0].pending'
remote_git local1 push -q "$remote" :refs/tags/transient
check_status '.data.repos[0] | .has_data and (.pending | not)'
push local1
stop_process "$gateway"
gateway=
start_gateway
check_status '.data.repos[0] | .has_data and (.pending | not)'
[[ $(jq -r '.data.repos[0].last_key' body) == "$previous_key" && $(grep -cx PUT requests) == 1 ]]

echo updated >>src/note
git -C src commit -qam updated
api POST "$repo/rotate" -d '{}'
issued local2
reject_push local1
api POST "$repo/revoke" -d '{}'
reject_push local2
check_status '.data.repos[0].has_token == false'
api POST "$repo/rotate" -d '{}'
issued local3
api POST git-backup/repos -d '{"slug":"second","mode":"local"}'
issued second
reject_push second
api PUT git-backup/mode -d '{"mode":"actions"}'
check_status '.data.mode == "actions" and (.data.repos | length == 2 and all(.has_token == false))'
reject_push local3
api PUT "$repo" -d '{"mode":"actions","github_repo":"example/project"}'
issued rebound
reject_actions rebound 403
api PUT git-backup/mode -d '{"mode":"local"}'
reject_push local3 # 切回原模式也不能恢复旧凭据
api POST "$repo/rotate" -d '{}'
issued local4
# 不可压缩数据超过 Git 的 1 MiB 请求缓冲区，核实实际采用分块传输。
openssl rand -out src/random.bin 2097152
git -C src add random.bin
git -C src commit -qm 'large push'
GIT_TRACE_CURL="$PWD/chunked.log" GIT_TRACE_CURL_NO_DATA=1 GIT_TRACE_REDACT=1 push local4
grep -iq '=> Send header: Transfer-Encoding: chunked' chunked.log
no_secrets chunked.log
check_status '.data.repos[0].pending'
snapshot=$(git -C src rev-parse main)

# 只改停机后的临时卷，提前到期，重启后由定时任务归档。
stop_process "$gateway"
gateway=
jq '.pending_since = "2000-01-01T00:00:00Z" | .retry_after = null' "$meta" >updated.json
mv updated.json "$meta"
touch hold
start_gateway
for _ in {1..100}; do
  if [[ -e awaiting-receipt ]]; then break; fi
  sleep 0.1
done
[[ -e awaiting-receipt && $(grep -cx PUT requests) == 2 ]]
api GET ops/jobs
jq -e '.data.jobs[] | select(.name=="git") | .running == true' body >/dev/null
for path in ops/jobs/git/run "$repo/run"; do
  admin_request POST "$path" -d '{}'
  [[ $status == 409 ]]
done

# 旧快照已传完但服务还没回复，新推送必须能完成，且不能被旧快照的回执清掉。
scheduled_key=$(cat latest.key)
echo concurrent >>src/note
git -C src commit -qam 'push during upload'
push local4
# SIGTERM 停止接收新任务，但正在上传的快照仍须提交回执。
kill -TERM "$gateway"
sleep 0.15
kill -0 "$gateway"
rm hold
wait "$gateway"
gateway=
[[ $(jq -r '.status.last_key' "$meta") == "$scheduled_key" ]]
start_gateway
api GET ops/jobs
jq -e '.data.jobs[] | select(.name=="git") | .history[0] | .trigger=="auto" and .success' body >/dev/null
verify_backup scheduled "$snapshot" true
jq -e '.pending_since != null and .pending_since != "2000-01-01T00:00:00Z" and .sending_since == null' "$meta" >/dev/null
cmp src/random.bin scheduled/random.bin
api POST "$repo/run" -d '{}'
[[ $(grep -cx PUT requests) == 3 && $(cat latest.key) != "$scheduled_key" ]]
verify_backup final
cmp src/note final/note
cmp src/random.bin final/random.bin
no_secrets gateway.log "$dir"/*.json "$dir"/repos/*/repo.json
echo "Git 备份集成测试通过，耗时 $SECONDS 秒"
