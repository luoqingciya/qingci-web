#!/usr/bin/env bash
# 单独运行端到端测试。禁止在已启动的开发服务上创建账号或写入测试数据。
set -Eeuo pipefail
umask 077
cd "$(dirname "${BASH_SOURCE[0]}")/.."
root=$PWD
export CHROME="${CHROME:-$(command -v google-chrome || command -v chromium || true)}"
[[ -x "$CHROME" ]] || { echo '请用 CHROME 指定 Chrome 或 Chromium 的可执行文件' >&2; exit 1; }
[[ -f frontend/node_modules/vite/bin/vite.js ]] || { echo '请先执行 npm --prefix frontend ci' >&2; exit 1; }
for tool in cargo docker openssl git node curl ss timeout; do
  command -v "$tool" >/dev/null || { echo "缺少 $tool" >&2; exit 1; }
done
ports=$(ss -H -ltn '( sport = :5173 or sport = :8001 )')
[[ -z "$ports" ]] || { echo '本机 5173 或 8001 端口已被占用，已停止测试' >&2; exit 1; }

export CARGO_TARGET_DIR="$(realpath -m "${CARGO_TARGET_DIR:-$root/backend/target}")"
cargo build --locked --manifest-path backend/Cargo.toml --bin qingci-gateway
binary="$CARGO_TARGET_DIR/debug/qingci-gateway"
cargo build --locked --manifest-path backend/gateway/client/Cargo.toml
export QINGCI_TEST_AI_CLI="$CARGO_TARGET_DIR/debug/ai"
source scripts/test-mysql.sh
gateway=
vite=
vite_cache=
stop_browser_test() {
  for pid in "$vite" "$gateway"; do
    if [[ -n "$pid" ]]; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  if [[ -n "$vite_cache" ]]; then rm -r -- "$vite_cache"; fi
  cleanup
}
trap stop_browser_test EXIT
export SITE_URL="$RP_ORIGIN" CORS_ORIGINS="$RP_ORIGIN" VITE_API_BASE=/api/v1
export QINGCI_OPS_STATUS_FILE="$work/status.json"
tag=$(node -p "'v' + require('./frontend/package.json').version")
cat >"$QINGCI_OPS_STATUS_FILE" <<JSON
{"current":"$tag","previous":"v1.3.20","status":"success","snapshots":[{"id":"manual-$tag-test0001","version":"$tag","kind":"manual","integrity":"verified","size_bytes":65536,"created_at":"2026-01-01T00:00:00Z"}],"last_drill":{"version":"$tag","at":"2026-01-01T00:10:00Z","status":"success"}}
JSON
cd "$work"
"$binary" migrate
"$binary" serve >"$work/gateway.log" 2>&1 &
gateway=$!
cd "$root/frontend"
# 与开发服务、Vitest 和构建任务隔离预打包缓存，避免复用其他进程写到一半的依赖。
vite_cache=$(mktemp -d "$PWD/node_modules/.vite-e2e-XXXXXXXX")
node --input-type=module -e '
  import { createServer } from "vite"
  const server = await createServer({cacheDir:process.argv[1]})
  await server.listen()
' "$vite_cache" >"$work/vite.log" 2>&1 &
vite=$!
for ((i=0; i<100; i++)); do
  if ! kill -0 "$gateway" "$vite" 2>/dev/null; then
    echo '临时网关或 Vite 启动失败，请检查端口和前端依赖' >&2
    exit 1
  fi
  if curl --noproxy '*' -fs --max-time 2 http://127.0.0.1:5173/api/v1/health/db >/dev/null; then
    TMPDIR="$work" timeout 300 node tests/e2e/smoke.mjs
    exit
  fi
  sleep 0.2
done
echo '等待测试服务就绪超时' >&2
exit 1
