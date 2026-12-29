#!/usr/bin/env bash
# ==============================================================================
# qingci-web 交互式 Docker 部署配置向导
#
# 功能：
#   1. 交互式引导填写根目录唯一配置 `.env`（支持已有配置复用与安全备份）
#   2. 可视化选择 Docker 独立网络或接入宿主机已有外部网络（自动生成 docker-compose.override.yml）
#   3. 自动对 MySQL 密码做 URL 百分号转义、生成强随机 SECRET_KEY / FERNET_KEY / SETUP_TOKEN
#   4. 按需自动配置 COMPOSE_PROFILES（内嵌 MySQL / Meilisearch）
#   5. 已安装站点运行 ./docker-setup.sh --upgrade，复用原配置并在验证后清理旧版本
# ==============================================================================
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

ENV_FILE="$SCRIPT_DIR/.env"
OVERRIDE_FILE="$SCRIPT_DIR/docker-compose.override.yml"
source ./deploy/compose-files.sh
release_tag=v1.3.22
if [[ -s VERSION ]]; then read -r release_tag < VERSION; fi
if [[ "${1:-}" == --upgrade ]]; then
  source ./deploy/upgrade.sh
  qingci_upgrade compose .env "${QINGCI_RELEASE_TAG:-$release_tag}"
  exit 0
fi
# 不覆盖用户自建的网络或服务配置。
if [[ -n "${COMPOSE_FILE:-$(qingci_env_value "$ENV_FILE" COMPOSE_FILE)}" || -f docker-compose.override.yaml ]] ||
    { [[ -f "$OVERRIDE_FILE" ]] && ! grep -q '^# 由 docker-setup.sh 自动生成' "$OVERRIDE_FILE"; }; then
  OVERRIDE_FILE="$SCRIPT_DIR/docker-compose.qingci-network.yml"
fi
qingci_compose_files compose "$ENV_FILE"

# ---------------- 工具函数 ----------------

info()  { printf '\033[36m[INFO]\033[0m %s\n' "$*"; }
ok()    { printf '\033[32m[ OK ]\033[0m %s\n' "$*"; }
warn()  { printf '\033[33m[WARN]\033[0m %s\n' "$*"; }
err()   { printf '\033[31m[ERR ]\033[0m %s\n' "$*" >&2; }

trim() {
  local s="$1"
  s="${s#"${s%%[![:space:]]*}"}"
  s="${s%"${s##*[![:space:]]}"}"
  printf '%s' "$s"
}

has_cmd() {
  command -v "$1" >/dev/null 2>&1
}

gen_urlsafe_secret() {
  head -c "${1:-36}" /dev/urandom | base64 | tr -d '\n=' | tr '+/' '-_'
}

gen_fernet_key() {
  # Fernet 的 URL-safe Base64 必须保留尾部填充符。
  head -c 32 /dev/urandom | base64 | tr -d '\n' | tr '+/' '-_'
}

gen_alnum_secret() {
  local len="${1:-20}" out=""
  while (( ${#out} < len )); do
    out+="$(head -c "$len" /dev/urandom | base64 | LC_ALL=C tr -dc 'A-Za-z0-9')"
  done
  printf '%s' "${out:0:len}"
}

urlencode() {
  local raw="$1" i ch hex out="" LC_ALL=C
  for ((i=0; i<${#raw}; i++)); do
    ch="${raw:i:1}"
    case "$ch" in
      [a-zA-Z0-9._~-]) out+="$ch" ;;
      *) printf -v hex '%%%02X' "'$ch"; out+="$hex" ;;
    esac
  done
  printf '%s' "$out"
}

urldecode() {
  local text="$1" hex ch LC_ALL=C
  while [[ "$text" =~ ^([^%]*)%([[:xdigit:]]{2})(.*)$ ]]; do
    printf '%s' "${BASH_REMATCH[1]}"
    hex="${BASH_REMATCH[2]}"
    text="${BASH_REMATCH[3]}"
    # 避免 NUL 或行分隔符在 mapfile 输出中破坏字段边界。
    case "${hex,,}" in
      00|0a|0d) printf '%%%s' "$hex" ;;
      *) printf -v ch '%b' "\\x$hex"; printf '%s' "$ch" ;;
    esac
  done
  printf '%s' "$text"
}

# 安全读取已有 .env 的键值（不直接 source，避免意外执行内容）
declare -A OLD_ENV=()
load_existing_env() {
  [[ -f "$ENV_FILE" ]] || return 0
  local line key val
  while IFS= read -r line || [[ -n "$line" ]]; do
    line="${line%$'\r'}"
    [[ -z "$(trim "$line")" ]] && continue
    [[ "$(trim "$line")" == \#* ]] && continue
    [[ "$line" == *"="* ]] || continue
    key="$(trim "${line%%=*}")"
    val="${line#*=}"
    # 剥离成对双引号或单引号
    if [[ "$val" =~ ^\"(.*)\"$ ]]; then
      val="${BASH_REMATCH[1]}"
    elif [[ "$val" =~ ^\'(.*)\'$ ]]; then
      val="${BASH_REMATCH[1]}"
    fi
    [[ -n "$key" ]] && OLD_ENV["$key"]="$val"
  done < "$ENV_FILE"
}

old_val() {
  local key="$1" default="${2:-}"
  if [[ -n "${OLD_ENV[$key]+x}" && -n "${OLD_ENV[$key]}" ]]; then
    printf '%s' "${OLD_ENV[$key]}"
  else
    printf '%s' "$default"
  fi
}

# prompt_input <var_name> <提示语> [默认值] [allow_empty:0/1] [mask_default:0/1]
prompt_input() {
  local __var="$1" __label="$2" __default="${3:-}" __allow_empty="${4:-0}" __mask="${5:-0}"
  local __reply="" __shown=""
  if [[ -n "$__default" ]]; then
    if [[ "$__mask" == "1" ]]; then
      __shown="***已设置***"
    else
      __shown="$__default"
    fi
  fi
  while true; do
    if [[ -n "$__shown" ]]; then
      printf '%s [%s]: ' "$__label" "$__shown"
    else
      printf '%s: ' "$__label"
    fi
    if [[ "$__mask" == 1 && -t 0 ]]; then
      IFS= read -rs __reply || { err "输入中断，已取消配置。"; exit 1; }
      printf '\n'
    else
      IFS= read -r __reply || { err "输入中断，已取消配置。"; exit 1; }
    fi
    __reply="$(trim "$__reply")"
    if [[ -z "$__reply" ]]; then
      if [[ -n "$__default" ]]; then
        __reply="$__default"
        break
      elif [[ "$__allow_empty" == "1" ]]; then
        __reply=""
        break
      else
        warn "该项为必填项，请重新输入。"
      fi
    else
      break
    fi
  done
  printf -v "$__var" '%s' "$__reply"
}

# prompt_yn <var_name> <提示语> <default:y|n>
prompt_yn() {
  local __var="$1" __label="$2" __default="${3:-n}"
  local __hint="[y/N]" __reply=""
  [[ "$__default" == "y" ]] && __hint="[Y/n]"
  while true; do
    printf '%s %s: ' "$__label" "$__hint"
    IFS= read -r __reply || { err "输入中断，已取消配置。"; exit 1; }
    __reply="$(trim "$__reply")"
    if [[ -z "$__reply" ]]; then
      __reply="$__default"
    fi
    case "${__reply,,}" in
      y|yes) printf -v "$__var" '%s' "y"; return 0 ;;
      n|no)  printf -v "$__var" '%s' "n"; return 0 ;;
      *) warn "请输入 y 或 n。" ;;
    esac
  done
}

parse_existing_db_url() {
  local url="$1" auth host db port user="" pass=""
  # 旧版 mysql+驱动名 URL 与原生 mysql:// 均可复用。
  [[ "$url" =~ ^mysql(\+[a-zA-Z0-9_]+)?://([^/?#]+)(/[^?#]*)? ]] || return 0
  auth="${BASH_REMATCH[2]}"
  db="${BASH_REMATCH[3]:-}"
  db="${db#/}"
  if [[ "$auth" == *@* ]]; then
    user="${auth%@*}"
    auth="${auth##*@}"
    if [[ "$user" == *:* ]]; then pass="${user#*:}"; user="${user%%:*}"; fi
  fi
  [[ "$auth" =~ ^(\[[^]]+\]|[^:]+)(:([0-9]+))?$ ]] || return 0
  host="${BASH_REMATCH[1]}"
  port="${BASH_REMATCH[3]:-3306}"
  printf '%s\n' "$host" "$port" "$(urldecode "${db:-qingci_web}")" "$(urldecode "$user")" "$(urldecode "$pass")"
}

strip_url_scheme() {
  local s="$1"
  s="${s#https://}"
  s="${s#http://}"
  s="${s%%/*}"
  printf '%s' "$s"
}

detect_override_external_net() {
  [[ -f "$OVERRIDE_FILE" ]] || return 0
  awk '
    /^  external_net:/ { in_ext=1; next }
    in_ext && /^    name:/ {
      sub(/^    name:[[:space:]]*/, "", $0)
      gsub(/["'\''[:space:]]/, "", $0)
      print $0
      exit
    }
    in_ext && /^[^ ]/ { exit }
  ' "$OVERRIDE_FILE"
}

# ---------------- 启动与已有配置检测 ----------------

printf '\n\033[1;36m=== qingci-web 交互式 Docker 部署配置向导 ===\033[0m\n\n'

IS_RERUN="0"
if [[ -f "$ENV_FILE" ]]; then
  IS_RERUN="1"
  load_existing_env
  info "检测到已有 .env，将以现有配置作为默认值（按回车保留原值），保存前会自动备份。"
fi

EXISTING_EXT_NET="$(detect_override_external_net || true)"

# ---------------- 第 1 步：镜像标签与端口 ----------------

printf '\n\033[1m[1/5] 镜像版本与监听端口\033[0m\n'

LOCAL_TAGS=()
if has_cmd docker && docker info >/dev/null 2>&1; then
  mapfile -t LOCAL_TAGS < <(docker images --format '{{.Repository}}:{{.Tag}}' 2>/dev/null | grep -E 'qingci-web-(api|web):' | sed 's/.*://' | awk '!seen[$0]++' || true)
fi
if [[ "${#LOCAL_TAGS[@]}" -gt 0 ]]; then
  info "检测到本机已导入的镜像标签：${LOCAL_TAGS[*]}"
fi

DEFAULT_TAG="${QINGCI_RELEASE_TAG:-$(old_val IMAGE_TAG "$release_tag")}"
if [[ "${QINGCI_OFFLINE:-0}" = 1 ]]; then
  IMAGE_TAG="$DEFAULT_TAG"
else
  prompt_input IMAGE_TAG "镜像标签 IMAGE_TAG（须与 GHCR 拉取或 docker load 标签一致）" "$DEFAULT_TAG"
fi
prompt_input HTTP_BIND "Nginx 监听地址 HTTP_BIND（外层有宿主机 HTTPS 反代时保持 127.0.0.1:8080）" "$(old_val HTTP_BIND "127.0.0.1:8080")"

# ---------------- 第 2 步：Docker 网络 ----------------

printf '\n\033[1m[2/5] Docker 网络配置\033[0m\n'
echo "  1) 仅使用独立桥接网络（默认 qingci-net，适合独立部署或使用 Compose 内嵌 MySQL）"
echo "  2) 同时接入宿主机已有外部网络（如 1panel-network，方便直接按容器名互访已有 MySQL / 反代）"

NET_CHOICE_DEFAULT="1"
[[ -n "$EXISTING_EXT_NET" ]] && NET_CHOICE_DEFAULT="2"

HOST_NETS=()
if has_cmd docker && docker info >/dev/null 2>&1; then
  mapfile -t HOST_NETS < <(docker network ls --format '{{.Name}}' 2>/dev/null | grep -Ev '^(bridge|host|none)$' || true)
fi

while true; do
  prompt_input NET_CHOICE "请选择网络模式 (1 或 2)" "$NET_CHOICE_DEFAULT"
  case "$NET_CHOICE" in
    1|2) break ;;
    *) warn "请输入 1 或 2。" ;;
  esac
done

prompt_input DOCKER_NETWORK "内部桥接网络名 DOCKER_NETWORK" "$(old_val DOCKER_NETWORK "qingci-net")"

EXTERNAL_NETWORK=""
if [[ "$NET_CHOICE" == "2" ]]; then
  if [[ "${#HOST_NETS[@]}" -gt 0 ]]; then
    echo "检测到以下宿主机 Docker 网络："
    for idx in "${!HOST_NETS[@]}"; do
      printf '  [%d] %s\n' "$((idx + 1))" "${HOST_NETS[$idx]}"
    done
    EXT_DEFAULT="${EXISTING_EXT_NET:-${HOST_NETS[0]}}"
    prompt_input EXT_INPUT "请输入上方序号，或直接输入外部网络名" "$EXT_DEFAULT"
    if [[ "$EXT_INPUT" =~ ^[0-9]+$ ]] && (( EXT_INPUT >= 1 && EXT_INPUT <= ${#HOST_NETS[@]} )); then
      EXTERNAL_NETWORK="${HOST_NETS[$((EXT_INPUT - 1))]}"
    else
      EXTERNAL_NETWORK="$EXT_INPUT"
    fi
  else
    EXT_DEFAULT="${EXISTING_EXT_NET:-1panel-network}"
    prompt_input EXTERNAL_NETWORK "请输入要接入的外部 Docker 网络名（例如 1panel-network）" "$EXT_DEFAULT"
  fi
  ok "将生成 ${OVERRIDE_FILE##*/}，使 api/web 接入外部网络: $EXTERNAL_NETWORK"
fi

# ---------------- 第 3 步：数据库配置 ----------------

printf '\n\033[1m[3/5] 数据库配置（MySQL 8.0+）\033[0m\n'
echo "  1) 使用 Compose 内嵌 MySQL 8.4（自动启用 db profile，适合全新部署）"
echo "  2) 连接宿主机 / 外部已有 MySQL（如 1Panel MySQL 容器或外部 RDS）"

OLD_PROFILES="$(old_val COMPOSE_PROFILES "")"
OLD_DB_URL="$(old_val DATABASE_URL "")"
DB_MODE_DEFAULT="1"
if [[ ",$OLD_PROFILES," == *",db,"* ]]; then
  DB_MODE_DEFAULT="1"
elif [[ -n "$OLD_DB_URL" && "$OLD_DB_URL" != *"@mysql:"* ]]; then
  DB_MODE_DEFAULT="2"
fi

while true; do
  prompt_input DB_MODE "请选择数据库方案 (1 或 2)" "$DB_MODE_DEFAULT"
  case "$DB_MODE" in
    1|2) break ;;
    *) warn "请输入 1 或 2。" ;;
  esac
done

PROFILES_LIST=()
MYSQL_DATABASE="$(old_val MYSQL_DATABASE "qingci_web")"
MYSQL_USER="$(old_val MYSQL_USER "qingci_web")"
MYSQL_PASSWORD="$(old_val MYSQL_PASSWORD "")"
MYSQL_ROOT_PASSWORD="$(old_val MYSQL_ROOT_PASSWORD "")"

if [[ "$DB_MODE" == "1" ]]; then
  PROFILES_LIST+=("db")
  prompt_input MYSQL_DATABASE "内嵌 MySQL 数据库名" "$MYSQL_DATABASE"
  prompt_input MYSQL_USER "内嵌 MySQL 用户名" "$MYSQL_USER"
  if [[ -n "$MYSQL_PASSWORD" ]]; then
    prompt_input MYSQL_PASSWORD "内嵌 MySQL 用户密码（回车保留原密码）" "$MYSQL_PASSWORD" 0 1
  else
    AUTO_DB_PASS="$(gen_alnum_secret 20)"
    prompt_input MYSQL_PASSWORD "内嵌 MySQL 用户密码（回车自动生成强密码）" "$AUTO_DB_PASS" 0 1
  fi
  if [[ -n "$MYSQL_ROOT_PASSWORD" ]]; then
    prompt_input MYSQL_ROOT_PASSWORD "内嵌 MySQL root 密码（回车保留原密码）" "$MYSQL_ROOT_PASSWORD" 0 1
  else
    AUTO_ROOT_PASS="$(gen_alnum_secret 22)"
    prompt_input MYSQL_ROOT_PASSWORD "内嵌 MySQL root 密码（回车自动生成强密码）" "$AUTO_ROOT_PASS" 0 1
  fi
  ENC_USER="$(urlencode "$MYSQL_USER")"
  ENC_PASS="$(urlencode "$MYSQL_PASSWORD")"
  DATABASE_URL="mysql://${ENC_USER}:${ENC_PASS}@mysql:3306/$(urlencode "$MYSQL_DATABASE")"
else
  PARSED_DB=()
  if [[ -n "$OLD_DB_URL" ]]; then
    mapfile -t PARSED_DB < <(parse_existing_db_url "$OLD_DB_URL")
  fi
  DEF_HOST="${PARSED_DB[0]:-}"
  DEF_PORT="${PARSED_DB[1]:-3306}"
  DEF_NAME="${PARSED_DB[2]:-qingci_web}"
  DEF_USER="${PARSED_DB[3]:-qingci_web}"
  DEF_PASS="${PARSED_DB[4]:-}"

  if [[ -n "$EXTERNAL_NETWORK" ]]; then
    info "提示：已接入外部网络 ${EXTERNAL_NETWORK}，主机位可直接填 MySQL 容器名（如 1Panel-mysql-xxxx），禁止填 127.0.0.1。"
  else
    info "提示：主机位请填容器外可连通的 MySQL IP/域名，容器内 127.0.0.1 指向 api 自身。"
  fi

  while true; do
    prompt_input DB_HOST "MySQL 主机名或 IP" "$DEF_HOST"
    if [[ "$DB_HOST" == "127.0.0.1" || "$DB_HOST" == "localhost" ]]; then
      warn "容器内 127.0.0.1/localhost 指向 api 容器自身！请改为 MySQL 容器名或宿主机内网 IP。"
      prompt_yn FORCE_HOST "仍确认使用 $DB_HOST 吗？" "n"
      [[ "$FORCE_HOST" == "y" ]] && break
    else
      break
    fi
  done
  prompt_input DB_PORT "MySQL 端口" "$DEF_PORT"
  prompt_input DB_NAME "MySQL 数据库名" "$DEF_NAME"
  prompt_input DB_USER "MySQL 用户名" "$DEF_USER"
  prompt_input DB_PASS "MySQL 密码（明文输入，脚本会自动做 URL 百分号转义）" "$DEF_PASS" 0 1

  ENC_USER="$(urlencode "$DB_USER")"
  ENC_PASS="$(urlencode "$DB_PASS")"
  [[ "$DB_HOST" != *:* || "$DB_HOST" == \[*\] ]] || DB_HOST="[$DB_HOST]"
  DATABASE_URL="mysql://${ENC_USER}:${ENC_PASS}@${DB_HOST}:${DB_PORT}/$(urlencode "$DB_NAME")"
fi

# ---------------- 第 4 步：域名与安全密钥 ----------------

printf '\n\033[1m[4/5] 域名与安全密钥\033[0m\n'

OLD_SITE_DOMAIN="$(old_val SITE_DOMAIN "")"
prompt_input RAW_DOMAIN "请输入主站域名（如 www.example.com 或 example.com，不带 https://）" "$OLD_SITE_DOMAIN"
RAW_DOMAIN="$(strip_url_scheme "$RAW_DOMAIN")"
ROOT_DOMAIN="${RAW_DOMAIN#www.}"

if [[ "$RAW_DOMAIN" == localhost* ]]; then
  SITE_DOMAIN="$RAW_DOMAIN"
  DEFAULT_RP_ID="localhost"
  DEFAULT_RP_ORIGIN="http://${RAW_DOMAIN}"
else
  if [[ "$RAW_DOMAIN" == *.* && "$RAW_DOMAIN" == "$ROOT_DOMAIN" ]]; then
    # 用户输入根域 example.com -> SITE_DOMAIN 默认 www.example.com，或留根域亦可
    SITE_DOMAIN_DEF="$RAW_DOMAIN"
  else
    SITE_DOMAIN_DEF="$RAW_DOMAIN"
  fi
  SITE_DOMAIN="$SITE_DOMAIN_DEF"
  DEFAULT_RP_ID="admin.${ROOT_DOMAIN}"
  DEFAULT_RP_ORIGIN="https://admin.${ROOT_DOMAIN}"
fi

prompt_input SITE_DOMAIN "站点主域名 SITE_DOMAIN（用于 Sitemap / RSS / 分享链接）" "$SITE_DOMAIN"
SITE_DOMAIN="$(strip_url_scheme "$SITE_DOMAIN")"
prompt_input RP_ID "Passkey 绑定域名 RP_ID（仅域名，通常为 admin.<根域>）" "$(old_val RP_ID "$DEFAULT_RP_ID")"
RP_ID="$(strip_url_scheme "$RP_ID")"
prompt_input RP_ORIGIN "Passkey Origin（完整协议+域名，无结尾 /）" "$(old_val RP_ORIGIN "$DEFAULT_RP_ORIGIN")"
RP_ORIGIN="${RP_ORIGIN%/}"

OLD_SECRET="$(old_val SECRET_KEY "")"
OLD_FERNET="$(old_val FERNET_KEY "")"
if [[ -n "$OLD_SECRET" && -n "$OLD_FERNET" ]]; then
  prompt_yn KEEP_KEYS "保留现有 SECRET_KEY 与 FERNET_KEY（变更 FERNET_KEY 会失效已绑定 TOTP）？" "y"
  if [[ "$KEEP_KEYS" == "y" ]]; then
    SECRET_KEY="$OLD_SECRET"
    FERNET_KEY="$OLD_FERNET"
  else
    SECRET_KEY="$(gen_urlsafe_secret 48)"
    FERNET_KEY="$(gen_fernet_key)"
  fi
else
  SECRET_KEY="$(gen_urlsafe_secret 48)"
  FERNET_KEY="$(gen_fernet_key)"
  ok "已自动生成强随机 SECRET_KEY 与 FERNET_KEY。"
fi

OLD_SETUP="$(old_val SETUP_TOKEN "")"
if [[ -n "$OLD_SETUP" ]]; then
  prompt_input SETUP_TOKEN "初始化引导口令 SETUP_TOKEN（若已完成 /setup 请填 - 清空）" "$OLD_SETUP" 1 1
  [[ "$SETUP_TOKEN" == "-" ]] && SETUP_TOKEN=""
elif [[ "$IS_RERUN" == "1" ]]; then
  prompt_yn WANT_SETUP "是否重新启用 SETUP_TOKEN（已完成初始化一般选 N）？" "n"
  if [[ "$WANT_SETUP" == "y" ]]; then
    SETUP_TOKEN="$(gen_urlsafe_secret 24)"
  else
    SETUP_TOKEN=""
  fi
else
  prompt_yn WANT_SETUP "是否设置首次初始化口令 SETUP_TOKEN（强烈建议开启防抢注）？" "y"
  if [[ "$WANT_SETUP" == "y" ]]; then
    AUTO_SETUP="$(gen_urlsafe_secret 24)"
    prompt_input SETUP_TOKEN "初始化引导口令 SETUP_TOKEN" "$AUTO_SETUP" 0 1
  else
    SETUP_TOKEN=""
  fi
fi

# ---------------- 第 5 步：可选功能 ----------------

printf '\n\033[1m[5/5] 可选扩展服务（新安装默认开启内嵌全文搜索）\033[0m\n'

# Meilisearch
MEILI_DEF="y"
[[ "$(old_val MEILI_ENABLED "true")" == "false" ]] && MEILI_DEF="n"
prompt_yn ENABLE_MEILI "是否启用 Meilisearch 全文搜索？" "$MEILI_DEF"

MEILI_URL="$(old_val MEILI_URL "http://meilisearch:7700")"
MEILI_MASTER_KEY="$(old_val MEILI_MASTER_KEY "")"
SEARCH_INDEX_SHARES="$(old_val SEARCH_INDEX_SHARES "false")"
if [[ "$ENABLE_MEILI" == "y" ]]; then
  MEILI_ENABLED="true"
  echo "  1) 使用 Compose 内嵌 Meilisearch（自动启用 search profile）"
  echo "  2) 连接外部 Meilisearch 实例"
  MEILI_LOC_DEF="1"
  [[ "$MEILI_URL" != "http://meilisearch:7700" ]] && MEILI_LOC_DEF="2"
  prompt_input MEILI_LOC "选择 Meilisearch 部署方式 (1 或 2)" "$MEILI_LOC_DEF"
  if [[ "$MEILI_LOC" == "1" ]]; then
    PROFILES_LIST+=("search")
    MEILI_URL="http://meilisearch:7700"
  else
    prompt_input MEILI_URL "外部 Meilisearch URL" "$MEILI_URL"
  fi
  if [[ "$MEILI_LOC" = 1 && -z "$MEILI_MASTER_KEY" ]]; then
    MEILI_MASTER_KEY="$(gen_urlsafe_secret 32)"
  fi
  prompt_input MEILI_MASTER_KEY "MEILI_MASTER_KEY" "$MEILI_MASTER_KEY" 0 1
else
  MEILI_ENABLED="false"
fi

# AI
AI_DEF="n"
[[ "$(old_val AI_ENABLED "false")" == "true" ]] && AI_DEF="y"
prompt_yn ENABLE_AI "是否启用 AI 辅助（OpenAI 兼容接口）？" "$AI_DEF"
AI_BASE_URL="$(old_val AI_BASE_URL "")"
AI_API_KEY="$(old_val AI_API_KEY "")"
AI_MODEL="$(old_val AI_MODEL "")"
if [[ "$ENABLE_AI" == "y" ]]; then
  AI_ENABLED="true"
  prompt_input AI_BASE_URL "AI_BASE_URL（如 https://api.openai.com/v1）" "$AI_BASE_URL"
  prompt_input AI_API_KEY "AI_API_KEY" "$AI_API_KEY" 0 1
  prompt_input AI_MODEL "AI_MODEL（如 gpt-4o-mini）" "$AI_MODEL"
else
  AI_ENABLED="false"
fi

# SMTP
SMTP_DEF="n"
[[ -n "$(old_val SMTP_HOST "")" ]] && SMTP_DEF="y"
prompt_yn ENABLE_SMTP "是否启用 SMTP 邮件通知？" "$SMTP_DEF"
SMTP_HOST="$(old_val SMTP_HOST "")"
SMTP_PORT="$(old_val SMTP_PORT "465")"
SMTP_USER="$(old_val SMTP_USER "")"
SMTP_PASSWORD="$(old_val SMTP_PASSWORD "")"
SMTP_FROM="$(old_val SMTP_FROM "")"
NOTIFY_EMAIL="$(old_val NOTIFY_EMAIL "")"
NOTIFY_EXAM_SUBMIT="$(old_val NOTIFY_EXAM_SUBMIT "false")"
if [[ "$ENABLE_SMTP" == "y" ]]; then
  prompt_input SMTP_HOST "SMTP_HOST（如 smtp.qq.com）" "$SMTP_HOST"
  prompt_input SMTP_PORT "SMTP_PORT" "$SMTP_PORT"
  prompt_input SMTP_USER "SMTP_USER（邮箱账号）" "$SMTP_USER"
  prompt_input SMTP_PASSWORD "SMTP_PASSWORD（授权码）" "$SMTP_PASSWORD" 0 1
  prompt_input NOTIFY_EMAIL "NOTIFY_EMAIL（站长收件邮箱）" "$NOTIFY_EMAIL"
else
  SMTP_HOST=""
  SMTP_USER=""
  SMTP_PASSWORD=""
  SMTP_FROM=""
  NOTIFY_EMAIL=""
fi

COMPOSE_PROFILES="$(IFS=,; echo "${PROFILES_LIST[*]}")"

# 保留其他未改写的高级项
APP_ENV="$(old_val APP_ENV "production")"
APP_NAME="$(old_val APP_NAME "qingci-web")"
RP_NAME="$(old_val RP_NAME "qingci-web")"
TOTP_ISSUER="$(old_val TOTP_ISSUER "qingci-web")"
SITE_URL="$(old_val SITE_URL "")"
CORS_ORIGINS="$(old_val CORS_ORIGINS "")"
RUST_LOG="$(old_val RUST_LOG "qingci_gateway=info")"
LOG_TIMEZONE="$(old_val LOG_TIMEZONE "Asia/Shanghai")"
EXPOSE_ERROR_DETAIL="$(old_val EXPOSE_ERROR_DETAIL "")"
SESSION_EXPIRE_DAYS="$(old_val SESSION_EXPIRE_DAYS "7")"
SESSION_MAX_AGE_DAYS="$(old_val SESSION_MAX_AGE_DAYS "30")"
UPLOAD_MAX_SIZE_MB="$(old_val UPLOAD_MAX_SIZE_MB "12")"
IMAGE_MAX_EDGE="$(old_val IMAGE_MAX_EDGE "1920")"
IMAGE_QUALITY="$(old_val IMAGE_QUALITY "80")"
SNAPSHOT_RETAIN_DAYS="$(old_val SNAPSHOT_RETAIN_DAYS "30")"
IP2REGION_XDB="$(old_val IP2REGION_XDB "./data/ip2region_v4.xdb")"
QINGCI_IPV6="$(old_val QINGCI_IPV6 "${QINGCI_IPV6:-false}")"
TRUSTED_PROXY_CIDRS="$(old_val TRUSTED_PROXY_CIDRS "${TRUSTED_PROXY_CIDRS:-}")"
MYSQL_BUFFER_POOL_SIZE="$(old_val MYSQL_BUFFER_POOL_SIZE "128M")"
MYSQL_PERFORMANCE_SCHEMA="$(old_val MYSQL_PERFORMANCE_SCHEMA "OFF")"
MALLOC_ARENA_MAX="$(old_val MALLOC_ARENA_MAX "2")"
RUN_MIGRATIONS="$(old_val RUN_MIGRATIONS "true")"
FORWARDED_ALLOW_IPS="$(old_val FORWARDED_ALLOW_IPS "*")"
MEILI_TIMEOUT="$(old_val MEILI_TIMEOUT "5")"
MEILI_MAX_INDEXING_MEMORY="$(old_val MEILI_MAX_INDEXING_MEMORY "128MiB")"
MEILI_MAX_INDEXING_THREADS="$(old_val MEILI_MAX_INDEXING_THREADS "1")"
AI_TIMEOUT="$(old_val AI_TIMEOUT "30")"

# ---------------- 写入配置与目录 ----------------

if [[ -f "$ENV_FILE" ]]; then
  BACKUP_FILE="$SCRIPT_DIR/.env.bak.$(date +%Y%m%d_%H%M%S)"
  cp "$ENV_FILE" "$BACKUP_FILE"
  chmod 600 "$BACKUP_FILE"
  info "已备份旧配置至: $BACKUP_FILE"
fi

umask 077
next_env=$(mktemp "$SCRIPT_DIR/.env.tmp.XXXXXXXX")
trap 'rm -f -- "$next_env"' EXIT
cat > "$next_env" <<EOF
# 由 docker-setup.sh 生成（$(date '+%Y-%m-%d %H:%M:%S')），可随时重新运行 ./docker-setup.sh 调整

# 一、核心配置
IMAGE_TAG=${IMAGE_TAG}
DATABASE_URL=${DATABASE_URL}
SECRET_KEY=${SECRET_KEY}
FERNET_KEY=${FERNET_KEY}
SITE_DOMAIN=${SITE_DOMAIN}
FILE_BROWSER_SOURCE='${QC_SOURCE}'
RP_ID=${RP_ID}
RP_ORIGIN=${RP_ORIGIN}
SETUP_TOKEN=${SETUP_TOKEN}

# 二、Docker 网络、监听与内嵌数据库
HTTP_BIND=${HTTP_BIND}
QINGCI_IPV6=${QINGCI_IPV6}
TRUSTED_PROXY_CIDRS=${TRUSTED_PROXY_CIDRS}
DOCKER_NETWORK=${DOCKER_NETWORK}
COMPOSE_PROFILES=${COMPOSE_PROFILES}
MYSQL_BUFFER_POOL_SIZE=${MYSQL_BUFFER_POOL_SIZE}
MYSQL_PERFORMANCE_SCHEMA=${MYSQL_PERFORMANCE_SCHEMA}
MALLOC_ARENA_MAX=${MALLOC_ARENA_MAX}
RUN_MIGRATIONS=${RUN_MIGRATIONS}
FORWARDED_ALLOW_IPS=${FORWARDED_ALLOW_IPS}
MYSQL_DATABASE=${MYSQL_DATABASE}
MYSQL_USER=${MYSQL_USER}
MYSQL_PASSWORD=${MYSQL_PASSWORD}
MYSQL_ROOT_PASSWORD=${MYSQL_ROOT_PASSWORD}

# 三、可选扩展功能
MEILI_ENABLED=${MEILI_ENABLED}
MEILI_URL=${MEILI_URL}
MEILI_MASTER_KEY=${MEILI_MASTER_KEY}
MEILI_TIMEOUT=${MEILI_TIMEOUT}
MEILI_MAX_INDEXING_MEMORY=${MEILI_MAX_INDEXING_MEMORY}
MEILI_MAX_INDEXING_THREADS=${MEILI_MAX_INDEXING_THREADS}
SEARCH_INDEX_SHARES=${SEARCH_INDEX_SHARES}

AI_ENABLED=${AI_ENABLED}
AI_BASE_URL=${AI_BASE_URL}
AI_API_KEY=${AI_API_KEY}
AI_MODEL=${AI_MODEL}
AI_TIMEOUT=${AI_TIMEOUT}

SMTP_HOST=${SMTP_HOST}
SMTP_PORT=${SMTP_PORT}
SMTP_USER=${SMTP_USER}
SMTP_PASSWORD=${SMTP_PASSWORD}
SMTP_FROM=${SMTP_FROM}
NOTIFY_EMAIL=${NOTIFY_EMAIL}
NOTIFY_EXAM_SUBMIT=${NOTIFY_EXAM_SUBMIT}

# 四、高级参数
APP_ENV=${APP_ENV}
APP_NAME=${APP_NAME}
RP_NAME=${RP_NAME}
TOTP_ISSUER=${TOTP_ISSUER}
SITE_URL=${SITE_URL}
CORS_ORIGINS=${CORS_ORIGINS}
RUST_LOG=${RUST_LOG}
LOG_TIMEZONE=${LOG_TIMEZONE}
EXPOSE_ERROR_DETAIL=${EXPOSE_ERROR_DETAIL}
SESSION_EXPIRE_DAYS=${SESSION_EXPIRE_DAYS}
SESSION_MAX_AGE_DAYS=${SESSION_MAX_AGE_DAYS}
UPLOAD_MAX_SIZE_MB=${UPLOAD_MAX_SIZE_MB}
IMAGE_MAX_EDGE=${IMAGE_MAX_EDGE}
IMAGE_QUALITY=${IMAGE_QUALITY}
SNAPSHOT_RETAIN_DAYS=${SNAPSHOT_RETAIN_DAYS}
IP2REGION_XDB=${IP2REGION_XDB}
EOF
if [[ -f "$ENV_FILE" ]]; then
  awk '/^[[:space:]]*(export[[:space:]]+)?COMPOSE_FILE[[:space:]]*=/' "$ENV_FILE" >> "$next_env"
fi
chmod 600 "$next_env"
mv "$next_env" "$ENV_FILE"
trap - EXIT

if [[ -n "$EXTERNAL_NETWORK" ]]; then
  cat > "$OVERRIDE_FILE" <<EOF
# 由 docker-setup.sh 自动生成：将 api 与 web 接入宿主机已有外部 Docker 网络
services:
  api:
    networks:
      qingci_net: {}
      external_net:
        aliases:
          - qingci-api
  web:
    networks:
      qingci_net: {}
      external_net:
        aliases:
          - qingci-web

networks:
  external_net:
    name: ${EXTERNAL_NETWORK}
    external: true
EOF
  chmod 644 "$OVERRIDE_FILE"
elif [[ -f "$OVERRIDE_FILE" ]] && grep -q '^# 由 docker-setup.sh 自动生成' "$OVERRIDE_FILE"; then
  rm -f "$OVERRIDE_FILE"
  info "已移除不再需要的 ${OVERRIDE_FILE##*/}"
fi

mkdir -p "$SCRIPT_DIR/backend/data"
qingci_compose_files compose "$ENV_FILE"
printf -v compose_cmd 'docker compose'
for flag in "${QC_COMPOSE[@]}"; do printf -v compose_cmd '%s %q' "$compose_cmd" "$flag"; done

if has_cmd docker && docker info >/dev/null 2>&1 && docker compose version >/dev/null 2>&1; then
  if docker compose "${QC_COMPOSE[@]}" config -q; then
    ok "docker compose 配置校验通过！"
  else
    warn "docker compose config 校验未通过，请检查上方输出与网络名称是否存在。"
  fi
fi

# ---------------- 完成摘要 ----------------

printf '\n\033[1;32m=== 配置生成完成 ===\033[0m\n'
echo "  配置文件:   $ENV_FILE (权限 600)"
if [[ -n "$EXTERNAL_NETWORK" ]]; then
  echo "  网络覆盖:   $OVERRIDE_FILE (内部: $DOCKER_NETWORK + 外部: $EXTERNAL_NETWORK)"
else
  echo "  网络模式:   独立桥接网络 $DOCKER_NETWORK"
fi
echo "  镜像标签:   $IMAGE_TAG"
echo "  启用 Profile: ${COMPOSE_PROFILES:-无（仅 api + web）}"
echo "  主域名:     $SITE_DOMAIN | Passkey Origin: $RP_ORIGIN"
if [[ -n "$SETUP_TOKEN" ]]; then
  echo "  请在服务器私下查看 .env 的 SETUP_TOKEN，完成 /setup 后请清空并重新创建 api。"
fi
echo ""
warn "请务必离线备份 .env 中的 FERNET_KEY（变更会失效已绑定的 TOTP 两步验证）。"
echo ""
if [[ "${1:-}" == --up ]]; then
  docker compose "${QC_COMPOSE[@]}" config -q
  if [[ "${QINGCI_OFFLINE:-0}" != 1 ]]; then docker compose "${QC_COMPOSE[@]}" pull; fi
  mkdir -p .qingci-ops/compose
  chmod 755 .qingci-ops/compose
  docker compose "${QC_COMPOSE[@]}" up -d --no-build --pull never --wait --wait-timeout 240
  ok "服务已启动。请在外部反代配置并验证 HTTPS 后，访问后台域名的 /setup。"
elif [[ "${#LOCAL_TAGS[@]}" -gt 0 ]]; then
  echo "下一步启动服务（使用本机已导入镜像）："
  echo "  $compose_cmd up -d --no-build --pull never"
else
  echo "下一步启动服务："
  echo "  # 若已通过 docker load 导入离线包："
  echo "  $compose_cmd up -d --no-build --pull never"
  echo "  # 若从 GHCR 在线拉取镜像："
  echo "  $compose_cmd pull && $compose_cmd up -d"
fi
