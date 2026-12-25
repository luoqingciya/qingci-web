#!/usr/bin/env bash
# 在与目标服务器架构、glibc 和 OpenSSL 兼容的 Linux 主机构建原生部署包。
# 用法：./release.sh [--skip-checks] [--no-frontend] [--out DIR]
#   --skip-checks  跳过 Rust 测试和前端检查，仍然编译网关
#   --no-frontend  直接使用已有 frontend/dist，不调用 Node
#   --out DIR      输出目录，默认 release/
# 离线容器版本由 deploy/package-offline.sh 单独构建。
set -Eeuo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$root/release"
checks=1
frontend=1
fail() { printf '打包失败：%s\n' "$*" >&2; exit 1; }
while (( $# )); do
    case "$1" in
        --skip-checks) checks=0 ;;
        --no-frontend) frontend=0 ;;
        --out) out="${2:?--out 需要一个目录}"; shift ;;
        --out=*) out="${1#*=}" ;;
        -h|--help) sed -n '2,7s/^# //p' "$root/release.sh"; exit ;;
        *) fail "未知参数 $1" ;;
    esac
    shift
done
for tool in cargo tar sha256sum install; do
    command -v "$tool" >/dev/null || fail "缺少 $tool"
done
mkdir -p -- "$out"
out="$(cd "$out" && pwd)"
cd "$root"
if (( checks )); then bash backend/test-parallel.sh; fi
if (( frontend )); then
    (
        cd frontend
        npm ci
        if (( checks )); then npm run type-check; npm test; fi
        npm run build:only
    )
fi
[[ -s frontend/dist/index.html ]] || fail '缺少 frontend/dist/index.html，无法生成完整部署包'

target="${CARGO_TARGET_DIR:-$root/backend/gateway/target}"
cargo build --manifest-path backend/gateway/Cargo.toml --bin qingci-gateway --locked --release --target-dir "$target"
binary="$target/release/qingci-gateway"
"$binary" --help >/dev/null
version=$(git describe --tags --always --dirty 2>/dev/null || sed -n 's/^version = "\(.*\)"/\1/p' backend/gateway/Cargo.toml)
[[ "$version" =~ ^[A-Za-z0-9_.+-]+$ ]] || fail '版本号不可用于文件名'
package="qingci-web-$version-$(date -u +%Y%m%d_%H%M%S)"
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
dest="$stage/$package"
mkdir -p "$dest"/{backend/bin,frontend,deploy,docs}
# 仅复制运行文件和公开配置，绝不递归打包 backend 或当前部署目录。
install -m 755 "$binary" "$dest/backend/bin/qingci-gateway"
install -m 755 backend/manager.sh "$dest/backend/"
install -m 644 backend/.env.example "$dest/backend/"
install -m 755 deploy.sh "$dest/"
install -m 644 LICENSE README.md "$dest/"
install -m 644 docs/*.md "$dest/docs/"
cp -a frontend/dist "$dest/frontend/"
cp -a deploy/openresty deploy/licenses "$dest/deploy/"
if find "$dest" \( -type l -o -name '.env' -o -name '.env.*' ! -name '.env.example' -o -name '*.pem' -o -name '*.key' \) -print -quit | grep -q .; then
    fail '发布目录含符号链接或私有配置，请检查静态资源'
fi
{
    printf '版本 %s\n架构 %s\n时间 %s\n' "$version" "$(uname -m)" "$(date -u +%FT%TZ)"
    if command -v ldd >/dev/null; then ldd "$binary" | awk '{print $1}'; fi
} >"$dest/BUILD-INFO.txt"
tar --owner=0 --group=0 --numeric-owner -C "$stage" -czf "$stage/$package.tar.gz" "$package"
cd "$out"
mv -- "$stage/$package.tar.gz" .
sha256sum "$package.tar.gz" >"$package.tar.gz.sha256"
cp --remove-destination -- "$package.tar.gz" qingci-web-latest.tar.gz
sha256sum qingci-web-latest.tar.gz >qingci-web-latest.tar.gz.sha256
printf '发布包 %s/%s.tar.gz\n校验文件 %s/%s.tar.gz.sha256\n' "$out" "$package" "$out" "$package"
