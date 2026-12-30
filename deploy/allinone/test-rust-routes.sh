#!/usr/bin/env bash
# 仅测试本地镜像。使用随机端口、新数据库和匿名卷，不读取部署目录中的密钥。
set -euo pipefail
umask 077
image=${1:-qingci-web-allinone:local}
for dep in docker curl openssl jq; do command -v "$dep" >/dev/null; done
docker image inspect "$image" >/dev/null
bash "$(dirname "$0")/test-redirects.sh" "$image"
work=$(mktemp -d)
cid=
cleanup() {
  if [[ -n "$cid" ]]; then
    docker rm -fv "$cid" >/dev/null
  fi
  rm -rf -- "$work"
}
trap cleanup EXIT
trap 'echo "Rust 路由测试失败，行号 $LINENO" >&2' ERR
token=$(openssl rand -hex 24)
printf 'SETUP_TOKEN=%s\n' "$token" > "$work/bootstrap.env"
mkdir -p "$work/host/docs"
printf 'read-only' > "$work/host/docs/note.txt"
printf 'hidden' > "$work/host/.env"
ln -s /etc/passwd "$work/host/link"
chmod 755 "$work/host" "$work/host/docs"
chmod 644 "$work/host/docs/note.txt"
cid=$(docker run --mount "type=bind,src=$work/host,dst=/mnt/host-files,readonly"  --detach --publish 127.0.0.1::80 --env-file "$work/bootstrap.env" \
  -e SITE_DOMAIN=localhost -e RP_ID=admin.localhost -e RP_ORIGIN=http://admin.localhost \
  -e MEILI_ENABLED=true -e SEARCH_INDEX_SHARES=true "$image")
address=$(docker port "$cid" 80)
for _ in {1..180}; do
  if docker exec "$cid" sh -ec 'curl -fsS http://127.0.0.1:8001/api/v1/health >/dev/null' 2>/dev/null; then break; fi
  [[ $(docker inspect -f '{{.State.Running}}' "$cid") == true ]]
  sleep 1
done
docker exec "$cid" sh -ec 'test ! -e /opt/venv && ! command -v python3 && ! command -v uvicorn'
docker exec --user appuser "$cid" sh -ec '
  git --version
  test -w /data/git-backups
  test "$(stat -c %a /data/git-backups)" = 700
'
request() {
  local method=$1 path=$2
  shift 2
  local -a headers=(-H 'Content-Type: application/json')
  if [[ ${1-} == -F ]]; then headers=(); fi
  echo "$method $path"
  status=$(curl -sS --noproxy '*' --max-time 6 -X "$method" "http://$address$path" \
    -H 'Host: admin.localhost' -H 'Origin: http://admin.localhost' "${headers[@]}" \
    -H "@$work/session" -D "$work/headers" -o "$work/body" -w '%{http_code}' "$@")
}
api() {
  request "$@"
  [[ $status == 2?? ]]
  jq -e '.code == 0' "$work/body" >/dev/null
}
rust_header() { grep -Eiq '^x-qingci-runtime: rust[[:space:]]*$' "$work/headers"; }
rust_api() { api "$@"; rust_header; }
touch "$work/session"
request GET /index.html
[[ $status == 200 ]]
grep -Eiq '^cache-control: no-cache, must-revalidate' "$work/headers"
grep -Eiq '^x-robots-tag: noindex, nofollow' "$work/headers"
entry=$(grep -Eo '/assets/index-[a-zA-Z0-9_-]+\.js' "$work/body" | head -1)
request GET "$entry"
[[ $status == 200 ]]
grep -Eiq '^cache-control: public, max-age=31536000, immutable' "$work/headers"
mv "$work/body" "$work/entry"
request GET "$entry" -H 'Accept-Encoding: gzip'
[[ $status == 200 ]]
grep -Eiq '^content-encoding: gzip' "$work/headers"
grep -Eiq '^vary: .*accept-encoding' "$work/headers"
gzip -dc "$work/body" | cmp - "$work/entry"
docker exec "$cid" cat "/usr/share/nginx/html$entry.gz" | cmp - "$work/body"
request GET "$entry.gz"
[[ $status == 404 ]]
request GET /assets/missing.js
[[ $status == 404 ]]
rust_api GET /api/v1/health
jq -e '.data.status == "ok"' "$work/body" >/dev/null
rust_api GET /api/v1/health/db
jq -e '.data.database == "up"' "$work/body" >/dev/null
request GET /api/v1/gateway/health
[[ $status == 200 ]]
jq -e '.service == "qingci-gateway"' "$work/body" >/dev/null
printf '{"username":"releasecheck","display_name":"Release test","password":"Qx!9%s","setup_token":"%s"}' \
  "$(openssl rand -hex 18)" "$token" > "$work/setup.json"
rust_api POST /api/v1/auth/setup --data-binary "@$work/setup.json"
sed -nE 's/^[Ss]et-[Cc]ookie: (qingci_session=[^;]+);.*/Cookie: \1/p' "$work/headers" > "$work/session"
[[ -s "$work/session" ]]
# Check both the mount policy and the API. Root cannot write, the app can read.
docker exec "$cid" sh -ec '! touch /mnt/host-files/forbidden 2>/dev/null'
rust_api GET '/api/v1/platform/files?root=host'
jq -e '.data.entries | map(.name) == ["docs"]' "$work/body" >/dev/null
request GET '/api/v1/platform/files/content?root=host&path=docs%2Fnote.txt&preview=true'
[[ "$status" == 200 && "$(cat "$work/body")" == read-only ]]
grep -Eiq '^cache-control: .*no-store' "$work/headers"
request GET '/api/v1/platform/files/content?root=host&path=docs%2Fnote.txt'
[[ "$status" == 200 ]]
grep -Eiq '^content-disposition: attachment' "$work/headers"
for forbidden in 'host&path=link' 'host&path=.env' 'host&path=..%2Fetc%2Fpasswd' 'uploads&path=proctor%2Fimage.jpg' 'unknown&path=docs'; do
  request GET "/api/v1/platform/files/content?root=$forbidden"
  [[ "$status" == 404 ]]
done
rust_api PUT /api/v1/ops/runtime-settings -d '{"image_quality":71}'
printf '%s' 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=' |
  base64 -d > "$work/pixel.png"
rust_api POST /api/v1/upload -F 'scene=blog_image' -F "file=@$work/pixel.png"
jq -e '.data.quality == 71 and .data.mime == "image/webp" and (.data.thumb_url | endswith(".webp"))' "$work/body" >/dev/null
upload=$(jq -er '.data.url | ltrimstr("/uploads/")' "$work/body")
request GET "/api/v1/platform/files/content?root=uploads&path=$upload&preview=true"
[[ $status == 200 ]]
grep -Eiq '^content-type: image/webp' "$work/headers"
api POST /api/v1/blog/admin/posts -d '{"title":"Rust migration","content":"v1"}'
post=$(jq -er '.data.id' "$work/body")
api PATCH "/api/v1/blog/admin/posts/$post" -d '{"title":"Rust migration v2"}'
api POST "/api/v1/blog/admin/posts/$post/publish" -d '{"status":1}'
slug=$(jq -er '.data.slug' "$work/body")
rust_api POST /api/v1/search/rebuild

rust_api GET /api/v1/auth/setup/status
jq -e '.data.initialized' "$work/body" >/dev/null
rust_api GET /api/v1/auth/me
jq -e '.data.username == "releasecheck"' "$work/body" >/dev/null

rust_api POST /api/v1/ws/todos -d '{"title":"Review","due_at":"2021-09-01T08:00:00+08:00"}'
[[ $status == 201 ]]
todo=$(jq -er '.data.id' "$work/body")
rust_api PATCH "/api/v1/ws/todos/$todo" -d '{"title":"Review Rust","priority":2}'
rust_api GET "/api/v1/ws/todos/$todo"
jq -e '.data.title == "Review Rust" and .data.priority == 2 and .data.due_at == "2021-09-01T00:00:00Z"' "$work/body" >/dev/null
rust_api GET '/api/v1/ws/todos?status=0&due=overdue&keyword=Rust&tz_offset_minutes=-480'
jq -e --argjson id "$todo" '.data.total == 1 and .data.items[0].id == $id and .data.items[0].overdue' "$work/body" >/dev/null
rust_api GET '/api/v1/ws/todos?due=today&tz_offset_minutes=-480'
jq -e '.data.total == 0' "$work/body" >/dev/null

rust_api POST /api/v1/ws/notes -d '{"content":"Draft #first"}'
[[ $status == 201 ]]
note=$(jq -er '.data.id' "$work/body")
rust_api PATCH "/api/v1/ws/notes/$note" -d '{"content":"Review #rust"}'
rust_api GET "/api/v1/ws/notes/$note"
jq -e '.data.content == "Review #rust" and .data.tags == ["rust"]' "$work/body" >/dev/null
rust_api GET '/api/v1/ws/notes?tag=rust&keyword=Review'
jq -e --argjson id "$note" '.data.total == 1 and .data.items[0].id == $id' "$work/body" >/dev/null
rust_api GET '/api/v1/ws/notes?tag=first'
jq -e '.data.total == 0' "$work/body" >/dev/null

rust_api GET '/api/v1/ws/dashboard?tz_offset_minutes=-480'
jq -e --argjson todo "$todo" --argjson post "$post" '
  .data.recent_posts[0].id == $post and .data.drafts_count == 0 and .data.notes_count == 1 and
  .data.todos == {"pending":1,"due_today":0,"overdue":1} and .data.due_tasks[0].id == $todo
' "$work/body" >/dev/null
rust_api PATCH "/api/v1/ws/todos/$todo/status" -d '{"status":1}'
jq -e '.data.status == 1 and .data.overdue == false' "$work/body" >/dev/null
rust_api GET '/api/v1/ws/todos?due=overdue'
jq -e '.data.total == 0' "$work/body" >/dev/null
rust_api DELETE "/api/v1/ws/todos/$todo"
rust_api DELETE "/api/v1/ws/notes/$note"
for path in "ws/todos/$todo" "ws/notes/$note"; do
  request GET "/api/v1/$path"
  rust_header
  [[ $status == 404 ]]
done
rust_api GET /api/v1/ws/dashboard
jq -e '.data.notes_count == 0 and .data.todos.pending == 0 and .data.due_tasks == []' "$work/body" >/dev/null

# 从管理接口保存到 Nginx 实际响应，检查热重载后精确路径确实优先。
check_redirect() {
  local path=$1 code=$2 target=$3
  for _ in {1..30}; do
    if [[ $(curl -sS --noproxy '*' --max-time 3 -o /dev/null -w '%{http_code} %{redirect_url}' \
      -H 'Host: legacy.test' "http://$address$path") == "$code $target" ]]; then return 0; fi
    sleep .1
  done
  echo "重定向未生效 $path" >&2
  return 1
}
rust_api POST /api/v1/platform/redirects -d '{"name":"whole","domain":"legacy.test","source_path":"/*","target_url":"https://new.test/"}'
whole=$(jq -er '.data | select(.reload_ok) | .id' "$work/body")
rust_api POST /api/v1/platform/redirects -d '{"name":"exact","domain":"legacy.test","source_path":"/old","target_url":"https://new.test/post?from=old","status_code":301}'
exact=$(jq -er '.data | select(.reload_ok) | .id' "$work/body")
check_redirect '/old?unused=yes' 301 'https://new.test/post?from=old'
check_redirect /other 302 'https://new.test/'
rust_api PUT "/api/v1/platform/redirects/$exact" -d '{"enabled":false}'
check_redirect /old 302 'https://new.test/'
rust_api DELETE "/api/v1/platform/redirects/$exact"
rust_api DELETE "/api/v1/platform/redirects/$whole"

rust_api PUT /api/v1/home/config -d '{"theme":{"home_widgets":[]}}'
rust_api PUT /api/v1/home/config -d '{"theme":{"accent":"#1234AB"},"about_content":"Rust test"}'
rust_api GET /api/v1/home/config
jq -e '.data.theme.accent == "#1234ab" and .data.theme.home_widgets == []' "$work/body" >/dev/null
rust_api GET "/api/v1/blog/admin/posts/$post/revisions"
revision=$(jq -er '.data[0].id' "$work/body")
rust_api GET "/api/v1/blog/admin/posts/$post/revisions/$revision"
request GET "/social-card/$slug"
rust_header
[[ $status == 200 ]]
grep -Fq 'Rust migration v2' "$work/body"
grep -Fq 'http-equiv="refresh"' "$work/body"
request GET /social-card/_/meta
[[ $status == 404 ]]
curl -fsS --noproxy '*' --max-time 6 "http://$address/$slug?utm_source=test" \
  -H 'Host: blog.localhost' -A TelegramBot -H 'X-Qingci-Page: /wrong' -D "$work/headers" -o "$work/body"
rust_header
grep -Eiq '^vary: .*user-agent' "$work/headers"
grep -Fq 'property="og:title" content="Rust migration v2"' "$work/body"
grep -Fq 'name="twitter:image"' "$work/body"
if grep -Eq 'http-equiv="refresh"|utm_source|/wrong' "$work/body"; then exit 1; fi
curl -fsS --noproxy '*' --max-time 6 "http://$address/$slug" -H 'Host: blog.localhost' \
  -A 'Mozilla/5.0 MicroMessenger' -D "$work/headers" -o "$work/body"
grep -Eiq '^vary: .*user-agent' "$work/headers"
grep -Fq 'id="app"' "$work/body"
grep -Fq 'application/ld+json' "$work/body"
grep -Fq 'BreadcrumbList' "$work/body"
grep -Fq 'src="/assets/' "$work/body"
if grep -Eq 'an error occurred|<!--# include' "$work/body"; then exit 1; fi
request GET /qc-entry.html
[[ $status == 404 ]]
request GET /social-card/_/page
[[ $status == 404 ]]
request GET /social-card/_/resolve
[[ $status == 404 ]]
rust_api PATCH "/api/v1/blog/admin/posts/$post" -d '{"slug":"new-permalink"}'
for ua in 'Mozilla/5.0 MicroMessenger' QQShare WeChatShare; do
  response=$(curl -fsS --noproxy '*' --max-time 6 "http://$address/$slug" -H 'Host: blog.localhost' \
    -A "$ua" -w '%{http_code} %{redirect_url}' -o /dev/null)
  [[ $response == '301 '*'/new-permalink' ]]
done
rust_api GET /api/v1/ops/performance
jq -e '.data.gateway.active >= 1 and .data.database.unindexed != null and (.data.series|length) == 60' "$work/body" >/dev/null
rust_api GET /api/v1/search/status
jq -e '.data.available' "$work/body" >/dev/null
rust_api POST /api/v1/share/admin/shares -d '{"content":"rustmigrationtest"}'
share=$(jq -er '.data.id' "$work/body")
for _ in {1..20}; do
  rust_api GET '/api/v1/search?q=rustmigrationtest&type=share'
  if jq -e '.data.total == 1' "$work/body" >/dev/null; then break; fi
  sleep 0.25
done
jq -e '.data.total == 1 and .data.degraded == false' "$work/body" >/dev/null
rust_api PATCH "/api/v1/share/admin/shares/$share" -d '{"content":"Updated"}'
rust_api DELETE "/api/v1/share/admin/shares/$share"
rust_api GET '/api/v1/search?q=rustmigrationtest&type=share'
jq -e '.data.total == 0' "$work/body" >/dev/null
rust_api POST /api/v1/auth/logout
request GET /api/v1/platform/files
[[ $status == 401 ]]
# 故意保留旧 Cookie，验证服务端已经撤销会话。
for path in auth/me ws/dashboard ws/todos ws/notes; do
  request GET "/api/v1/$path"
  rust_header
  [[ $status == 401 ]]
done
echo "Rust 路由验证通过"
