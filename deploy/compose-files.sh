#!/usr/bin/env bash
# 仅加载 Compose 需要的两个键，不执行 .env 中的任何命令。
qingci_env_value() {
  local file=$1 name=$2 line value=""
  [[ -f "$file" ]] || return 0
  while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ $line =~ ^[[:space:]]*(export[[:space:]]+)?${name}[[:space:]]*=[[:space:]]*(.*)$ ]]; then
      value=${BASH_REMATCH[2]%$'\r'}
      if [[ $value =~ ^\"([^\"]*)\"[[:space:]]*(#.*)?$ || $value =~ ^\'([^\']*)\'[[:space:]]*(#.*)?$ ]]; then
        value=${BASH_REMATCH[1]}
      else
        value=${value%%[[:space:]]#*}
        value=${value%"${value##*[![:space:]]}"}
      fi
    fi
  done < "$file"
  printf '%s' "$value"
}

# 挂载默认关闭。覆盖文件与主配置共用项目名，升级复用现有卷。
qingci_compose_files() {
  local mode=$1 env_file=$2 base overlay file resolved
  local -a files=()
  QC_COMPOSE=()
  QC_SOURCE=${FILE_BROWSER_SOURCE-$(qingci_env_value "$env_file" FILE_BROWSER_SOURCE)}
  if [[ -n "$QC_SOURCE" ]]; then
    resolved=$(realpath -m -- "$QC_SOURCE" 2>/dev/null || printf '%s' "$QC_SOURCE")
    if [[ "$QC_SOURCE" != /* || "$QC_SOURCE" == *[$'\n\r'\']* || "$QC_SOURCE" =~ (^|/)\.\.?(/|$) || "$resolved" =~ ^/+$ ]]; then
      echo 'FILE_BROWSER_SOURCE 需要指定宿主机上的普通目录绝对路径，不能挂载根目录。' >&2
      return 1
    fi
    # 让 Compose 按经校验的字面路径挂载，避免 .env 二次插值。
    export FILE_BROWSER_SOURCE="$QC_SOURCE"
  fi
  base=${COMPOSE_FILE:-$(qingci_env_value "$env_file" COMPOSE_FILE)}
  if [[ "$mode" == allinone ]]; then
    base=${base:-docker-compose.allinone.yml}
    overlay=docker-compose.files.yml
  else
    overlay=docker-compose.files-api.yml
    if [[ -z "$base" ]]; then
      base=docker-compose.yml
      for file in docker-compose.override.yml docker-compose.override.yaml; do
        if [[ -f "$file" ]]; then base+=":$file"; break; fi
      done
    fi
    if [[ -f docker-compose.qingci-network.yml && ":$base:" != *:docker-compose.qingci-network.yml:* ]]; then
      base+=:docker-compose.qingci-network.yml
    fi
  fi
  IFS=: read -ra files <<< "$base"
  for file in "${files[@]}"; do
    [[ "${file##*/}" == "$overlay" ]] || QC_COMPOSE+=(-f "$file")
  done
  if [[ -n "$QC_SOURCE" ]]; then
    QC_COMPOSE+=(-f "$overlay")
  fi
  local recovery="docker-compose.qingci-restore-$mode.yml"
  if [[ -f "$recovery" && ":$base:" != *":$recovery:"* ]]; then
    QC_COMPOSE+=(-f "$recovery")
  fi
}
