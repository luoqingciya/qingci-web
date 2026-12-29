#!/usr/bin/env bash
# GitHub Release 和维护者共用同一打包入口。镜像必须已加载到本机。
set -euo pipefail
cd "$(dirname "$0")/.."
version=${1:?需要 vX.Y.Z}
[[ "$version" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 2
out=${2:-release/offline}
mkdir -p "$out"
out=$(cd "$out" && pwd)
owner=${GITHUB_REPOSITORY_OWNER:-luoqingciya}
base="ghcr.io/${owner,,}/qingci-web"
stem="qingci-web-$version-linux-amd64"
save() {
  local name=$1 image
  shift
  for image; do
    [[ "$(docker image inspect -f '{{.Os}}/{{.Architecture}}' "$image")" == linux/amd64 ]] ||
      { echo "需要 linux/amd64 镜像 $image" >&2; exit 1; }
  done
  docker image save "$@" | gzip -1 > "$out/$stem-$name.tar.gz"
}
save allinone "$base-allinone:$version"
save compose "$base-api:$version" "$base-web:$version" mysql:8.4 getmeili/meilisearch:v1.12.8
stage=$(mktemp -d)
trap 'rm -r -- "$stage"' EXIT
mkdir -p "$stage/deploy"
cp deploy/{compose-files,upgrade,ops,recovery}.sh "$stage/deploy/"
cp -a qingci.sh allinone-manage.sh docker-setup.sh install-offline.sh docker-compose{,.allinone,.files,.files-api}.yml .env.example LICENSE README.md docs "$stage/"
cp -a deploy/licenses deploy/openresty "$stage/deploy/"
printf '%s\n' "$version" > "$stage/VERSION"
(cd "$out"; sha256sum "$stem-allinone.tar.gz" "$stem-compose.tar.gz") > "$stage/IMAGES.sha256"
tar -czf "$out/qingci-web-$version-deploy.tar.gz" -C "$stage" .
tar -tzf "$out/qingci-web-$version-deploy.tar.gz" ./allinone-manage.sh ./deploy/compose-files.sh ./deploy/upgrade.sh ./deploy/ops.sh ./deploy/recovery.sh ./qingci.sh ./deploy/openresty/qingci-locations.conf ./deploy/openresty/qingci-git-locations.conf ./deploy/openresty/qingci-base-headers.conf ./deploy/openresty/qingci-access-log.conf ./docker-compose.files.yml ./docker-compose.files-api.yml ./install-offline.sh ./IMAGES.sha256 ./VERSION >/dev/null
(cd "$out"; sha256sum "$stem-allinone.tar.gz" "$stem-compose.tar.gz" "qingci-web-$version-deploy.tar.gz" > SHA256SUMS; sha256sum --check SHA256SUMS)
