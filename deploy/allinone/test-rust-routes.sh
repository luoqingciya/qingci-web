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
signal_python() {
  docker exec "$cid" sh -ec '
    found=0
    for d in /proc/[0-9]*; do
      case "$(cat "$d/comm" 2>/dev/null)" in
        python|uvicorn) kill "-$1" "${d##*/}"; found=1 ;;
      esac
    done
    test "$found" = 1
  ' sh "$1"
}
cleanup() {
  if [[ -n "$cid" ]]; then
    signal_python CONT >/dev/null 2>&1 || true
    docker rm -fv "$cid" >/dev/null
  fi
  rm -rf -- "$work"
}
trap cleanup EXIT
trap 'echo "Rust 路由测试失败，行号 $LINENO" >&2' ERR
token=$(openssl rand -hex 24)
printf 'SETUP_TOKEN=%s\n' "$token" > "$work/bootstrap.env"
cid=$(docker run --detach --publish 127.0.0.1::80 --env-file "$work/bootstrap.env" \
  -e SITE_DOMAIN=localhost -e RP_ID=admin.localhost -e RP_ORIGIN=http://admin.localhost \
  -e MEILI_ENABLED=true -e SEARCH_INDEX_SHARES=true "$image")
address=$(docker port "$cid" 80)
for _ in {1..180}; do
  if docker exec "$cid" sh -ec 'curl -fsS http://127.0.0.1:8000/api/health >/dev/null &&
      curl -fsS http://127.0.0.1:8001/health >/dev/null' 2>/dev/null; then break; fi
  [[ $(docker inspect -f '{{.State.Running}}' "$cid") == true ]]
  sleep 1
done
# 直连旧端口，确认部署模式下没有双重注册。
for path in home/config share/shares auth/me search blog/admin/posts/1/revisions \
            ws/dashboard ws/todos ws/todos/1 ws/todos/1/status ws/notes ws/notes/1; do
  [[ $(docker exec "$cid" curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:8000/api/$path") == 404 ]]
done

request() {
  local method=$1 path=$2
  shift 2
  echo "$method $path"
  status=$(curl -sS --noproxy '*' --max-time 6 -X "$method" "http://$address$path" \
    -H 'Host: admin.localhost' -H 'Origin: http://admin.localhost' -H 'Content-Type: application/json' \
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
printf '{"username":"releasecheck","display_name":"Release test","password":"Qx!9%s","setup_token":"%s"}' \
  "$(openssl rand -hex 18)" "$token" > "$work/setup.json"
api POST /api/auth/setup --data-binary "@$work/setup.json"
sed -nE 's/^[Ss]et-[Cc]ookie: (qingci_session=[^;]+);.*/Cookie: \1/p' "$work/headers" > "$work/session"
[[ -s "$work/session" ]]
api POST /api/blog/admin/posts -d '{"title":"Rust migration","content":"v1"}'
post=$(jq -er '.data.id' "$work/body")
api PATCH "/api/blog/admin/posts/$post" -d '{"title":"Rust migration v2"}'
api POST "/api/blog/admin/posts/$post/publish" -d '{"status":1}'
slug=$(jq -er '.data.slug' "$work/body")
api POST /api/search/rebuild

# 暂停而非结束 Python，避免触发进程监督器退出。所有验证都通过 Nginx。
signal_python STOP
rust_api GET /api/auth/setup/status
jq -e '.data.initialized' "$work/body" >/dev/null
rust_api GET /api/auth/me
jq -e '.data.username == "releasecheck"' "$work/body" >/dev/null

# 工作台复用 Python 签发的会话。固定过去的到期时间，避免跨日导致断言不稳定。
rust_api POST /api/ws/todos -d '{"title":"Review","due_at":"2021-09-01T08:00:00+08:00"}'
[[ $status == 201 ]]
todo=$(jq -er '.data.id' "$work/body")
rust_api PATCH "/api/ws/todos/$todo" -d '{"title":"Review Rust","priority":2}'
rust_api GET "/api/ws/todos/$todo"
jq -e '.data.title == "Review Rust" and .data.priority == 2 and .data.due_at == "2021-09-01T00:00:00Z"' "$work/body" >/dev/null
rust_api GET '/api/ws/todos?status=0&due=overdue&keyword=Rust&tz_offset_minutes=-480'
jq -e --argjson id "$todo" '.data.total == 1 and .data.items[0].id == $id and .data.items[0].overdue' "$work/body" >/dev/null
rust_api GET '/api/ws/todos?due=today&tz_offset_minutes=-480'
jq -e '.data.total == 0' "$work/body" >/dev/null

rust_api POST /api/ws/notes -d '{"content":"Draft #first"}'
[[ $status == 201 ]]
note=$(jq -er '.data.id' "$work/body")
rust_api PATCH "/api/ws/notes/$note" -d '{"content":"Review #rust"}'
rust_api GET "/api/ws/notes/$note"
jq -e '.data.content == "Review #rust" and .data.tags == ["rust"]' "$work/body" >/dev/null
rust_api GET '/api/ws/notes?tag=rust&keyword=Review'
jq -e --argjson id "$note" '.data.total == 1 and .data.items[0].id == $id' "$work/body" >/dev/null
rust_api GET '/api/ws/notes?tag=first'
jq -e '.data.total == 0' "$work/body" >/dev/null

rust_api GET '/api/ws/dashboard?tz_offset_minutes=-480'
jq -e --argjson todo "$todo" --argjson post "$post" '
  .data.recent_posts[0].id == $post and .data.drafts_count == 0 and .data.notes_count == 1 and
  .data.todos == {"pending":1,"due_today":0,"overdue":1} and .data.due_tasks[0].id == $todo
' "$work/body" >/dev/null
rust_api PATCH "/api/ws/todos/$todo/status" -d '{"status":1}'
jq -e '.data.status == 1 and .data.overdue == false' "$work/body" >/dev/null
rust_api GET '/api/ws/todos?due=overdue'
jq -e '.data.total == 0' "$work/body" >/dev/null
rust_api DELETE "/api/ws/todos/$todo"
rust_api DELETE "/api/ws/notes/$note"
for path in "ws/todos/$todo" "ws/notes/$note"; do
  request GET "/api/$path"
  rust_header
  [[ $status == 404 ]]
done
rust_api GET /api/ws/dashboard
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
rust_api POST /api/platform/redirects -d '{"name":"whole","domain":"legacy.test","source_path":"/*","target_url":"https://new.test/"}'
whole=$(jq -er '.data | select(.reload_ok) | .id' "$work/body")
rust_api POST /api/platform/redirects -d '{"name":"exact","domain":"legacy.test","source_path":"/old","target_url":"https://new.test/post?from=old","status_code":301}'
exact=$(jq -er '.data | select(.reload_ok) | .id' "$work/body")
check_redirect '/old?unused=yes' 301 'https://new.test/post?from=old'
check_redirect /other 302 'https://new.test/'
rust_api PUT "/api/platform/redirects/$exact" -d '{"enabled":false}'
check_redirect /old 302 'https://new.test/'
rust_api DELETE "/api/platform/redirects/$exact"
rust_api DELETE "/api/platform/redirects/$whole"

rust_api PUT /api/home/config -d '{"theme":{"home_widgets":[]}}'
rust_api PUT /api/home/config -d '{"theme":{"accent":"#1234AB"},"about_content":"Rust test"}'
rust_api GET /api/home/config
jq -e '.data.theme.accent == "#1234ab" and .data.theme.home_widgets == []' "$work/body" >/dev/null
rust_api GET "/api/blog/admin/posts/$post/revisions"
revision=$(jq -er '.data[0].id' "$work/body")
rust_api GET "/api/blog/admin/posts/$post/revisions/$revision"
request GET "/social-card/$slug"
rust_header
[[ $status == 200 ]]
grep -Fq 'Rust migration v2' "$work/body"
rust_api GET /api/search/status
jq -e '.data.available' "$work/body" >/dev/null
rust_api POST /api/share/admin/shares -d '{"content":"rustmigrationtest"}'
share=$(jq -er '.data.id' "$work/body")
for _ in {1..20}; do
  rust_api GET '/api/search?q=rustmigrationtest&type=share'
  if jq -e '.data.total == 1' "$work/body" >/dev/null; then break; fi
  sleep 0.25
done
jq -e '.data.total == 1 and .data.degraded == false' "$work/body" >/dev/null
rust_api PATCH "/api/share/admin/shares/$share" -d '{"content":"Updated"}'
rust_api DELETE "/api/share/admin/shares/$share"
rust_api GET '/api/search?q=rustmigrationtest&type=share'
jq -e '.data.total == 0' "$work/body" >/dev/null
rust_api POST /api/auth/logout
# 故意保留旧 Cookie，验证服务端已经撤销会话。
for path in auth/me ws/dashboard ws/todos ws/notes; do
  request GET "/api/$path"
  rust_header
  [[ $status == 401 ]]
done
echo "Rust 路由验证通过"
