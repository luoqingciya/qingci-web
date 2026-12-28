#!/usr/bin/env bash
# 使用一次性 MySQL 运行全部 Rust 测试。额外参数转发给网关 cargo test。
set -Eeuo pipefail
umask 077
if [[ -n ${CARGO_TARGET_DIR:-} ]]; then
    CARGO_TARGET_DIR=$(realpath -m "$CARGO_TARGET_DIR")
    export CARGO_TARGET_DIR
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
for tool in cargo docker openssl git; do
    command -v "$tool" >/dev/null || { echo "缺少 $tool" >&2; exit 1; }
done
source ../scripts/test-mysql.sh
cargo run --locked -p qingci-gateway -- migrate
cargo test --locked -p qingci_accel
cargo test --locked -p qingci-gateway "$@"
printf 'Rust 后端测试完成，耗时 %s 秒\n' "$SECONDS"
