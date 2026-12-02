#!/bin/bash
# qingci-web 服务器端部署脚本（在**服务器宿主机**上运行）
#
# 前提：发布包已经上传并解压到目标目录。本脚本不联网拉代码，也不需要 git。
#
# 后端跑在 1Panel 的 Python 运行环境**容器**里（项目目录挂载到宿主
# $ROOT/backend），因此本脚本**不装依赖、不跑迁移、不启停服务**——
# 那三件事都在容器的启动命令里：
#
#   pip install --no-cache-dir -r requirements.lock \
#     && alembic upgrade head \
#     && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
#
# ⚠️ 用 requirements.lock（不是 requirements.txt）：后者全是 ``>=`` 开放区间，
#    每次重启都可能装到不同的包版本；锁文件由 ``uv pip compile`` 在 Python 3.14
#    上解析生成，保证「今天能跑的版本组合，下个月重建还是同一套」。
#
# 本脚本只做宿主机这一侧能确定做对的事：预检、备份数据库、检查连通性。
# 重启容器交给 1Panel（或你显式 docker restart）——容器名、网络模式都由面板管，
# 脚本硬编码一个名字换个环境就失效。
#
# 典型流程：
#   开发机:  ./release.sh
#   开发机:  scp release/qingci-web-latest.tar.gz root@<服务器>:/tmp/
#   服务器:  cd /opt && tar -xzf /tmp/qingci-web-latest.tar.gz
#   服务器:  mv qingci-web-<版本>-<时间> qingci-web && cd qingci-web
#   服务器:  chmod +x deploy.sh release.sh
#   服务器:  ./deploy.sh --first-run      # 首次：生成 .env 并停下等你填写
#   服务器:  ./deploy.sh --check-only     # 填完后自检
#   服务器:  （1Panel 建容器 / 重启容器）
#
# 用法:
#   ./deploy.sh --first-run     首次：从 .env.example 生成 backend/.env，然后停下
#   ./deploy.sh                 常规：备份数据库 + 预检
#   ./deploy.sh --check-only    只读检查（目录 / 前端产物 / .env / 数据库连通 / 迁移版本）
#   ./deploy.sh --no-backup     跳过迁移前自动备份（不建议）
#   ./deploy.sh --help
#
# 任一环节失败即中止，不会带着半成品继续往后跑。
#
# 目录默认按脚本所在位置推导，可用环境变量覆盖:
#   QINGCI_ROOT        项目根目录，默认脚本所在目录
#   QINGCI_CONTAINER   容器名（仅用于在提示里显示更准确的命令），默认为空

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${QINGCI_ROOT:-$SCRIPT_DIR}"
BACKEND_DIR="$ROOT/backend"
FRONTEND_DIR="$ROOT/frontend"
BACKUP_DIR="$ROOT/.backups"
LOCK_FILE="$ROOT/.deploy.lock"
CONTAINER="${QINGCI_CONTAINER:-}"

FIRST_RUN=0
DO_BACKUP=1
CHECK_ONLY=0

while [ $# -gt 0 ]; do
    case "$1" in
        --first-run)  FIRST_RUN=1 ;;
        --no-backup)  DO_BACKUP=0 ;;
        --check-only) CHECK_ONLY=1 ;;
        --help|-h)
            sed -n '2,36p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "未知参数: $1（用 --help 查看用法）" >&2; exit 2 ;;
    esac
    shift
done

step()  { echo; echo "=== $* ==="; }
info()  { echo "    $*"; }
fail()  { echo "部署中止: $*" >&2; exit 1; }

# 容器名，用于打印可直接复制的命令
CNAME="${CONTAINER:-qingci-web}"

# ---------------- 并发锁 ----------------
# 两个人同时发版、或者手贱连点两次，会让备份与解包撞在一起。用 mkdir 做原子锁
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

# ---------------- 找一个能用的 Python（可能是宿主机的，也可能没有）----------------
# 容器方案下宿主机**不需要** Python。这里只是「有就用，没有也不影响」，
# 用于解析 DATABASE_URL 与查询迁移版本。找不到时相关步骤会优雅跳过。
#
# 注意不能只看 `-x`：Windows 上 `python3` 常是 Microsoft Store 的占位符，
# 它有可执行位但一运行就报错（exit 49 / "Python was not found"）。
# 必须真的跑一次 `-c "pass"` 才算数。
HOST_PY=""
_py_works() {
    [ -n "$1" ] && [ -x "$1" ] && "$1" -c "pass" >/dev/null 2>&1
}
find_host_py() {
    for candidate in \
        "$BACKEND_DIR/.venv/bin/python" \
        "$BACKEND_DIR/.venv/bin/python3" \
        "$BACKEND_DIR/.venv/Scripts/python.exe" \
        "$BACKEND_DIR/.venv/Scripts/python" \
        "$(command -v python3 2>/dev/null)" \
        "$(command -v python 2>/dev/null)"; do
        if _py_works "$candidate"; then HOST_PY="$candidate"; return 0; fi
    done
    return 1
}

# ---------------- 预检 ----------------
step "预检"
[ -d "$BACKEND_DIR/app" ] || fail "找不到 $BACKEND_DIR/app —— 确认发布包已解压到 $ROOT，或本脚本是否放在项目根目录"
[ -f "$BACKEND_DIR/requirements.txt" ] || fail "缺少 $BACKEND_DIR/requirements.txt（发布包不完整？）"
if [ -f "$BACKEND_DIR/requirements.lock" ]; then
    echo "依赖锁定:   requirements.lock 已就位（容器启动命令请用 -r requirements.lock）"
else
    echo "依赖锁定:   **缺少 requirements.lock**，容器会按 requirements.txt 装最新版" >&2
    echo "    发布包应包含 backend/requirements.lock（release.sh 已纳入）。" >&2
fi

if [ -f "$ROOT/BUILD-INFO.txt" ]; then
    echo "本次发布包信息："
    sed 's/^/    /' "$ROOT/BUILD-INFO.txt"
fi
echo "项目根目录: $ROOT"
echo "后端目录:   $BACKEND_DIR   ← 应等于 1Panel 容器里填的「项目目录」"

# 前端产物检查：静默缺 dist 会导致站点打开是 404/空白，是最常见也最费时的误判
if [ -f "$FRONTEND_DIR/dist/index.html" ]; then
    echo "前端产物:   已就位 ($FRONTEND_DIR/dist)"
else
    echo "前端产物:   **缺失**" >&2
    echo "    发布包里应包含 frontend/dist。若确实只想更新后端，请忽略本条；" >&2
    echo "    否则 OpenResty 没有静态文件可服务，前台会打不开。" >&2
fi

# 运行目录：logs 与 uploads 被发布包刻意排除（运行产物 / 用户数据）。
# 项目目录是挂载出来的，所以在这里建目录，容器里也能看到。
if [ "$CHECK_ONLY" -eq 0 ]; then
    mkdir -p "$BACKEND_DIR/logs" "$BACKEND_DIR/uploads"
    info "运行目录: $BACKEND_DIR/logs 与 uploads 已确认存在"
else
    for d in logs uploads; do
        if [ -d "$BACKEND_DIR/$d" ]; then
            echo "运行目录:   $d 存在"
        else
            echo "运行目录:   $d **不存在**（去掉 --check-only 会创建）" >&2
        fi
    done
fi

[ -f "$BACKEND_DIR/.env" ] || {
    if [ "$FIRST_RUN" -eq 1 ]; then
        step "生成 backend/.env"
        [ -f "$BACKEND_DIR/.env.example" ] || fail "缺少 .env.example，无法生成 .env"
        cp "$BACKEND_DIR/.env.example" "$BACKEND_DIR/.env"
        chmod 600 "$BACKEND_DIR/.env"
        cat >&2 <<'EOF'
    已从 .env.example 生成 backend/.env（权限 600）。

    **现在请先填写以下必填项，填完再运行 ./deploy.sh --check-only**：

      APP_ENV=production
      SECRET_KEY=<python3 -c "import secrets; print(secrets.token_urlsafe(48))">
      DATABASE_URL=mysql+asyncmy://root:<密码>@<宿主机地址>:3306/qingci_web
      FERNET_KEY=<python3 -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())">
      RP_ID=admin.<你的域名>
      RP_ORIGIN=https://admin.<你的域名>
      SITE_DOMAIN=<你的域名>
      CORS_ORIGINS=
      # ↑ 生产环境**留空**。各子域都经 OpenResty 反代同域 /api/，浏览器视角下
      #   永远是同源请求，不需要 CORS；把公开子域列进来等于让任何一个子域上的
      #   XSS / 第三方脚本都能带着管理端 Cookie 调用后台接口。
      #   只有「前端确实部署在别的域名」时才填，且只填那一个域名。

    两个最关键的：
      · DATABASE_URL 的**主机位不能写 127.0.0.1** —— 后端在容器里，
        127.0.0.1 指容器自己。要填 **MySQL 容器的 IP**（形如 172.18.0.2，
        在 1Panel「容器」列表的「IP 地址」列看；用容器名也可以）。
      · 密码里的 @ : / ? # 必须百分号转义（@ 写成 %40）。

    完整说明见 docs/deploy-guide.md 第 7 步。
EOF
        exit 1
    else
        fail "缺少 $BACKEND_DIR/.env —— 首次部署请用 ./deploy.sh --first-run 生成并填写"
    fi
}

# ---------------- 只读检查到此结束后要报告的内容 ----------------
print_container_hint() {
    cat <<EOF

下一步（重启容器让新代码生效）：
  docker restart $CNAME          # 容器名按 1Panel 里实际填的
  或在 1Panel「运行环境 → Python → $CNAME」点「重启」

确认服务真的起来了：
  docker logs --tail 50 $CNAME
  # 端口映射存在时（本方案要求映射 127.0.0.1:8000），宿主机上直接探测：
  curl -s http://127.0.0.1:8000/api/health
  # 若上面返回 Connection refused，先在容器内确认服务本身是否正常：
  docker exec $CNAME curl -s http://127.0.0.1:8000/api/health
EOF
}

if [ "$CHECK_ONLY" -eq 1 ]; then
    step "数据库连通与迁移版本"
    if find_host_py; then
        info "用宿主机 Python 检查: $HOST_PY"
        # 连接参数从 .env 读，避免把口令写死在脚本里。
        # tr -d '\r'：Windows 上 Python 输出 CRLF，残留 \r 会让后续解析出错。
        # 把 stderr 收下来：区分「缺依赖」与「.env 没填」两种完全不同的原因。
        DB_ERR="$(mktemp)"
        DB_LINE="$(cd "$BACKEND_DIR" && "$HOST_PY" - <<'PY' 2>"$DB_ERR" | tr -d '\r'
from sqlalchemy.engine import make_url
from app.core.config import settings
u = make_url(settings.DATABASE_URL)
print(f"{u.host or '127.0.0.1'}|{u.port or 3306}|{u.username or 'root'}|{u.database or ''}")
PY
)"
        if [ -n "$DB_LINE" ]; then
            rm -f "$DB_ERR"
            IFS='|' read -r DB_HOST DB_PORT DB_USER DB_NAME <<<"$DB_LINE"
            echo "数据库目标: $DB_USER@$DB_HOST:$DB_PORT/$DB_NAME"
            # 容器方案下宿主机通常没装 mysql 客户端，也不该在命令行传明文口令。
            # 这里只做「地址是否明显填错」的提示，真正的连通性用 /api/health/db 验。
            case "$DB_HOST" in
                127.0.0.1|localhost)
                    echo "数据库连通: **主机位填的是 $DB_HOST** —— 后端在容器里，" >&2
                    echo "    这个地址指向容器自身，连不到 MySQL。改成 **MySQL 容器的 IP**" >&2
                    echo "    （1Panel「容器」列表的「IP 地址」列，形如 172.18.0.2；用容器名也行）。" >&2
                    echo "    见 docs/deploy-guide.md 第 2 / 7 步" >&2
                    ;;
                host.docker.internal)
                    echo "数据库连通: **主机位填的是 host.docker.internal** —— 那是 Docker Desktop 的写法，" >&2
                    echo "    1Panel 的 Linux 环境没有内置解析。改成 **MySQL 容器的 IP**" >&2
                    echo "    （1Panel「容器」列表的「IP 地址」列，形如 172.18.0.2；用容器名也行）。" >&2
                    echo "    见 docs/deploy-guide.md 第 2 / 7 步" >&2
                    ;;
                *)
                    echo "数据库连通: 主机位是 $DB_HOST（不是 127.0.0.1，符合容器方案）；"
                    echo "    真正的连通性请在容器里验：docker exec $CNAME curl -s http://127.0.0.1:8000/api/health/db"
                    ;;
            esac
            if (cd "$BACKEND_DIR" && "$HOST_PY" -m alembic current >/dev/null 2>&1); then
                echo "当前迁移版本: $( (cd "$BACKEND_DIR" && "$HOST_PY" -m alembic current 2>/dev/null) | tr -d '\r' | tail -1)"
            else
                echo "当前迁移版本: 宿主机读不到（缺 alembic/依赖，正常）。容器里看：docker exec $CNAME alembic current"
            fi
        else
            if grep -q "ModuleNotFoundError\|ImportError" "$DB_ERR" 2>/dev/null; then
                echo "数据库目标: 宿主机 Python 缺依赖，无法解析 .env —— 容器方案下这是正常的。"
                echo "    请在容器里检查："
                echo "      docker exec $CNAME alembic current"
                echo "      docker exec $CNAME curl -s http://127.0.0.1:8000/api/health/db"
            else
                echo "数据库目标: 无法解析 .env 里的 DATABASE_URL（检查是否填了）" >&2
                [ -s "$DB_ERR" ] && sed 's/^/      /' "$DB_ERR" >&2
            fi
            rm -f "$DB_ERR"
        fi
    else
        echo "宿主机没有可用的 Python —— 容器方案下这是正常的。"
        echo "数据库连通与迁移版本请在容器里检查："
        echo "    docker exec $CNAME alembic current"
        echo "    docker exec $CNAME curl -s http://127.0.0.1:8000/api/health/db"
    fi

    step "只读检查结束"
    echo "以上为当前状态，未做任何变更。"
    print_container_hint
    exit 0
fi

acquire_lock

# ---------------- 备份数据库 ----------------
# 迁移现在由容器启动命令执行，宿主机无法预知它何时跑，所以这里**无条件备份**
# （除非显式 --no-backup）。便宜且能救命。
BACKUP_DONE=0
if [ "$DO_BACKUP" -eq 1 ]; then
    step "备份数据库"
    if ! find_host_py; then
        echo "宿主机没有 Python，无法从 .env 解析连接串，跳过自动备份。" >&2
        echo "请在容器里手工备份，或用 1Panel 的数据库备份功能。" >&2
    elif ! command -v mysqldump >/dev/null 2>&1; then
        echo "环境里没有 mysqldump，跳过自动备份。" >&2
        echo "迁移前请自行备份，否则出问题无法回退。" >&2
    else
        # 末尾的 tr -d '\r' 不是多余的：Windows 上 Python 输出 CRLF，
        # 而 readarray 只按 \n 切，残留的 \r 会让 mysqldump 报
        # 「Unknown suffix '\r' used for variable 'port'」。
        readarray -t DB <<<"$(cd "$BACKEND_DIR" && "$HOST_PY" - <<'PY' | tr -d '\r'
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
        chmod 700 "$BACKUP_DIR"
        STAMP="$(date +%Y%m%d_%H%M%S)"
        DUMP="$BACKUP_DIR/${DB_NAME}_${STAMP}.sql"
        echo "导出 $DB_NAME → $DUMP"
        if ! MYSQL_PWD="$DB_PASS" mysqldump -h "$DB_HOST" -P "$DB_PORT" -u "$DB_USER" \
            --single-transaction --routines --triggers --default-character-set=utf8mb4 \
            "$DB_NAME" > "$DUMP"; then
            rm -f "$DUMP"
            fail "mysqldump 失败，请检查 .env 里的数据库连接（容器方案下尤其注意主机地址）"
        fi
        # 只判断「文件存在」是不够的：mysqldump 出错时也会留下半截文件
        grep -q "Dump completed" "$DUMP" || fail "备份文件不完整（缺少 Dump completed 标记）：$DUMP"
        chmod 600 "$DUMP"
        # 保留最近 14 份本地备份，避免长期积累撑满磁盘
        ls -1t "$BACKUP_DIR/${DB_NAME}_"*.sql 2>/dev/null | tail -n +15 | xargs -r rm -f
        echo "备份完成 $(wc -c < "$DUMP") 字节"

        # 异地备份（可选）：在 backend/.env 里配 BACKUP_REMOTE=rclone远端
        # （如 `BACKUP_REMOTE=myoss:qingci-backups`）且宿主机装有 rclone 时，
        # 每次部署备份后自动推送。失败只警告不阻塞——本地备份仍是主备份。
        BACKUP_REMOTE=""
        [ -f "$BACKEND_DIR/.env" ] && \
            BACKUP_REMOTE="$(grep -E '^BACKUP_REMOTE=' "$BACKEND_DIR/.env" | head -1 | cut -d= -f2- | tr -d '\r' | tr -d '\"')"
        if [ -n "$BACKUP_REMOTE" ]; then
            if command -v rclone >/dev/null 2>&1; then
                echo "推送到异地备份：$BACKUP_REMOTE"
                if rclone copy "$BACKUP_DIR" "$BACKUP_REMOTE" --include "${DB_NAME}_*.sql"; then
                    echo "异地备份完成"
                else
                    echo "异地备份推送失败（部署继续；本地备份完好，请检查 rclone 配置）" >&2
                fi
            else
                echo "设置了 BACKUP_REMOTE 但宿主机没有 rclone，跳过异地备份" >&2
            fi
        fi

        BACKUP_DONE=1
    fi
else
    step "跳过备份（--no-backup）"
fi

# ---------------- 文件权限 ----------------
step "设置脚本可执行位"
chmod +x "$ROOT/deploy.sh" "$ROOT/release.sh" "$BACKEND_DIR/manager.sh" 2>/dev/null || true
info "deploy.sh / release.sh / backend/manager.sh 已设为可执行"

# ---------------- 完成 ----------------
step "宿主机侧准备完成"
if [ "$BACKUP_DONE" -eq 1 ]; then
    echo "预检通过、数据库已备份。**代码更新尚未生效**——需要重启容器："
else
    echo "预检通过。**数据库未自动备份**（见上方说明），代码更新也尚未生效。"
    echo "若本次涉及数据库结构变更，请先自行备份，再重启容器："
fi
print_container_hint
echo
echo "提醒："
echo "  - 容器启动命令会自动执行 pip install → alembic upgrade head → uvicorn，"
echo "    所以首次重启会慢十几秒到一分钟，期间 /api/health 不通是正常的"
echo "  - 回滚：停容器 → 换回上一版目录 → 启容器，详见 docs/deploy-guide.md 第 16 步"
echo "  - uploads/ 与 .env 不在发布包里；升级时务必先迁出并备份（见 docs/deploy-guide.md 第 15 步）"
