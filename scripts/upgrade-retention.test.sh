#!/usr/bin/env bash
# 在临时目录执行真实升级入口。假 Docker 只记录调用，不连接本机守护进程。
set -Eeuo pipefail
umask 077
cd "$(dirname "$0")/.."
root=$PWD
work=$(realpath "$(mktemp -d)")
trap 'rm -rf -- "$work"' EXIT
trap 'echo "升级保留测试失败，目录 ${PWD##*/}，行号 $LINENO" >&2; if [[ -f upgrade.log ]]; then cat upgrade.log >&2; fi' ERR
mkdir "$work/bin"
cat >"$work/bin/docker" <<'FAKE'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >>docker.log
prefix=ghcr.io/luoqingciya/qingci-web
active=$(cat running)
version=${IMAGE_TAG:-$active}
service=${!#}
[[ "$service" != qingci ]] || service=allinone
image_id() { printf 'sha256:%s\n' "$(printf '%s' "$1" | sha256sum | cut -d' ' -f1)"; }
case "$1 $2" in
  'info '*) echo 2147483648 ;;
  'version '*) echo linux/amd64 ;;
  'load '*|'tag '*) : ;;
  'compose '*)
    shift
    while [[ $1 == --env-file || $1 == -f ]]; do shift 2; done
    case "$1" in
      version|pull) : ;;
      config) if [[ ${!#} == --services && -f local-db ]]; then echo mysql; fi ;;
      ps) if [[ ${!#} != mysql || -f local-db ]]; then echo "${!#}"; fi ;;
      up) echo "$version" > running ;;
      *) exit 91 ;;
    esac ;;
  'inspect '*)
    if [[ "$service" == other ]]; then service=allinone; active=v1.3.19; fi
    case "$*" in
      *Config.Image*) echo "$prefix-$service:$active" ;;
      *State.Health*) echo healthy ;;
      *Mounts*)
        if [[ "$service" == mysql && $active == v1.3.22 && -f changed-volume ]]; then
          echo replacement_mysql_data
        else echo demo_qingci_data; fi ;;
      *'.Image'*) image_id "$prefix-$service:$active" ;;
      *) exit 92 ;;
    esac ;;
  'exec '*)
    case "$*" in
      *subjectAltName*) if [[ -f redirect ]]; then echo 'DNS:example.test, DNS:www.example.test, DNS:admin.example.test'; fi ;;
      *'du -sm'*) echo 1 ;;
      *'/api/v1/platform/modules'*) echo '{"code":0,"data":{"enable_blog":true,"enable_share":true}}' ;;
      *Twitterbot*)
        if [[ -f bad-card && $* == *://share.* ]]; then printf '<div id="app"></div>\n200'
        else printf '<link rel="canonical" href="https://example.test/"><meta property="og:title" content="中文标题"><meta property="og:image" content="https://example.test/cover.jpg">\n200'; fi ;;
      *'/api/v1/blog/posts'*) echo '{"code":0,"data":{"items":[{"slug":"abc"}]}}' ;;
      *'/api/v1/auth/setup/status'*) echo '{"code":0,"data":{"initialized":true}}' ;;
      *'/api/v1/search'*)
        if [[ -f fail-search ]]; then exit 22
        elif [[ -f bad-count ]]; then echo '{"code":0,"data":{"total":"unknown"}}'
        else echo '{"code":0,"data":{"total":0}}'; fi ;;
      *'/healthz'*) echo ok ;;
      *'/assets/'*)
        case "${!#}" in
          */assets/index-abc.css) echo '200 1024 text/css; charset=utf-8' ;;
          */assets/index-abc.js) echo '200 4096 application/javascript' ;;
          */assets/vendor-X_y.js)
            if [[ -f bad-asset && "${!#}" == *://admin.* ]]; then cat bad-asset
            else echo '200 4096 text/javascript'; fi ;;
          *) exit 22 ;;
        esac ;;
      *--connect-to*)
        if [[ ${!#} == https://example.test/ && -f redirect ]]; then
          printf '\n301 %s' "$(cat redirect)"
        elif [[ ${!#} == https://www.example.test/ && -f loop ]]; then
          printf '\n302 https://example.test/'
        else
          if [[ ! -f missing-entry ]]; then printf '<script type="module" src="/assets/index-abc.js"></script>'; fi
          printf '<link rel="modulepreload" href="/assets/vendor-X_y.js"><link rel="stylesheet" href="/assets/index-abc.css"><div id="app"></div>\n200 '
        fi ;;
      *mysqldump*)
        [[ ! -f fail-after || $active != v1.3.22 ]] || exit 1
        if [[ -f truncated ]]; then echo 'SELECT 1;'; exit 0; fi
        printf 'SELECT 1;\n-- Dump completed\n' ;;
      *'tar '*) tar -cf - VERSION ;;
      *'/api/v1/health/db'*) [[ ! -f fail-db ]] ;;
      *'/api/v1/health'*) printf '{"code":0,"data":{"version":"%s"}}\n' "${active#v}" ;;
    esac ;;
  'image inspect')
    if [[ "$*" == *'.Size'* ]]; then echo 1024; exit; fi
    if [[ -f missing-rollback && ${!#} == *:v1.3.20 ]]; then exit 1; fi
    if [[ "${!#}" == qingci-web-allinone:rollback-20261229100000 ]]; then
      image_id "$prefix-allinone:v1.3.18"
    else image_id "${!#}"; fi ;;
  'image ls')
    for component in allinone api web; do
      printf "$prefix-$component:%s\n" v1.3.{18,19,20,22,23} latest
    done
    echo qingci-web-allinone:rollback-20261229100000
    echo unrelated:v1.0.0 ;;
  'ps '*)
    # 即使旧镜像由已停止容器占用，也必须留存。
    if [[ -f shared && "$*" == *'{{.ID}} {{.Image}}'* ]]; then
      echo "other $prefix-allinone:v1.3.19"
    elif [[ "$*" == *"$(image_id "$prefix-allinone:v1.3.19")"* ]]; then
      echo other
    fi ;;
  'image rm') echo "${!#}" >>removed ;;
  *) echo "未预期的 Docker 调用 $*" >&2; exit 93 ;;
esac
FAKE
chmod +x "$work/bin/docker"

setup() {
  mkdir -p "$work/$1/deploy"
  cd "$work/$1"
  cp "$root"/{qingci.sh,allinone-manage.sh,install-offline.sh,docker-setup.sh,docker-compose.yml,docker-compose.allinone.yml} .
  cp "$root"/deploy/{compose-files,upgrade,ops,recovery}.sh deploy/
  echo "IMAGE_TAG=v1.3.20" >"$2"
  echo v1.3.20 > running
  echo v1.3.22 > VERSION
  for version in v1.3.{18,19,20,22,23}; do
    for kind in deploy linux-amd64-allinone linux-amd64-compose; do
      echo "$version" >"qingci-web-$version-$kind.tar.gz"
    done
  done
  sha256sum qingci-web-v1.3.22-linux-*.tar.gz > IMAGES.sha256
  echo unrelated > manual.tar.gz
  ln -s manual.tar.gz qingci-web-v1.3.17-deploy.tar.gz
}

upgrade() {
  env -i PATH="$work/bin:$PATH" HOME="$work" DOCKER_HOST="unix://$work/unused" \
    QINGCI_AUTO_CLEANUP="${QINGCI_AUTO_CLEANUP:-1}" QINGCI_MIN_FREE_MB="${QINGCI_MIN_FREE_MB:-0}" \
    bash "$@" >upgrade.log 2>&1
}

setup online .env.allinone
# 旧版目录名带目标版本，归档里的 VERSION 才是实际受保护的版本。
legacy=$PWD-backups/before-v1.3.20-20261229T100000Z
mkdir -p "$legacy"
echo demo_qingci_data >"$legacy/volume"
touch "$legacy/image" "$legacy/revision"
echo v1.3.19 >"$legacy/VERSION"
tar -czf "$legacy/deployment.tar.gz" -C "$legacy" ./VERSION
rm "$legacy/VERSION"
echo 'SELECT 1;' | gzip >"$legacy/mysql.sql.gz"
(cd "$legacy" && sha256sum volume *.gz >SHA256SUMS)
cp -a "$legacy" "${legacy}1"   # 未知目录名
cp -a "$legacy" "${legacy}-copy"
touch "${legacy}-copy/.manual"
upgrade allinone-manage.sh upgrade
grep -q ' pull' docker.log
grep -Fxq 'IMAGE_TAG=v1.3.22' .env.allinone
[[ -f qingci-web-v1.3.20-deploy.tar.gz && -f qingci-web-v1.3.22-linux-amd64-allinone.tar.gz ]]
[[ -f qingci-web-v1.3.23-deploy.tar.gz && ! -e qingci-web-v1.3.18-deploy.tar.gz ]]
[[ -f qingci-web-v1.3.18-linux-amd64-compose.tar.gz && ! -e qingci-web-v1.3.18-linux-amd64-allinone.tar.gz ]]
[[ -L qingci-web-v1.3.17-deploy.tar.gz && -f manual.tar.gz ]]
[[ ! -e "$legacy" && -d "${legacy}1" && -f "${legacy}-copy/.manual" && -f "${legacy}-copy/mysql.sql.gz" ]]
grep -Fxq 'ghcr.io/luoqingciya/qingci-web-allinone:v1.3.18' removed
grep -Fxq 'qingci-web-allinone:rollback-20261229100000' removed
[[ $(wc -l <removed) == 2 ]]
jq -e '.previous=="v1.3.20" and .current=="v1.3.22" and (.snapshots|length)==2 and .status=="success"' .qingci-ops/allinone/status.json >/dev/null
upgrade qingci.sh check
upgrade qingci.sh verify
upgrade qingci.sh list
grep -q verified upgrade.log

# 重跑同一版本时，仍可回退至上次实际运行的版本。
: >removed
upgrade allinone-manage.sh upgrade
[[ -f qingci-web-v1.3.20-deploy.tar.gz && ! -s removed ]]
[[ $(find .backups/allinone -name SHA256SUMS | wc -l) == 2 ]]
[[ $(grep -c ' pull' docker.log) == 1 ]]

# 再次升级只保留新、旧两版可校验的升级快照，额外文件所属目录不参与轮转。
echo v1.3.23 >VERSION
touch shared
manual=.backups/allinone/v1.3.20-manual01
cp -a "$(find .backups/allinone -name 'v1.3.20-*' -print -quit)" "$manual"
touch "$manual/keep"
upgrade allinone-manage.sh upgrade
[[ ! -s removed && ! -e qingci-web-v1.3.20-deploy.tar.gz && -f "$manual/keep" ]]
versions=$(cat .backups/allinone/v*/version | sort -V)
[[ "$versions" == $'v1.3.20\nv1.3.22\nv1.3.23' ]]
for dir in .backups/allinone/v*/; do
  (cd "$dir" && sha256sum -c --quiet SHA256SUMS && gzip -t mysql.sql.gz)
done

setup offline .env
touch local-db
echo IMAGE_TAG=v1.3.18 >.env.before-v1.3.20-1712345678
echo IMAGE_TAG=v1.3.20 >.env.before-v1.3.22-1712345679
upgrade install-offline.sh compose upgrade
grep -q '^load ' docker.log
grep -Fxq 'IMAGE_TAG=v1.3.22' .env
[[ -f qingci-web-v1.3.20-linux-amd64-compose.tar.gz && ! -e qingci-web-v1.3.18-linux-amd64-compose.tar.gz ]]
[[ ! -e .env.before-v1.3.20-1712345678 && -f .env.before-v1.3.22-1712345679 ]]
grep -Fxq 'ghcr.io/luoqingciya/qingci-web-api:v1.3.18' removed
grep -Fxq 'ghcr.io/luoqingciya/qingci-web-web:v1.3.18' removed
[[ $(wc -l <removed) == 4 ]]
[[ $(find .backups/compose -name mysql.sql.gz | wc -l) == 2 ]]

setup changed-volume .env
touch local-db changed-volume
if upgrade docker-setup.sh --upgrade; then echo 'MySQL 卷已变化却返回成功' >&2; exit 1; fi
grep -Fxq 'IMAGE_TAG=v1.3.20' .env
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]

setup disabled .env
QINGCI_AUTO_CLEANUP=0 upgrade docker-setup.sh --upgrade
grep -Fxq 'IMAGE_TAG=v1.3.22' .env
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]
[[ -z $(find .backups/compose -name mysql.sql.gz) ]]
upgrade qingci.sh cleanup --dry-run
grep -q '预览完成' upgrade.log
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]
upgrade qingci.sh cleanup
[[ -s removed && ! -f qingci-web-v1.3.18-deploy.tar.gz ]]
upgrade qingci.sh backup
[[ $(find .backups/compose -maxdepth 1 -name 'manual-*' | wc -l) == 1 ]]
read -r previous_id current_id < .backups/compose/pair
echo corrupt >>".backups/compose/$previous_id/config.tar.gz"
if upgrade qingci.sh cleanup; then exit 1; fi
jq -e '.previous==null and any(.snapshots[]; .integrity=="failed")' .qingci-ops/compose/status.json >/dev/null
if upgrade qingci.sh restore "../$current_id" --yes || upgrade qingci.sh rollback; then exit 1; fi

setup canonical .env.allinone
echo SITE_DOMAIN=example.test >>.env.allinone
echo https://www.example.test/ >redirect
upgrade qingci.sh check
grep -Fq 'www.example.test:443:127.0.0.1:443' docker.log
grep -Fq 'https://www.example.test/api/v1/blog/posts?' docker.log
grep -Fq 'https://www.example.test/api/v1/search?' docker.log
grep -Fq 'https://www.example.test/assets/index-abc.js' docker.log
grep -Fq 'https://admin.example.test/assets/index-abc.css' docker.log
grep -Fq 'blog.example.test/abc' docker.log
grep -Fq 'share.example.test/' docker.log
touch bad-card
if upgrade qingci.sh check; then echo '未拦截预览卡片回落到 SPA' >&2; exit 1; fi
rm bad-card
for result in '200 100 text/html' '200 0 text/javascript' '302 123 text/javascript'; do
  echo "$result" >bad-asset
  if upgrade qingci.sh check; then echo '未拦截异常静态资源' >&2; exit 1; fi
done
rm bad-asset
for fault in missing-entry bad-count; do
  touch "$fault"
  if upgrade qingci.sh check; then echo "未拦截 $fault" >&2; exit 1; fi
  rm "$fault"
done
touch loop
if upgrade qingci.sh check; then echo '未拦截循环跳转' >&2; exit 1; fi
rm loop
for url in http://www.example.test/ https://www.example.test.invalid/; do
  echo "$url" >redirect
  if upgrade qingci.sh check; then echo '未拦截降级或外部跳转' >&2; exit 1; fi
  ! grep -Fq "$url" docker.log || exit 1
done

setup preflight .env.allinone
if QINGCI_MIN_FREE_MB=99999999 upgrade qingci.sh upgrade; then echo '磁盘门槛未生效' >&2; exit 1; fi
grep -Fxq v1.3.20 running
touch fail-search
if upgrade qingci.sh upgrade; then echo '搜索失败仍完成升级' >&2; exit 1; fi
grep -Fxq v1.3.20 running
[[ ! -e removed && -s .backups/allinone/pending ]]

# 未知来源版本或降级不能触发清理。
setup online-compose .env
echo latest > running
echo IMAGE_TAG=latest >.env
upgrade docker-setup.sh --upgrade
grep -Fxq 'IMAGE_TAG=v1.3.22' .env
echo v1.3.20 >VERSION
upgrade docker-setup.sh --upgrade
grep -Fxq 'IMAGE_TAG=v1.3.20' .env
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]

setup failure .env.allinone
touch truncated
if upgrade install-offline.sh allinone upgrade; then echo '不完整的 SQL 快照未阻止升级' >&2; exit 1; fi
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]
[[ -z $(find .backups/allinone -mindepth 1 -type d -print -quit) ]]
if grep -q '^load ' docker.log; then echo '备份失败时不应加载镜像' >&2; exit 1; fi
rm truncated
touch fail-db
if upgrade install-offline.sh allinone upgrade; then echo '探活失败却返回成功' >&2; exit 1; fi
grep -q '/api/v1/health/db' docker.log
grep -Fxq v1.3.20 running
grep -Fxq 'IMAGE_TAG=v1.3.20' .env.allinone
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]

# 服务已验证，但新快照写入失败。保留新服务及旧资源，避免误清理。
rm fail-db
touch fail-after
upgrade install-offline.sh allinone upgrade
grep -Fxq v1.3.22 running
grep -Fxq 'IMAGE_TAG=v1.3.22' .env.allinone
grep -q WARN upgrade.log
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]
[[ -z $(find .backups/allinone -name 'v1.3.22-*' -print -quit) ]]

setup missing-rollback .env.allinone
touch missing-rollback
upgrade allinone-manage.sh upgrade
grep -Fxq v1.3.22 running
grep -q WARN upgrade.log
[[ ! -e removed && -f qingci-web-v1.3.18-deploy.tar.gz ]]

# 最终切换计划必须精确指向新建卷；原卷、绑定挂载与外部库均不可用于自动切换。
(
  source deploy/upgrade.sh
  source deploy/recovery.sh
  mode=allinone; token=test; old_cid=original; subject=v1.3.20
  docker() { echo rehearsal; }
  qc_dc() { cat plan.json; }
  echo '{"name":"rehearsal","volumes":{"qingci_data":{"name":"qc-test-qingci_data"}},"services":{"qingci":{"volumes":[{"type":"volume","target":"/data","source":"qingci_data"}]}}}' >plan.json
  qc_check_plan
  for change in '.name="other"' '.volumes.qingci_data.name="original"' '.services.qingci.volumes[0].type="bind"' '.services.qingci.environment.DATABASE_URL="mysql://other/database"'; do
    jq "$change" plan.json >bad.json
    mv plan.json original.json; mv bad.json plan.json
    if qc_check_plan 2>/dev/null; then echo '未阻止错误的恢复目标' >&2; exit 1; fi
    mv original.json plan.json
  done
)
echo '升级保留测试通过'
