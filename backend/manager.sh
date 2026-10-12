#!/bin/bash
# qingci-web 后端启停脚本（部署于 1Panel 运行环境）
#
# 用法: ./manager.sh {start|stop|restart|status}
# 首次部署: chmod +x manager.sh
#
# 在 1Panel「计划任务」中添加开机执行: bash /www/wwwroot/qingci-web/backend/manager.sh start

set -u

APP_DIR="/www/wwwroot/qingci-web/backend"
UVICORN="$APP_DIR/.venv/bin/uvicorn"
PIDFILE="$APP_DIR/app.pid"
LOGFILE="$APP_DIR/logs/app.log"
HOST="127.0.0.1"
PORT="8000"
WORKERS="2"

is_running() {
    [ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null
}

start() {
    if is_running; then
        echo "已运行 PID=$(cat "$PIDFILE")"
        exit 1
    fi
    mkdir -p "$(dirname "$LOGFILE")"
    cd "$APP_DIR" || exit 1
    nohup "$UVICORN" app.main:app --host "$HOST" --port "$PORT" --workers "$WORKERS" \
        >> "$LOGFILE" 2>&1 &
    echo $! > "$PIDFILE"
    echo "启动成功 PID=$(cat "$PIDFILE")"
}

stop() {
    if is_running; then
        PID="$(cat "$PIDFILE")"
        kill "$PID"
        for _ in $(seq 1 10); do
            is_running || break
            sleep 1
        done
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
    else
        echo "未运行"
    fi
}

case "${1:-}" in
    start)   start ;;
    stop)    stop ;;
    restart) stop; sleep 1; start ;;
    status)  status ;;
    *)       echo "用法: $0 {start|stop|restart|status}"; exit 2 ;;
esac
