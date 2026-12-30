#!/bin/sh
# Usage: sh install.sh https://www.example.com/api/v1/ai
set -eu
umask 077
base=${1%/}
case "$base" in https://*|http://localhost:*|http://127.0.0.1:*) ;; *) echo "请使用 HTTPS 网关地址" >&2; exit 1;; esac
command -v cargo >/dev/null || { echo "请先安装 Rust 和 Cargo" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -r -- "$tmp"' EXIT
mkdir "$tmp/src"
for part in Cargo.toml Cargo.lock main.rs; do
    curl -fsS "$base/client/$part" -o "$tmp/$part"
done
mv "$tmp/main.rs" "$tmp/src/main.rs"
cargo install --locked --path "$tmp" --force
printf '已安装。请执行 ai login %s\n' "$base"
