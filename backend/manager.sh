#!/bin/bash
# qingci-web 后端启停脚本（**仅本地开发使用**）
#
# 生产环境后端跑在 1Panel 的 Python 运行环境容器里，启停/开机自启/日志
# 分别归 1Panel、容器自启策略、docker logs，**不用本脚本**。见 docs/deploy-guide.md。
#
# 用法: ./manager.sh {start|stop|restart|status|logs|health}
#
# 首次使用: chmod +x manager.sh
#
# 目录默认按**脚本所在位置**推导，可用环境变量覆盖（便于换部署路径与本地验证）:
#   QINGCI_APP_DIR  后端目录，默认脚本所在目录
#   QINGCI_HOST / QINGCI_PORT / QINGCI_WORKERS / QINGCI_HEALTH_TIMEOUT
#
# 两个日志文件，职责不同，**不要合并**：
#   logs/app.log      应用自身日志（loguru 写，带轮转与 30 天保留）
#   logs/manager.log  进程的 stdout/stderr（uvicorn 启动信息、未捕获的崩溃栈）
# 若把两者指向同一个文件，会同时出现「两个写入者交错」与
# 「loguru 轮转改名后 shell 仍握着旧 inode、日志看似消失」两个问题。

set -u

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_DIR="${QINGCI_APP_DIR:-$SCRIPT_DIR}"
PIDFILE="$APP_DIR/app.pid"
MANAGER_LOG="$APP_DIR/logs/manager.log"
APP_LOG="$APP_DIR/logs/app.log"
HOST="${QINGCI_HOST:-127.0.0.1}"
PORT="${QINGCI_PORT:-8000}"
WORKERS="${QINGCI_WORKERS:-2}"
#: 启动后等待健康检查通过的最长秒数
HEALTH_TIMEOUT="${QINGCI_HEALTH_TIMEOUT:-20}"

# 兼容 Linux（bin）与 Windows（Scripts，便于本地验证）
UVICORN=""
for candidate in "$APP_DIR/.venv/bin/uvicorn" "$APP_DIR/.venv/Scripts/uvicorn.exe"; do
    if [ -x "$candidate" ]; then
        UVICORN="$candidate"
        break
    fi
done

is_running() {
    [ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null
}

health_url() {
    echo "http://$HOST:$PORT/api/health"
}

check_health() {
    command -v curl >/dev/null 2>&1 || return 2
    curl -fsS -m 3 "$(health_url)" >/dev/null 2>&1
}

# 轮询健康检查。0 = 确认在服务；1 = 超时；2 = 环境里没有 curl
wait_healthy() {
    local waited=0
    while [ "$waited" -lt "$HEALTH_TIMEOUT" ]; do
        check_health
        case $? in
            0) return 0 ;;
            2) return 2 ;;
        esac
        sleep 1
        waited=$((waited + 1))
    done
    return 1
}

tail_manager_log() {
    echo "--- 最近 30 行 $MANAGER_LOG ---" >&2
    # 注意重定向顺序：`2>/dev/null >&2` 会让 `>&2` 复制已被改成 /dev/null 的 fd2，
    # 输出被静默丢弃。要么先 `>&2` 再 `2>/dev/null`，要么直接判断文件存在。
    if [ -f "$MANAGER_LOG" ]; then
        tail -n 30 "$MANAGER_LOG" >&2
    else
        echo "(暂无 $MANAGER_LOG)" >&2
    fi
}

start() {
    if is_running; then
        echo "已运行 PID=$(cat "$PIDFILE")"
        exit 1
    fi
    if [ -z "$UVICORN" ]; then
        echo "找不到 uvicorn（试过 $APP_DIR/.venv/bin/uvicorn 与 .venv/Scripts/uvicorn.exe）" >&2
        echo "请先在 $APP_DIR 下创建虚拟环境并安装 requirements.txt" >&2
        exit 1
    fi

    mkdir -p "$(dirname "$MANAGER_LOG")"
    cd "$APP_DIR" || exit 1

    nohup "$UVICORN" app.main:app --host "$HOST" --port "$PORT" --workers "$WORKERS" \
        >> "$MANAGER_LOG" 2>&1 &
    echo $! > "$PIDFILE"
    echo "已启动 PID=$(cat "$PIDFILE") workers=$WORKERS，等待健康检查…"

    # 只报告「进程起来了」是不够的：配置错误、端口被占、迁移没跑都会让进程活着但不服务。
    wait_healthy
    case $? in
        0) echo "健康检查通过 $(health_url)" ;;
        2) echo "环境里没有 curl，跳过健康检查（进程已启动）" ;;
        *)
            echo "启动后 ${HEALTH_TIMEOUT}s 内健康检查未通过，请检查配置与端口占用" >&2
            tail_manager_log
            exit 1
            ;;
    esac
}

stop() {
    if is_running; then
        PID="$(cat "$PIDFILE")"
        kill "$PID"
        for _ in $(seq 1 10); do
            is_running || break
            sleep 1
        done
        # uvicorn --workers 会派生子进程；父进程赖着不走时一并强杀
        is_running && kill -9 "$PID" 2>/dev/null
        rm -f "$PIDFILE"
        echo "已停止"
    else
        rm -f "$PIDFILE"
        echo "未在运行"
    fi
}

status() {
    if is_running; then
        echo "运行中 PID=$(cat "$PIDFILE")"
        if check_health; then
            echo "健康检查通过"
        elif [ $? -eq 2 ]; then
            echo "环境里没有 curl，跳过健康检查"
        else
            echo "健康检查未通过"
        fi
    else
        echo "未运行"
    fi
}

logs() {
    local lines="${2:-50}"
    if [ -f "$APP_LOG" ]; then
        tail -n "$lines" "$APP_LOG"
    else
        echo "(暂无 $APP_LOG)"
    fi
}

health() {
    if check_health; then
        echo "健康检查通过 $(health_url)"
    else
        echo "健康检查未通过 $(health_url)" >&2
        exit 1
    fi
}

case "${1:-}" in
    start)   start ;;
    stop)    stop ;;
    restart) stop; sleep 1; start ;;
    status)  status ;;
    logs)    logs "$@" ;;
    health)  health ;;
    *)       echo "用法: $0 {start|stop|restart|status|logs [行数]|health}"; exit 2 ;;
esac
