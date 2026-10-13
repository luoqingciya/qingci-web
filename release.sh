#!/bin/bash
# qingci-web 发布包构建脚本（在**开发机**上运行，不在服务器上运行）
#
# 职责：把「跑得起来的源码」变成「一个可以直接上传的压缩包」。
#   - 不包含 .venv / node_modules / .env / logs / uploads / .git
#   - 前端已经构建好（frontend/dist），服务器不需要装 Node
#   - 打出来的包传到服务器解压、建虚拟环境、装 Python 依赖即可运行
#
# 用法：
#   ./release.sh                    构建发布包（默认自动跑一次门禁）
#   ./release.sh --skip-checks      跳过门禁（后端测试 + 前端类型检查），只打包
#   ./release.sh --no-frontend      只打包后端（本次没改前端，省几分钟构建）
#   ./release.sh --out /tmp         指定输出目录，默认 release/
#   ./release.sh --help
#
# 产出：
#   release/qingci-web-<版本>-<时间戳>.tar.gz
#   release/qingci-web-<版本>-<时间戳>.tar.gz.sha256   （校验和，上传后核对用）
#   release/qingci-web-latest.tar.gz                    （软链/副本，固定名字便于脚本引用）
#
# 版本号：优先用 git describe/bookmark，取不到就写 unknown（**不影响打包**）。
# 刻意不依赖 git：允许从一份「下载下来的源码目录」打包。

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${QINGCI_ROOT:-$SCRIPT_DIR}"
OUT_DIR="$ROOT/release"

SKIP_CHECKS=0
SKIP_FRONTEND=0

while [ $# -gt 0 ]; do
    case "$1" in
        --skip-checks)   SKIP_CHECKS=1 ;;
        --no-frontend)   SKIP_FRONTEND=1 ;;
        --out)           OUT_DIR="$2"; shift ;;
        --out=*)         OUT_DIR="${1#*=}" ;;
        --help|-h)
            sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "未知参数: $1（用 --help 查看用法）" >&2; exit 2 ;;
    esac
    shift
done

step() { echo; echo "=== $* ==="; }
fail() { echo "打包中止: $*" >&2; exit 1; }

BACKEND_DIR="$ROOT/backend"
FRONTEND_DIR="$ROOT/frontend"

# 兼容 Linux（bin）与 Windows（Scripts，便于在开发机上验证）
VENV_PY=""
for candidate in "$BACKEND_DIR/.venv/bin/python" "$BACKEND_DIR/.venv/Scripts/python.exe"; do
    if [ -x "$candidate" ]; then VENV_PY="$candidate"; break; fi
done

# ---------------- 预检 ----------------
step "预检"
[ -d "$BACKEND_DIR/app" ] || fail "找不到 $BACKEND_DIR/app，请确认在项目根目录运行"

VERSION="unknown"
if command -v git >/dev/null 2>&1 && [ -d "$ROOT/.git" ]; then
    VERSION="$(git -C "$ROOT" describe --tags --always --dirty 2>/dev/null || echo unknown)"
fi
STAMP="$(date +%Y%m%d_%H%M%S)"
PKG_NAME="qingci-web-${VERSION}-${STAMP}"
echo "项目根目录: $ROOT"
echo "版本:       $VERSION"
echo "包名:       ${PKG_NAME}.tar.gz"

# ---------------- 门禁 ----------------
if [ "$SKIP_CHECKS" -eq 0 ]; then
    if [ -z "$VENV_PY" ]; then
        echo "找不到后端虚拟环境，跳过后端测试（要跑测试请先建 .venv）" >&2
    else
        step "后端测试"
        (cd "$BACKEND_DIR" && "$VENV_PY" -m pytest -q) || fail "后端测试未通过，修好再打包"
    fi

    if [ "$SKIP_FRONTEND" -eq 0 ]; then
        step "前端类型检查与单测"
        (cd "$FRONTEND_DIR" && npm run type-check) || fail "前端类型检查未通过"
        (cd "$FRONTEND_DIR" && npm run test -- --run) || fail "前端单测未通过"
    fi
fi

# ---------------- 构建前端 ----------------
if [ "$SKIP_FRONTEND" -eq 0 ]; then
    step "构建前端"
    command -v node >/dev/null 2>&1 || fail "需要 node 才能构建前端（或用 --no-frontend）"
    cd "$FRONTEND_DIR" || fail "无法进入 $FRONTEND_DIR"

    # 依赖按需安装：node_modules 已存在且 package-lock.json 没比它新，就直接复用。
    # 无脑 `npm ci` 每次都会删掉 node_modules 重建，在 Windows 上很容易撞上
    # `EPERM: unlink rolldown-binding.node`（原生模块被占用），
    # 而且白白多花一分钟。锁文件变了才重装。
    NEED_INSTALL=0
    if [ ! -d node_modules ]; then
        NEED_INSTALL=1
    elif [ -f package-lock.json ] && [ package-lock.json -nt node_modules ]; then
        NEED_INSTALL=1
    fi

    if [ "$NEED_INSTALL" -eq 1 ]; then
        if [ -f package-lock.json ]; then
            echo "依赖需要更新（node_modules 缺失或锁文件已变更），执行 npm ci…"
            npm ci || fail "npm ci 失败"
        else
            echo "没有 package-lock.json，执行 npm install…"
            npm install || fail "npm install 失败"
        fi
    else
        echo "依赖已是最新，跳过安装（删除 frontend/node_modules 可强制重装）"
    fi

    npm run build || fail "前端构建失败"
    [ -f "$FRONTEND_DIR/dist/index.html" ] || fail "构建产物缺少 dist/index.html"
    echo "构建产物: $FRONTEND_DIR/dist"
else
    step "跳过前端构建"
    if [ ! -f "$FRONTEND_DIR/dist/index.html" ]; then
        echo "警告：frontend/dist 不存在，打出的包里将没有前端页面。" >&2
        echo "      服务器上需要另行放入构建产物，否则 OpenResty 无静态文件可服务。" >&2
    fi
fi

# ---------------- 组装暂存目录 ----------------
step "组装文件清单"
mkdir -p "$OUT_DIR" || fail "无法创建输出目录 $OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

DEST="$STAGE/$PKG_NAME"
mkdir -p "$DEST"

# copy_tree <相对根目录的路径...>
# 用 tar 管道复制，顺带完成排除规则（比 rsync 可移植：Windows 的 Git Bash 没有 rsync）
copy_tree() {
    local includes=()
    local excludes=(
        "--exclude=.git"
        "--exclude=.git/*"
        "--exclude=.venv"
        "--exclude=node_modules"
        "--exclude=__pycache__"
        "--exclude=*.pyc"
        "--exclude=.pytest_cache"
        "--exclude=.ruff_cache"
        "--exclude=.mypy_cache"
        "--exclude=logs"
        "--exclude=app.pid"
        "--exclude=.pytest_uploads"
        # 密钥与本地数据绝不进发布包
        "--exclude=.env"
        "--exclude=.env.local"
        "--exclude=.env.production"
        "--exclude=uploads"
        "--exclude=.backups"
        "--exclude=_smoke"
        "--exclude=.workbuddy-ai"
        "--exclude=.idea"
        "--exclude=.vscode"
    )
    for item in "$@"; do includes+=("$item"); done
    ( cd "$ROOT" && tar -cf - "${excludes[@]}" "${includes[@]}" ) | ( cd "$DEST" && tar -xf - )
}

copy_tree \
    backend/app \
    backend/alembic \
    backend/alembic.ini \
    backend/requirements.txt \
    backend/manager.sh \
    backend/.env.example \
    backend/.env.dev \
    deploy \
    docs \
    README.md \
    deploy.sh \
    release.sh

# 前端只带构建产物：服务器上没有 Node，带源码只会让人误以为要 npm install
if [ -d "$FRONTEND_DIR/dist" ]; then
    mkdir -p "$DEST/frontend/dist"
    cp -R "$FRONTEND_DIR/dist/." "$DEST/frontend/dist/"
fi

# 让服务器上解包后能直接跑，shell 脚本补回可执行位（tar 会保留，但保险起见）
chmod +x "$DEST/backend/manager.sh" "$DEST/deploy.sh" "$DEST/release.sh" 2>/dev/null

# 清单文件：出问题时第一件事就是看包里到底有什么
{
    echo "包名:      $PKG_NAME"
    echo "版本:      $VERSION"
    echo "构建时间:  $(date '+%Y-%m-%d %H:%M:%S %z')"
    echo "构建主机:  $(hostname 2>/dev/null || echo unknown)"
    echo "前端产物:  $([ -f "$DEST/frontend/dist/index.html" ] && echo '已包含' || echo '未包含')"
    echo
    echo "文件数:    $(find "$DEST" -type f | wc -l | tr -d ' ')"
    echo "未压缩大小: $(du -sh "$DEST" | cut -f1)"
} > "$DEST/BUILD-INFO.txt"

# ---------------- 打包 ----------------
step "打包"
TARBALL="$OUT_DIR/${PKG_NAME}.tar.gz"
# -h 跟随符号链接；--exclude 兜底（比如刚被 copy_tree 漏掉的东西）
( cd "$STAGE" && tar -czf "$TARBALL" "$PKG_NAME" ) || fail "tar 打包失败"

# 校验和：上传后一定在服务器上核对，避免「传了一半」这种最难查的问题
if command -v sha256sum >/dev/null 2>&1; then
    ( cd "$OUT_DIR" && sha256sum "${PKG_NAME}.tar.gz" > "${PKG_NAME}.tar.gz.sha256" )
elif command -v shasum >/dev/null 2>&1; then
    ( cd "$OUT_DIR" && shasum -a 256 "${PKG_NAME}.tar.gz" > "${PKG_NAME}.tar.gz.sha256" )
fi

# 固定名字的副本：部署脚本里引 `qingci-web-latest.tar.gz` 就不会每次改路径
cp -f "$TARBALL" "$OUT_DIR/qingci-web-latest.tar.gz"

SIZE="$(du -h "$TARBALL" | cut -f1)"
step "打包完成"
echo "发布包:   $TARBALL"
[ -f "${TARBALL}.sha256" ] && echo "校验和:   ${TARBALL}.sha256"
echo "固定副本: $OUT_DIR/qingci-web-latest.tar.gz"
echo "大小:     $SIZE"
echo
echo "下一步（把包传到服务器）:"
echo "  scp $TARBALL root@<服务器IP>:/tmp/"
echo "  # 或在 1Panel 的「文件」里直接上传"
echo
echo "服务器上解包并部署（详细步骤见 docs/launch-checklist.md 与 docs/deploy-guide.md）:"
echo "  tar -xzf /tmp/${PKG_NAME}.tar.gz -C /www/wwwroot/"
echo "  mv /www/wwwroot/${PKG_NAME} /www/wwwroot/qingci-web"
echo "  cd /www/wwwroot/qingci-web && ./deploy.sh --first-run    # 首次"
echo "  ./deploy.sh && docker restart qingci-web                 # 之后每次"
echo
echo "注：后端跑在 1Panel 的 Python 运行环境容器里，装依赖 / 迁移 / 起服务"
echo "    都在容器启动命令中，deploy.sh 只做宿主机侧的预检与备份。"
