#!/usr/bin/env bash
# 输出测试库路径。先使用指定的本地文件，缺省数据缓存到 pytest 目录。
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -n ${IP2REGION_XDB:-} ]]; then
  [[ -f "$IP2REGION_XDB" ]] || { echo "IP2REGION_XDB 指向的文件不存在" >&2; exit 1; }
  printf '%s\n' "$IP2REGION_XDB"
  exit 0
fi

revision=6a53f6acfca7c3a5bdaa953cd1745fc7dc6b920f
digest=6521281ff8f6a9c03559cf8b140fc7d7e884e1d56fb439cc3e32dc533c8aea4e
cache=.pytest_cache/ip2region
mkdir -p "$cache"
file="$cache/$revision.xdb"
verify() { printf '%s  %s\n' "$digest" "$1" | sha256sum -c --status; }
if [[ ! -f "$file" ]] || ! verify "$file"; then
  tmp=$(mktemp "$cache/download.XXXXXXXX")
  trap 'rm -f -- "$tmp"' EXIT
  curl -fsSL --max-time 45 --retry 2 -o "$tmp" \
    "https://raw.githubusercontent.com/lionsoul2014/ip2region/$revision/data/ip2region_v4.xdb"
  verify "$tmp" || { echo 'ip2region 测试库校验失败' >&2; exit 1; }
  mv "$tmp" "$file"
fi
printf '%s/%s\n' "$PWD" "$file"
