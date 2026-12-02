#!/usr/bin/env bash
#
# qingci-web 发布包构建（在 Linux 开发机运行，不在服务器运行）
#
# 用法：
#   ./release.sh                  构建（默认跑门禁：后端测试 + 前端类型检查/单测）
#   ./release.sh --skip-checks    跳过门禁，只打包
#   ./release.sh --no-frontend    不构建前端，复用现有 frontend/dist
#   ./release.sh --out DIR        输出目录，默认 release/
#   ./release.sh -h
#
# 产出（release/ 下）：
#   qingci-web-<版本>-<时间戳>.tar.gz
#   qingci-web-<版本>-<时间戳>.tar.gz.sha256
#   qingci-web-latest.tar.gz          固定名字的副本
#
# 依赖：bash 4+、rsync、tar、sha256sum、node/npm（构建前端时）
#       后端门禁需要 backend/.venv，不存在则跳过并提示

set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="$ROOT/release"
SKIP_CHECKS=0
SKIP_FRONTEND=0

usage() {
    sed -n '3,17p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
    exit 0
}

while (($#)); do
    case "$1" in
        --skip-checks) SKIP_CHECKS=1 ;;
        --no-frontend) SKIP_FRONTEND=1 ;;
        --out)         OUT_DIR="${2:?--out 需要一个目录参数}"; shift ;;
        --out=*)       OUT_DIR="${1#*=}" ;;
        -h|--help)     usage ;;
        *)             echo "未知参数: $1（-h 查看用法）" >&2; exit 2 ;;
    esac
    shift
done

step() { printf '\n=== %s ===\n' "$*"; }
fail() { printf '打包中止: %s\n' "$*" >&2; exit 1; }

BACKEND="$ROOT/backend"
FRONTEND="$ROOT/frontend"
VENV_PY="$BACKEND/.venv/bin/python"

# ---------------- 预检 ----------------
step "预检"
for cmd in rsync tar sha256sum; do
    command -v "$cmd" >/dev/null || fail "缺少命令: $cmd"
done
[ -d "$BACKEND/app" ] || fail "找不到 backend/app，请在项目根目录运行"

VERSION="unknown"
if command -v git >/dev/null && [ -d "$ROOT/.git" ]; then
    VERSION="$(git -C "$ROOT" describe --tags --always --dirty 2>/dev/null || echo unknown)"
fi
STAMP="$(date +%Y%m%d_%H%M%S)"
PKG="qingci-web-${VERSION}-${STAMP}"
printf '根目录: %s\n版本:   %s\n包名:   %s.tar.gz\n' "$ROOT" "$VERSION" "$PKG"

# ---------------- 门禁 ----------------
if ((SKIP_FRONTEND == 0)); then
    step "准备前端依赖"
    command -v node >/dev/null || fail "需要 node（或用 --no-frontend）"
    cd "$FRONTEND"
    # 只在 node_modules 缺失或锁文件更新时安装；放在门禁前确保首次打包能跑通 type-check / test
    if [[ ! -d node_modules ]] ||
        { [[ -f package-lock.json ]] && [[ package-lock.json -nt node_modules ]]; }; then
        if [[ -f package-lock.json ]]; then
            echo "安装依赖：npm ci"
            npm ci
        else
            echo "安装依赖：npm install（无 package-lock.json）"
            npm install
        fi
    else
        echo "依赖已是最新，跳过安装"
    fi
    cd "$ROOT"
fi

if ((SKIP_CHECKS == 0)); then
    if [[ -x "$VENV_PY" ]]; then
        step "后端测试"
        (cd "$BACKEND" && "$VENV_PY" -m pytest -q) || fail "后端测试未通过"
    else
        echo "提示：backend/.venv 不存在，跳过后端测试" >&2
    fi

    if ((SKIP_FRONTEND == 0)); then
        step "前端类型检查与单测"
        (cd "$FRONTEND" && npm run type-check) || fail "前端类型检查未通过"
        (cd "$FRONTEND" && npm run test -- --run) || fail "前端单测未通过"
    fi
fi

# ---------------- 前端构建 ----------------
if ((SKIP_FRONTEND == 0)); then
    step "构建前端"
    cd "$FRONTEND"
    npm run build
    [[ -f dist/index.html ]] || fail "构建产物缺少 frontend/dist/index.html"
    cd "$ROOT"
else
    step "跳过前端构建"
    [[ -f "$FRONTEND/dist/index.html" ]] ||
        echo "警告：frontend/dist 不存在，包内不会有前端页面" >&2
fi

# ---------------- 组装 ----------------
step "组装文件清单"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
DEST="$STAGE/$PKG"
mkdir -p "$DEST"

# 排除规则集中一处，避免多套清单走偏
EXCLUDES=(
    .git
    .venv
    '.venv*'
    node_modules
    __pycache__
    '*.pyc'
    .pytest_cache
    .ruff_cache
    .mypy_cache
    .pytest_uploads
    logs
    app.pid
    uploads
    .backups
    _smoke
    .idea
    .vscode
    .workbuddy*
    # 密钥与本地数据不进包
    .env
    .env.dev
    .env.local
    .env.production
)

# 包内路径清单
INCLUDES=(
    backend/app
    backend/alembic
    backend/alembic.ini
    backend/requirements.txt
    backend/requirements.lock
    backend/manager.sh
    backend/.env.example
    deploy
    docs
    README.md
    deploy.sh
    release.sh
)

# 前端只带构建产物：服务器没有 Node，带源码会让人以为要 npm install
[[ -d "$FRONTEND/dist" ]] && INCLUDES+=(frontend/dist)

rsync_args=(-a --relative)
for pattern in "${EXCLUDES[@]}"; do
    rsync_args+=(--exclude="$pattern")
done
(cd "$ROOT" && rsync "${rsync_args[@]}" "${INCLUDES[@]}" "$DEST/")

chmod +x "$DEST/backend/manager.sh" "$DEST/deploy.sh" "$DEST/release.sh"

{
    echo "包名:       $PKG"
    echo "版本:       $VERSION"
    echo "构建时间:   $(date '+%Y-%m-%d %H:%M:%S %z')"
    echo "构建主机:   $(hostname)"
    echo "前端产物:   $([[ -f "$DEST/frontend/dist/index.html" ]] && echo 已包含 || echo 未包含)"
    echo "文件数:     $(find "$DEST" -type f | wc -l)"
    echo "未压缩大小: $(du -sh "$DEST" | cut -f1)"
} >"$DEST/BUILD-INFO.txt"

# ---------------- 打包 ----------------
step "打包"
TARBALL="$OUT_DIR/${PKG}.tar.gz"
# 归一属主：解压到服务器时不带开发机的 uid/gid
(cd "$STAGE" && tar --owner=0 --group=0 --numeric-owner --exclude-vcs -czf "$TARBALL" "$PKG")

(cd "$OUT_DIR" && sha256sum "${PKG}.tar.gz" >"${PKG}.tar.gz.sha256")
cp -f "$TARBALL" "$OUT_DIR/qingci-web-latest.tar.gz"
(cd "$OUT_DIR" && sha256sum "qingci-web-latest.tar.gz" >"qingci-web-latest.tar.gz.sha256")

step "完成"
printf '发布包: %s\n大小:   %s\n校验和: %s.sha256\n副本:   %s/qingci-web-latest.tar.gz\n' \
    "$TARBALL" "$(du -h "$TARBALL" | cut -f1)" "$TARBALL" "$OUT_DIR"
cat <<EOF

上传与部署（详见 docs/deploy-guide.md）：
  scp $TARBALL root@<服务器IP>:/tmp/
  ssh root@<服务器IP> 'cd /tmp && sha256sum -c ${PKG}.tar.gz.sha256'
  tar -xzf /tmp/${PKG}.tar.gz -C /opt/ && mv /opt/${PKG} /opt/qingci-web
  cd /opt/qingci-web && ./deploy.sh --first-run    # 首次
  cd /opt/qingci-web && ./deploy.sh                # 之后每次
EOF
