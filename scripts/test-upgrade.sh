#!/usr/bin/env bash
# 仅使用本地已加载镜像、独立 Compose 项目、随机端口和一次性数据，不清理宿主机镜像。
set -Eeuo pipefail
umask 077
cd "$(dirname "$0")/.."
from=${1:?需要源版本}
to=${2:?需要新版本}
mode=${3:-allinone}
source deploy/compose-files.sh
source deploy/upgrade.sh
qc_older "$from" "$to"
work=$(mktemp -d)
export COMPOSE_PROJECT_NAME="qc-rehearsal-$(openssl rand -hex 6)"
export QINGCI_AUTO_CLEANUP=0 QINGCI_OFFLINE=1
unset COMPOSE_FILE IMAGE_TAG DOCKER_NETWORK COMPOSE_PROFILES ENV_FILE FILE_BROWSER_SOURCE
cp qingci.sh allinone-manage.sh docker-setup.sh install-offline.sh docker-compose{,.allinone,.files,.files-api}.yml "$work/"
mkdir "$work/deploy"
cp deploy/{compose-files,ops,recovery,upgrade}.sh "$work/deploy/"
cd "$work"
mkdir -p ".qingci-ops/$mode" backend/data
chmod 755 ".qingci-ops/$mode"
echo "$to" > VERSION
env_file=.env.allinone; service=qingci; path=/data/uploads
case "$mode" in
  allinone) ;;
  compose) env_file=.env; service=api; path=/app/uploads ;;
  *) exit 2 ;;
esac
cat >"$env_file" <<ENV
IMAGE_TAG=$from
APP_ENV=production
SITE_DOMAIN=localhost
RP_ID=admin.localhost
RP_ORIGIN=http://admin.localhost
SETUP_TOKEN=$(openssl rand -hex 24)
MEILI_ENABLED=false
HTTP_BIND=127.0.0.1:0
HTTPS_BIND=127.0.0.1:0
ENV
if [[ "$mode" == compose ]]; then
  pw=$(openssl rand -hex 18)
  cat >>.env <<ENV
COMPOSE_PROFILES=db
DOCKER_NETWORK=$COMPOSE_PROJECT_NAME-net
DATABASE_URL=mysql://qingci_web:$pw@mysql:3306/qingci_web
MYSQL_PASSWORD=$pw
MYSQL_ROOT_PASSWORD=$(openssl rand -hex 24)
SECRET_KEY=$(openssl rand -hex 48)
FERNET_KEY=$(openssl rand -base64 32 | tr '+/' '-_')
ENV
fi
dc() { qingci_compose_files "$mode" "$env_file"; qc_dc "$@"; }
finish() {
  local f vol
  dc down --timeout 15 -v >/dev/null 2>&1 || true
  for f in docker-compose.qingci-restore-*.yml saved-*.yml; do
    [[ -f "$f" ]] || continue
    while read -r vol; do
      [[ "$vol" =~ ^qc-([0-9a-f]{24})-[a-z_]+$ ]] || continue
      token=${BASH_REMATCH[1]}
      if [[ $(docker volume inspect -f '{{index .Labels "qingci.recovery"}}' "$vol" 2>/dev/null) == "$token" ]]; then
        docker volume rm "$vol" >/dev/null
      fi
    done < <(awk '$1=="name:" {print $2}' "$f")
  done
  docker volume ls -q --filter "label=com.docker.compose.project=$COMPOSE_PROJECT_NAME" | xargs -r docker volume rm >/dev/null
  rm -r -- "$work"
}
trap finish EXIT
trap 'echo "跨版本演练失败 $mode 行号 $LINENO" >&2' ERR
echo "隔离验证 $mode $from → $to，项目 $COMPOSE_PROJECT_NAME"
dc up -d --pull never --no-build --wait --wait-timeout 180
cid=$(dc ps -q "$service")
docker exec "$cid" sh -ec 'echo old >"$1/probe"' probe "$path"
./qingci.sh check
if [[ -n "${QC_TEST_BUNDLE:-}" ]]; then
  ./qingci.sh upgrade --bundle "$QC_TEST_BUNDLE"
else
  ./qingci.sh upgrade "$to"
fi
jq -e --arg from "$from" --arg to "$to" '.previous==$from and .current==$to and .status=="success" and (.snapshots|length)==2' \
  ".qingci-ops/$mode/status.json" >/dev/null
./qingci.sh cleanup --dry-run
read -r before after <".backups/$mode/pair"
./qingci.sh drill "$after"
cid=$(dc ps -q "$service")
docker exec "$cid" sh -ec 'echo new >"$1/probe"' probe "$path"
if [[ "$mode" == allinone ]]; then
  # 模拟升级后故障，验证应用已停止时仍能从独立快照恢复。
  dc stop --timeout 15 qingci
fi
./qingci.sh rollback --yes
[[ "$(qingci_env_value "$env_file" IMAGE_TAG)" == "$from" ]]
[[ $(docker exec "$(dc ps -q "$service")" cat "$path/probe") == old ]]
[[ $(docker exec "$cid" true 2>/dev/null || echo gone) == gone ]]
./qingci.sh check
./qingci.sh verify
jq -e --arg from "$from" '.current==$from and .last_restore.status=="success" and .last_drill.status=="success"' \
  ".qingci-ops/$mode/status.json" >/dev/null
echo "跨版本升级、演练与回滚验证通过 $mode"
