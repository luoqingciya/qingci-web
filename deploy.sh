#!/bin/bash
# qingci-web 部署脚本（规划书 14.5）
#
# 流程: 预检 → 备份数据库 → 拉代码 → 装后端依赖 → 数据库迁移 → 构建前端 → 重启后端
#
# 用法:
#   ./deploy.sh                    完整部署
#   ./deploy.sh --skip-pull        已手工拉过代码
#   ./deploy.sh --skip-frontend    只改后端，跳过前端构建
#   ./deploy.sh --no-backup        跳过迁移前的自动备份（不建议）
#   ./deploy.sh --help
#
# 任一环节失败即中止，不会带着半成品继续往后跑——部署脚本最怕的就是
# 「前半段成功、后半段失败」还接着重启服务。
#
# 目录默认按脚本所在位置推导，可用环境变量覆盖:
#   QINGCI_ROOT  仓库根目录，默认脚本所在目录

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${QINGCI_ROOT:-$SCRIPT_DIR}"
BACKEND_DIR="$ROOT/backend"
FRONTEND_DIR="$ROOT/frontend"
BACKUP_DIR="$ROOT/.backups"

SKIP_PULL=0
SKIP_DEPS=0
SKIP_MIGRATE=0
SKIP_FRONTEND=0
DO_BACKUP=1

for arg in "$@"; do
    case "$arg" in
        --skip-pull)     SKIP_PULL=1 ;;
        --skip-deps)     SKIP_DEPS=1 ;;
        --skip-migrate)  SKIP_MIGRATE=1 ;;
        --skip-frontend) SKIP_FRONTEND=1 ;;
        --no-backup)     DO_BACKUP=0 ;;
        --help|-h)
            sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "未知参数: $arg（用 --help 查看用法）" >&2; exit 2 ;;
    esac
done

step()  { echo; echo "=== $* ==="; }
fail()  { echo "部署中止: $*" >&2; exit 1; }

# 兼容 Linux（bin）与 Windows（Scripts，便于本地验证）
VENV_PY=""
for candidate in "$BACKEND_DIR/.venv/bin/python" "$BACKEND_DIR/.venv/Scripts/python.exe"; do
    if [ -x "$candidate" ]; then
        VENV_PY="$candidate"
        break
    fi
done

step "预检"
[ -d "$BACKEND_DIR" ] || fail "找不到后端目录 $BACKEND_DIR"
[ -d "$FRONTEND_DIR" ] || fail "找不到前端目录 $FRONTEND_DIR"
[ -n "$VENV_PY" ] || fail "找不到虚拟环境（$BACKEND_DIR/.venv），请先创建并安装 requirements.txt"
[ -f "$BACKEND_DIR/.env" ] || fail "缺少 $BACKEND_DIR/.env（可从 .env.example 复制后填写）"
echo "仓库根目录: $ROOT"
echo "Python:     $VENV_PY"

if [ "$SKIP_FRONTEND" -eq 0 ]; then
    command -v node >/dev/null 2>&1 || fail "需要 node 才能构建前端（或用 --skip-frontend）"
    command -v npm  >/dev/null 2>&1 || fail "需要 npm 才能构建前端（或用 --skip-frontend）"
    echo "Node:       $(node --version)"
fi

# ---------------- 备份 ----------------
if [ "$DO_BACKUP" -eq 1 ] && [ "$SKIP_MIGRATE" -eq 0 ]; then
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
        if [ -z "$DB_NAME" ]; then
            fail "无法从 .env 解析数据库名"
        fi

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
fi

# ---------------- 拉代码 ----------------
if [ "$SKIP_PULL" -eq 0 ]; then
    step "拉取代码"
    command -v git >/dev/null 2>&1 || fail "需要 git（或用 --skip-pull）"
    cd "$ROOT" || fail "无法进入 $ROOT"
    # 本地有未提交改动时直接中止：部署机上不该有需要保留的手改
    if [ -n "$(git status --porcelain)" ]; then
        git status --short
        fail "工作区有未提交改动，请先处理（或提交/暂存后重试）"
    fi
    git pull --ff-only || fail "git pull 失败"
    echo "当前版本: $(git rev-parse --short HEAD) $(git log -1 --pretty=%s)"
fi

# ---------------- 后端依赖 ----------------
if [ "$SKIP_DEPS" -eq 0 ]; then
    step "安装后端依赖"
    if command -v uv >/dev/null 2>&1; then
        uv pip install --python "$VENV_PY" -r "$BACKEND_DIR/requirements.txt" || fail "依赖安装失败"
    else
        "$VENV_PY" -m pip install -r "$BACKEND_DIR/requirements.txt" || fail "依赖安装失败"
    fi
fi

# ---------------- 迁移 ----------------
if [ "$SKIP_MIGRATE" -eq 0 ]; then
    step "数据库迁移"
    (cd "$BACKEND_DIR" && "$VENV_PY" -m alembic upgrade head) || fail "迁移失败"
    (cd "$BACKEND_DIR" && "$VENV_PY" -m alembic current) || fail "无法读取当前迁移版本"
fi

# ---------------- 前端构建 ----------------
if [ "$SKIP_FRONTEND" -eq 0 ]; then
    step "构建前端"
    cd "$FRONTEND_DIR" || fail "无法进入 $FRONTEND_DIR"
    if [ -f package-lock.json ]; then
        npm ci || fail "npm ci 失败"
    else
        npm install || fail "npm install 失败"
    fi
    npm run build || fail "前端构建失败"
    [ -f "$FRONTEND_DIR/dist/index.html" ] || fail "构建产物缺少 dist/index.html"
    echo "构建产物: $FRONTEND_DIR/dist"
fi

# ---------------- 重启 ----------------
step "重启后端"
cd "$BACKEND_DIR" || fail "无法进入 $BACKEND_DIR"
bash "$BACKEND_DIR/manager.sh" restart || fail "重启失败（manager.sh 的健康检查未通过）"

step "部署完成"
echo "版本: $(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo '未知')"
echo "健康检查: $(curl -fsS http://127.0.0.1:8000/api/health 2>/dev/null || echo '未通过')"
echo
echo "后续提醒："
echo "  - 前端产物由 OpenResty 静态直服，若改了 dist 路径记得同步站点配置"
echo "  - 若本次有数据库结构变更，确认 1Panel 的每日备份任务仍在正常执行"
