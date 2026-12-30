#!/usr/bin/env bash
# CI and local checks share these entry points. Run npm ci in frontend first.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

check_repo() (
  node scripts/sync-previews.mjs --check
  node scripts/version.mjs --check "${1:-}"
  node --test scripts/version.test.mjs
  bash scripts/upgrade-retention.test.sh

  local work file count=0
  work=$(mktemp -d)
  trap 'rm -r -- "$work"' EXIT
  git ls-files --cached --others --exclude-standard -z -- '*.sh' >"$work/scripts"
  while IFS= read -r -d '' file; do
    case "$(head -n 1 "$file")" in
      '#!/bin/sh') sh -n "$file" ;;
      '#!/usr/bin/env bash'|'#!/bin/bash') bash -n "$file" ;;
      *) echo "未声明 Shell 类型 $file" >&2; exit 1 ;;
    esac
    ((count += 1))
  done <"$work/scripts"
  echo "Shell 语法检查通过，共 $count 个脚本"

  # Compose also reads the service's env_file. Never overwrite or use the local .env.
  cp .env.example "$work/.env"
  cp docker-compose{,.allinone,.files,.files-api}.yml "$work/"
  cd "$work"
  compose_check() {
    env -i PATH="$PATH" HOME="$HOME" FILE_BROWSER_SOURCE="$work" \
      docker compose -p qingci-check --env-file .env "$@" config -q
  }
  compose_check -f docker-compose.yml
  compose_check -f docker-compose.yml -f docker-compose.files-api.yml --profile db --profile search
  compose_check -f docker-compose.allinone.yml
  compose_check -f docker-compose.allinone.yml -f docker-compose.files.yml
  echo 'Compose 配置检查通过'
)

check_backend() {
  (
    CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-backend/target}")
    export CARGO_TARGET_DIR
    cd backend/gateway/client
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
  )
  cargo fmt --manifest-path backend/Cargo.toml --all --check
  cargo clippy --manifest-path backend/Cargo.toml --locked --workspace --all-targets -- -D warnings
  bash backend/test-parallel.sh
  bash deploy/allinone/test-git-backup.sh
}

check_frontend() {
  npm --prefix frontend run check
}

case "${1:-all}" in
  all) check_repo; check_backend; check_frontend ;;
  repo) check_repo "${2:-}" ;;
  backend) check_backend ;;
  frontend) check_frontend ;;
  e2e) bash scripts/test-browser.sh ;;
  *) echo "用法: bash scripts/check.sh [all|repo [vX.Y.Z]|backend|frontend|e2e]" >&2; exit 2 ;;
esac
