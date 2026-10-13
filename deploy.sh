#!/bin/bash
# qingci-web 服务器端部署脚本（在**服务器**上运行）
#
# 前提：发布包已经从开发机上传并解压到目标目录。本脚本不联网拉代码，
#       也不需要服务器上有 git ——「怎么把文件弄上来」是上传那一步的事，
#       本脚本只负责「文件已经在这儿了，怎么让它跑起来」。
#
# 典型流程：
#   开发机:  ./release.sh                          # 构建发布包
#   开发机:  scp release/qingci-web-*.tar.gz root@<服务器>:/tmp/
#   服务器:  tar -xzf /tmp/qingci-web-*.tar.gz -C /www/wwwroot/
#   服务器:  cd /www/wwwroot/qingci-web && chmod +x *.sh backend/*.sh
#   服务器:  ./deploy.sh --first-run               # 首次：建 env、装依赖、迁移、启动
#   服务器:  ./deploy.sh                           # 之后每次发版：装依赖、迁移、重启
#
# 用法:
#   ./deploy.sh                常规发版（加锁 → 备份 → 装依赖 → 迁移 → 重启 → 健康检查）
#   ./deploy.sh --first-run    首次部署（额外：从 .env.example 生成 .env 并提示填写）
#   ./deploy.sh --skip-deps    依赖没变，跳过 pip install
#   ./deploy.sh --skip-migrate 跳过数据库迁移
#   ./deploy.sh --no-restart   只做准备，不重启（手工控制重启时机）
#   ./deploy.sh --no-backup    跳过迁移前的自动备份（不建议）
#   ./deploy.sh --check-only   只做只读检查，不做任何变更
#   ./deploy.sh --help
#
# 任一环节失败即中止，不会带着半成品继续往后跑——部署脚本最怕的就是
# 「前半段成功、后半段失败」还接着重启服务。
#
# 目录默认按脚本所在位置推导，可用环境变量覆盖:
#   QINGCI_ROOT  项目根目录，默认脚本所在目录

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${QINGCI_ROOT:-$SCRIPT_DIR}"
BACKEND_DIR="$ROOT/backend"
FRONTEND_DIR="$ROOT/frontend"
BACKUP_DIR="$ROOT/.backups"
LOCK_FILE="$ROOT/.deploy.lock"

FIRST_RUN=0
SKIP_DEPS=0
SKIP_MIGRATE=0
SKIP_FRONTEND_DIST_CHECK=0
DO_RESTART=1
DO_BACKUP=1
CHECK_ONLY=0

while [ $# -gt 0 ]; do
    case "$1" in
        --first-run)     FIRST_RUN=1 ;;
        --skip-deps)     SKIP_DEPS=1 ;;
        --skip-migrate)  SKIP_MIGRATE=1 ;;
        --no-backup)     DO_BACKUP=0 ;;
        --no-restart)    DO_RESTART=0 ;;
        --check-only)    CHECK_ONLY=1 ;;
        --help|-h)
            sed -n '2,28p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "未知参数: $1（用 --help 查看用法）" >&2; exit 2 ;;
    esac
    shift
done

step()  { echo; echo "=== $* ==="; }
info()  { echo "    $*"; }
fail()  { echo "部署中止: $*" >&2; exit 1; }

# ---------------- 并发锁 ----------------
# 两个人同时发版、或者手贱连点两次，会让迁移撞在一起。用 mkdir 做原子锁
# （比 flock 可移植，Windows 的 Git Bash 上也能验证）。
acquire_lock() {
    if mkdir "$LOCK_FILE" 2>/dev/null; then
        echo "$$" > "$LOCK_FILE/pid"
        trap 'rm -rf "$LOCK_FILE"' EXIT INT TERM
    else
        local holder=""
        [ -f "$LOCK_FILE/pid" ] && holder="$(cat "$LOCK_FILE/pid")"
        fail "已有部署在进行中（PID=${holder:-未知}，锁目录 $LOCK_FILE）。
     确认没有其他部署在跑后，删除锁目录重试：rm -rf $LOCK_FILE"
    fi
}

# 兼容 Linux（bin）与 Windows（Scripts，便于本地验证）
VENV_PY=""
find_venv_py() {
    for candidate in "$BACKEND_DIR/.venv/bin/python" "$BACKEND_DIR/.venv/Scripts/python.exe"; do
        if [ -x "$candidate" ]; then VENV_PY="$candidate"; return 0; fi
    done
    return 1
}

# ---------------- 预检 ----------------
step "预检"
[ -d "$BACKEND_DIR/app" ] || fail "找不到 $BACKEND_DIR/app —— 确认发布包已解压到 $ROOT，或本脚本是否放在项目根目录"
[ -f "$BACKEND_DIR/requirements.txt" ] || fail "缺少 $BACKEND_DIR/requirements.txt"
[ -f "$BACKEND_DIR/manager.sh" ] || fail "缺少 $BACKEND_DIR/manager.sh（发布包不完整？）"

if [ -f "$ROOT/BUILD-INFO.txt" ]; then
    echo "本次发布包信息："
    sed 's/^/    /' "$ROOT/BUILD-INFO.txt"
fi
echo "项目根目录: $ROOT"

# 前端产物检查：静默缺 dist 会导致站点打开是 404/空白，是最常见也最费时的误判
if [ -f "$FRONTEND_DIR/dist/index.html" ]; then
    echo "前端产物:   已就位 ($FRONTEND_DIR/dist)"
else
    echo "前端产物:   **缺失**" >&2
    echo "    发布包里应包含 frontend/dist。若确实只想更新后端，请忽略本条；" >&2
    echo "    否则 OpenResty 没有静态文件可服务，前台会打不开。" >&2
fi

[ -f "$BACKEND_DIR/.env" ] || {
    if [ "$FIRST_RUN" -eq 1 ]; then
        step "生成 backend/.env"
        [ -f "$BACKEND_DIR/.env.example" ] || fail "缺少 .env.example，无法生成 .env"
        cp "$BACKEND_DIR/.env.example" "$BACKEND_DIR/.env"
        chmod 600 "$BACKEND_DIR/.env"
        cat >&2 <<'EOF'
    已从 .env.example 生成 backend/.env（权限 600）。

    **现在请先填写以下必填项，填完再重新运行 ./deploy.sh**：

      APP_ENV=production
      SECRET_KEY=<python -c "import secrets; print(secrets.token_urlsafe(48))">
      DATABASE_URL=mysql+asyncmy://root:<密码>@127.0.0.1:3306/qingci_web
      FERNET_KEY=<python -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())">
      RP_ID=admin.<你的域名>
      RP_ORIGIN=https://admin.<你的域名>
      SITE_DOMAIN=<你的域名>
      CORS_ORIGINS=https://www.<域名>,https://blog.<域名>,...

    密码里的 @ : / ? # 必须百分号转义（@ 写成 %40）。
    完整说明见 docs/deploy-guide.md 第三节。
EOF
        exit 1
    else
        fail "缺少 $BACKEND_DIR/.env —— 首次部署请用 ./deploy.sh --first-run 生成并填写"
    fi
}

if find_venv_py; then
    echo "Python:     $VENV_PY"
else
    if [ "$CHECK_ONLY" -eq 1 ]; then
        echo "Python:     虚拟环境尚未创建（--check-only 不创建）"
    else
        step "创建虚拟环境"
        command -v python3 >/dev/null 2>&1 || fail "找不到 python3（1Panel 的 Python 运行环境里应自带）"
        python3 -m venv "$BACKEND_DIR/.venv" || fail "创建虚拟环境失败"
        find_venv_py || fail "创建后仍找不到虚拟环境里的 python，请检查 python3 -m venv 是否可用"
        info "已创建 $BACKEND_DIR/.venv"
    fi
fi

if [ "$CHECK_ONLY" -eq 1 ]; then
    step "只读检查结束"
    echo "以上为当前状态，未做任何变更。去掉 --check-only 即可执行部署。"
    if [ -n "$VENV_PY" ]; then
        echo
        echo "当前迁移版本:"
        (cd "$BACKEND_DIR" && "$VENV_PY" -m alembic current 2>&1 | sed 's/^/    /') || true
    fi
    exit 0
fi

acquire_lock

# ---------------- 备份 ----------------
if [ "$DO_BACKUP" -eq 1 ] && [ "$SKIP_MIGRATE" -eq 0 ] && [ -n "$VENV_PY" ]; then
    step "备份数据库（迁移前）"
    if command -v mysqldump >/dev/null 2>&1; then
        # 连接参数从 .env 读，避免把口令写死在脚本里。
        # 末尾的 tr -d '\r' 不是多余的：Windows 上 Python 输出 CRLF，
        # 而 readarray 只按 \n 切，残留的 \r 会让 mysqldump 报
        # 「Unknown suffix '\r' used for variable 'port'」。
        readarray -t DB <<<"$(cd "$BACKEND_DIR" && "$VENV_PY" - <<'PY' | tr -d '\r'
from sqlalchemy.engine import make_url
from app.core.config import settings

url = make_url(settings.DATABASE_URL)
print(url.host or "127.0.0.1")
print(url.port or 3306)
print(url.username or "root")
print(url.password or "")
print(url.database or "")
PY
)"
        DB_HOST="${DB[0]}"; DB_PORT="${DB[1]}"; DB_USER="${DB[2]}"; DB_PASS="${DB[3]}"; DB_NAME="${DB[4]}"
        [ -n "$DB_NAME" ] || fail "无法从 .env 解析数据库名"

        mkdir -p "$BACKUP_DIR"
        STAMP="$(date +%Y%m%d_%H%M%S)"
        DUMP="$BACKUP_DIR/${DB_NAME}_${STAMP}.sql"
        echo "导出 $DB_NAME → $DUMP"
        if ! mysqldump -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" -p"$DB_PASS" \
            --single-transaction --routines --triggers --default-character-set=utf8mb4 \
            "$DB_NAME" > "$DUMP"; then
            rm -f "$DUMP"
            fail "mysqldump 失败，请检查 .env 里的数据库连接"
        fi
        # 只判断「文件存在」是不够的：mysqldump 出错时也会留下半截文件
        grep -q "Dump completed" "$DUMP" || fail "备份文件不完整（缺少 Dump completed 标记）：$DUMP"
        echo "备份完成 $(wc -c < "$DUMP") 字节"
    else
        echo "环境里没有 mysqldump，跳过自动备份。" >&2
        echo "迁移前请自行备份，否则出问题无法回退。" >&2
    fi
elif [ "$SKIP_MIGRATE" -eq 1 ] && [ "$DO_BACKUP" -eq 1 ]; then
    step "跳过备份（本次不迁移）"
fi

# ---------------- 后端依赖 ----------------
if [ "$SKIP_DEPS" -eq 0 ]; then
    step "安装后端依赖"
    if command -v uv >/dev/null 2>&1; then
        uv pip install --python "$VENV_PY" -r "$BACKEND_DIR/requirements.txt" || fail "依赖安装失败"
    else
        "$VENV_PY" -m pip install --upgrade pip >/dev/null 2>&1
        "$VENV_PY" -m pip install -r "$BACKEND_DIR/requirements.txt" || fail "依赖安装失败"
    fi
else
    step "跳过后端依赖安装"
fi

# ---------------- 目录准备 ----------------
step "准备运行目录"
# logs 与 uploads 在发布包里是**刻意排除**的：一个是运行产物，一个是用户数据。
# 解包到这里必须确保它们存在，否则 uvicorn 起不来、上传会 500。
mkdir -p "$BACKEND_DIR/logs" "$BACKEND_DIR/uploads"
info "$BACKEND_DIR/logs"
info "$BACKEND_DIR/uploads"

# ---------------- 迁移 ----------------
if [ "$SKIP_MIGRATE" -eq 0 ]; then
    step "数据库迁移"
    (cd "$BACKEND_DIR" && "$VENV_PY" -m alembic upgrade head) || fail "迁移失败"
    echo "当前版本:"
    (cd "$BACKEND_DIR" && "$VENV_PY" -m alembic current) | sed 's/^/    /' || fail "无法读取当前迁移版本"
else
    step "跳过数据库迁移"
fi

# ---------------- 文件权限 ----------------
step "设置脚本可执行位"
chmod +x "$BACKEND_DIR/manager.sh" "$ROOT/deploy.sh" "$ROOT/release.sh" 2>/dev/null || true
info "manager.sh / deploy.sh / release.sh 已设为可执行"

# ---------------- 重启 ----------------
if [ "$DO_RESTART" -eq 1 ]; then
    step "重启后端"
    bash "$BACKEND_DIR/manager.sh" restart || fail "重启失败（manager.sh 的健康检查未通过）
     排障：bash $BACKEND_DIR/manager.sh logs 100
     以及：tail -n 50 $BACKEND_DIR/logs/manager.log"
else
    step "跳过重启"
    echo "手工重启：bash $BACKEND_DIR/manager.sh restart"
fi

step "部署完成"
echo "健康检查: $(curl -fsS http://127.0.0.1:8000/api/health 2>/dev/null || echo '未通过（服务未启动或端口不同）')"
echo
echo "后续提醒："
echo "  - 前端产物由 OpenResty 静态直服。**发布包里已带好 frontend/dist**，"
echo "    路径变了才需要动站点配置（默认 /www/wwwroot/qingci-web/frontend/dist）"
echo "  - 若本次有数据库结构变更，确认 1Panel 的每日备份任务仍在正常执行"
echo "  - 回滚：停服务 → 换回上一版目录 → 恢复 .backups/ 里对应备份 → 重新启动"
echo "    详见 docs/deploy-guide.md 第八节"
