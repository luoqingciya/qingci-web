#!/usr/bin/env bash
# 统一入口。只在此脚本所在的部署目录操作。
set -euo pipefail
umask 077
cd "$(dirname "$0")"
help() {
  cat <<'HELP'
用法  ./qingci.sh [--mode allinone|compose] 命令
  install [--offline]                安装，默认一体化
  upgrade [--offline | vX.Y.Z]       使用当前工具包，或指定在线镜像
  upgrade --bundle 部署包.tar.gz     同目录需有 SHA256SUMS 和镜像包，无需事先解压
  check | status | logs [--upgrade]  业务检查、容器状态、实时日志或运维记录
  backup | list | verify [快照ID]    创建、列出、校验快照
  cleanup [--dry-run]                清理或预览，严格保护回滚点
  drill [快照ID]                     隔离还原演练，默认使用最近的快照
  drill --schedule weekly|off        安装或取消本用户每周演练的 cron 任务
  rollback --yes                     恢复升级前的应用、配置、文件与内置数据库
  restore 快照ID --yes               恢复指定快照。切换会中断连接，原卷保留
  https 证书包 | reindex              一体化证书导入和搜索索引重建
HELP
}
mode=${QINGCI_MODE:-}
if [[ ${1:-} == --mode ]]; then mode=${2:?缺少模式}; shift 2; fi
cmd=${1:-help}
if (($#)); then shift; fi
if [[ $cmd == help || $cmd == -h || $cmd == --help ]]; then help; exit 0; fi
if [[ -z "$mode" ]]; then
  if [[ -f .env && -f .env.allinone ]]; then echo '存在两种配置，请使用 --mode 选择实例' >&2; exit 2; fi
  mode=allinone
  if [[ -f .env ]]; then mode=compose; fi
fi
case "$mode" in
  allinone) env_file=${ENV_FILE:-.env.allinone} ;;
  compose) env_file=.env ;;
  *) help >&2; exit 2 ;;
esac
source ./deploy/compose-files.sh
source ./deploy/upgrade.sh
QC_BUNDLE=''
if [[ $cmd == drill && ${1:-} == --schedule ]]; then
  command -v crontab >/dev/null || { echo '请先安装并启动 cron' >&2; exit 1; }
  [[ $# == 2 && "$PWD" != *[$'\n%']* ]] || exit 2
  file=$(mktemp)
  trap 'rm -f "$file" "$file.err"' EXIT
  if ! LC_ALL=C crontab -l >"$file" 2>"$file.err"; then grep -q 'no crontab' "$file.err" || exit 1; fi
  mark="# qingci-drill-$(printf '%s/%s' "$PWD" "$mode" | sha256sum | cut -c1-16)"
  sed -i "\\|$mark\\$|d" "$file"
  case $2 in
    weekly) printf '20 3 * * 0 %q --mode %s drill %s\n' "$PWD/qingci.sh" "$mode" "$mark" >>"$file" ;;
    off) ;;
    *) exit 2 ;;
  esac
  crontab "$file"
  echo "每周演练计划 $2"
  exit
fi
case $cmd in
  install|upgrade)
    if [[ $# == 1 && $1 == --offline ]]; then
      if [[ $cmd == install ]]; then cmd=init; fi
      exec bash install-offline.sh "$mode" "$cmd"
    fi
    if [[ $cmd == install ]]; then
      [[ $# == 0 ]] || exit 2
      if [[ $mode == allinone ]]; then exec bash allinone-manage.sh init; fi
      exec bash docker-setup.sh --up
    fi
    if [[ ${1:-} == --bundle && $# == 2 ]]; then
      qc_bundle "$2"
      qingci_upgrade "$mode" "$env_file" "$bundle_tag" "$bundle_image"
      exit 0
    fi
    if [[ $# != 0 ]]; then
      [[ $# == 1 ]] && qc_stable "$1" || { help >&2; exit 2; }
      export QINGCI_RELEASE_TAG=$1
    fi
    if [[ "$mode" == allinone ]]; then exec bash allinone-manage.sh upgrade; fi
    exec bash docker-setup.sh --upgrade ;;
  status|logs)
    if [[ $cmd == logs && ${1:-} == --upgrade ]]; then exec tail -n 100 ".backups/$mode/operations.log"; fi
    qingci_compose_files "$mode" "$env_file"
    if [[ $cmd == status ]]; then qc_dc ps; else qc_dc logs --tail 100 -f "$@"; fi ;;
  https|reindex)
    [[ $mode == allinone ]] || { echo '该操作仅适用于一体化实例' >&2; exit 2; }
    exec bash allinone-manage.sh "$cmd" "$@" ;;
  check|backup|cleanup|verify|list|drill|rollback|restore)
    qingci_upgrade "$mode" "$env_file" latest '' "$cmd" "$@" ;;
  *) help >&2; exit 2 ;;
esac
