#!/usr/bin/env bash
# Linux 原生网关服务管理。默认使用 backend/bin 或本地 Cargo 编译产物。
# 用法：./manager.sh {start|stop|restart|status|logs [行数]|health|migrate|check-db|dump}
set -Eeuo pipefail
umask 077
source_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
target="${CARGO_TARGET_DIR:-}"
if [[ -n "$target" ]]; then target=$(realpath -m "$target"); fi
cd "${QINGCI_APP_DIR:-$source_dir}"
target="${target:-$PWD/target}"
pidfile="$PWD/app.pid"
log="${LOG_DIR:-$PWD/logs}/gateway.log"
timeout="${QINGCI_HEALTH_TIMEOUT:-30}"
fail() { printf '%s\n' "$*" >&2; exit 1; }

bin="${QINGCI_BIN:-}"
if [[ -z "$bin" ]]; then
    for f in "$PWD/bin/qingci-gateway" "$target/release/qingci-gateway" "$target/debug/qingci-gateway"; do
        if [[ -x "$f" ]]; then bin="$f"; break; fi
    done
fi
require_binary() {
    [[ -n "$bin" && -x "$bin" ]] || fail '请先在 backend 下执行 cargo build --locked -p qingci-gateway，或使用原生发布包'
}

bind="${GATEWAY_BIND:-}"
if [[ -z "$bind" && -r .env ]]; then
    bind=$(awk -F= '/^GATEWAY_BIND=/{gsub(/["\047\r]/,"",$2);print $2;exit}' .env)
fi
host="${QINGCI_HOST:-${bind%:*}}"
port="${QINGCI_PORT:-${bind##*:}}"
host="${host:-127.0.0.1}"
port="${port:-8001}"
[[ "$port" =~ ^[0-9]{1,5}$ && "$timeout" =~ ^[1-9][0-9]*$ ]] || fail '请检查端口与健康检查超时时间'
[[ "$host" != localhost ]] || host=127.0.0.1
if [[ "$host" == *:* && "$host" != \[* ]]; then host="[$host]"; fi
[[ "$host" =~ ^([0-9.]+|\[[0-9A-Fa-f:]+\])$ ]] || fail 'GATEWAY_BIND 必须是 IP 地址与端口'
export GATEWAY_BIND="$host:$port"
case "$host" in
    0.0.0.0) host=127.0.0.1 ;;
    '[::]') host='[::1]' ;;
esac
url="http://$host:$port/api/v1/health/db"
health() { curl --noproxy '*' -fsS --max-time 3 "$url" >/dev/null 2>&1; }

# 核对程序、工作目录和 Linux 启动时间戳，避免旧 PID 文件误停其他进程。
running() {
    pid=
    local birth exe executable
    [[ -f "$pidfile" ]] && read -r pid birth executable <"$pidfile" || return 1
    [[ "$pid" =~ ^[1-9][0-9]*$ && -r "/proc/$pid/stat" ]] || return 1
    exe=$(readlink "/proc/$pid/exe") || return 1
    [[ "${exe% (deleted)}" == "$executable" ]] &&
        [[ "$(readlink "/proc/$pid/cwd")" == "$PWD" ]] &&
        [[ "$birth" == "$(awk '{print $22}' "/proc/$pid/stat")" ]]
}

stop_service() {
    if ! running; then
        if [[ -f "$pidfile" && "${pid:-}" =~ ^[1-9][0-9]*$ && -d /proc/$pid ]]; then
            fail 'PID 文件对应其他程序，请检查并手动停止旧服务'
        fi
        echo '未运行'
        return
    fi
    kill -TERM "$pid"
    for ((i=0; i<100; i++)); do
        if ! running; then
            rm -f -- "$pidfile"
            echo '已停止'
            return
        fi
        sleep 0.1
    done
    fail '服务未正常退出，请检查进程状态'
}

start_service() {
    require_binary
    if running; then fail "已运行 PID=$pid"; fi
    if [[ -n "${pid:-}" && "$pid" =~ ^[1-9][0-9]*$ && -d /proc/$pid ]]; then fail '请检查旧 PID 文件'; fi
    command -v curl >/dev/null || fail '缺少 curl'
    mkdir -p "$(dirname "$log")"
    nohup "$bin" serve </dev/null >>"$log" 2>&1 9>&- &
    pid=$!
    sleep 0.2
    [[ -r "/proc/$pid/stat" ]] || fail "启动失败，请检查 $log"
    printf '%s %s %s\n' "$pid" "$(awk '{print $22}' "/proc/$pid/stat")" "$(readlink -f "$bin")" >"$pidfile"
    local deadline=$((SECONDS + timeout))
    while running && (( SECONDS < deadline )); do
        if health && running; then
            printf '已就绪 PID=%s %s\n' "$pid" "$url"
            return
        fi
        sleep 1
    done
    if running; then stop_service; fi
    fail "启动或数据库探活失败，请检查 $log"
}

case "${1:-}" in
    start|restart|stop)
        mkdir -p "$(dirname "$log")"
        exec 9>"$(dirname "$log")/.manager.lock"
        flock -n 9 || fail '已有启停任务正在执行'
        [[ "$1" == stop ]] || require_binary
        [[ "$1" == start ]] || stop_service
        [[ "$1" == stop ]] || start_service ;;
    status) if running; then echo "运行中 PID=$pid"; else echo '未运行'; exit 1; fi ;;
    health) health || fail "健康检查未通过 $url"; echo "健康检查通过 $url" ;;
    logs) tail -n "${2:-50}" -- "$log" ;;
    migrate|check-db|dump) require_binary; exec "$bin" "$1" ;;
    *) sed -n '3s/^# //p' "$source_dir/manager.sh"; exit 2 ;;
esac
