#!/usr/bin/env bash
# 在解开的部署包目录内运行，全程不从网络获取镜像。
set -euo pipefail
umask 077
cd "$(dirname "$0")"
mode=${1:-allinone}
action=${2:-init}
# 在原部署目录补装证书时，直接操作运行中的容器，无需保留镜像压缩包。
if [[ "$mode:$action" == allinone:https ]]; then
  shift 2
  exec bash ./allinone-manage.sh https "$@"
fi
case "$mode:$action" in
  allinone:init|allinone:upgrade|compose:init|compose:upgrade|allinone:load|compose:load) ;;
  *) echo "用法: $0 {allinone|compose} {init|upgrade|load} 或 $0 allinone https <ZIP 或证书链和私钥>" >&2; exit 2 ;;
esac
[[ -s VERSION && -s IMAGES.sha256 ]] || { echo '请使用 Release 附带的 deploy 包。' >&2; exit 1; }
read -r tag < VERSION
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
archive="qingci-web-$tag-linux-amd64-$mode.tar.gz"
[[ -f "$archive" ]] || { echo "缺少同目录镜像文件 $archive" >&2; exit 1; }
awk -v n="$archive" '$2==n {print; found++} END { exit found!=1 }' IMAGES.sha256 | sha256sum -c -
docker compose version >/dev/null
case "$(docker version --format '{{.Server.Os}}/{{.Server.Arch}}')" in
  linux/amd64) ;;
  *) echo "此包仅适用于 linux/amd64 守护进程。" >&2; exit 1 ;;
esac
if [[ "$action" == upgrade ]]; then
  source ./deploy/compose-files.sh
  source ./deploy/upgrade.sh
  env_file=.env
  if [[ "$mode" == allinone ]]; then env_file=${ENV_FILE:-.env.allinone}; fi
  qingci_upgrade "$mode" "$env_file" "$tag" "$archive"
  exit 0
fi
docker load --input "$archive"
[[ "$action" != load ]] || exit 0
export QINGCI_OFFLINE=1 QINGCI_RELEASE_TAG="$tag"
if [[ "$mode" = allinone ]]; then
  exec bash ./allinone-manage.sh init
fi
[[ ! -e .env ]] || { echo '已存在 .env，请使用 upgrade。' >&2; exit 1; }
exec bash ./docker-setup.sh --up
