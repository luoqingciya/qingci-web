#!/usr/bin/env bash
# 部署原生 Linux 发布包。前端静态目录由已有 OpenResty/Nginx 提供。
# 用法：./deploy.sh [--first-run | --check-only] [--no-backup]
#   --first-run   仅生成 backend/.env，保留已有配置并退出
#   --check-only  检查运行文件、配置与数据库连接，不迁移、不重启
#   --no-backup   跳过本次迁移前的数据库备份
# 默认先备份，再由 Rust 网关执行迁移、重启和数据库健康检查。
set -Eeuo pipefail
umask 077
root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$root"
first=0
check=0
backup=1
fail() { printf '部署失败：%s\n' "$*" >&2; exit 1; }
for arg in "$@"; do
    case "$arg" in
        --first-run) first=1 ;;
        --check-only) check=1 ;;
        --no-backup) backup=0 ;;
        -h|--help) sed -n '2,7s/^# //p' "$root/deploy.sh"; exit ;;
        *) fail "未知参数 $arg" ;;
    esac
done
(( first + check < 2 )) || fail '请选择 --first-run 或 --check-only'
export QINGCI_APP_DIR="$root/backend"
manage() { bash "$QINGCI_APP_DIR/manager.sh" "$@"; }
envfile="$QINGCI_APP_DIR/.env"
temporary=
cleanup() { if [[ -n "$temporary" ]]; then rm -f -- "$temporary"; fi; }
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir -p .deploy.lock
exec 9<.deploy.lock
flock -n 9 || fail '另一个部署任务正在进行'

if (( first )); then
    if [[ -f "$envfile" ]]; then
        echo '已有 backend/.env，保留原配置和密钥'
        exit 0
    fi
    [[ -r "$envfile.example" ]] || fail '缺少 backend/.env.example'
    command -v openssl >/dev/null || fail '生成密钥需要 openssl'
    temporary=$(mktemp "$QINGCI_APP_DIR/.env.XXXXXXXX")
    secret=$(openssl rand -hex 48)
    fernet=$(openssl rand -base64 32 | tr '+/' '-_')
    token=$(openssl rand -hex 24)
    # 通过内置命令写入密钥，避免命令行、终端或部署日志泄露。
    while IFS= read -r line || [[ -n "$line" ]]; do
        case "$line" in
            SECRET_KEY=*) printf 'SECRET_KEY=%s\n' "$secret" ;;
            FERNET_KEY=*) printf 'FERNET_KEY=%s\n' "$fernet" ;;
            SETUP_TOKEN=*) printf 'SETUP_TOKEN=%s\n' "$token" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done <"$envfile.example" >"$temporary"
    for key in SECRET_KEY FERNET_KEY SETUP_TOKEN; do
        grep -q "^$key=." "$temporary" || fail "模板缺少 $key"
    done
    ln -- "$temporary" "$envfile"
    echo '已生成 backend/.env，请填写 DATABASE_URL、SITE_DOMAIN、RP_ID 和 RP_ORIGIN，妥善保存密钥，再执行 ./deploy.sh'
    exit 0
fi

[[ -r "$envfile" ]] || fail '缺少 backend/.env，请先执行 ./deploy.sh --first-run'
[[ -s frontend/dist/index.html ]] || fail '缺少 frontend/dist，请先构建前端或使用完整原生发布包'
command -v curl >/dev/null || fail '缺少 curl'
command -v git >/dev/null || echo '提示：未检测到 git，使用 Git 仓库备份前需安装 Git。' >&2
if (( backup )); then
    command -v mysqldump >/dev/null || fail '备份需要 mysqldump，已另行备份时可加 --no-backup'
    command -v gzip >/dev/null || fail '备份需要 gzip'
fi
manage check-db
if (( check )); then
    echo '运行文件和数据库连接检查通过'
    exit 0
fi
chmod 600 "$envfile"
if (( backup )); then
    mkdir -p .backups
    chmod 700 .backups
    temporary=$(mktemp .backups/.mysql-XXXXXXXX)
    manage dump | gzip -1 >"$temporary" || fail '导出失败，数据库未迁移'
    gzip -t "$temporary"
    [[ "$(gzip -dc "$temporary" | wc -c)" -gt 0 ]] || fail '数据库备份为空'
    archive=".backups/mysql-$(date -u +%Y%m%dT%H%M%SZ)-$$.sql.gz"
    mv -- "$temporary" "$archive"
    temporary=
    printf '已备份至 %s\n' "$archive"
    # 只轮转此脚本生成的 14 份备份。
    shopt -s nullglob
    files=(.backups/mysql-????????T??????Z-[0-9]*.sql.gz)
    for ((i=0; i<${#files[@]}-14; i++)); do
        if [[ "${files[i]}" =~ ^\.backups/mysql-[0-9]{8}T[0-9]{6}Z-[0-9]+\.sql\.gz$ ]]; then
            rm -- "${files[i]}"
        fi
    done
    remote="${BACKUP_REMOTE:-$(awk '/^BACKUP_REMOTE=/{sub(/^[^=]+=/,"");gsub(/["\047\r]/,"");print;exit}' "$envfile")}"
    if [[ -n "$remote" ]]; then
        if ! command -v rclone >/dev/null || ! rclone copy -- "$archive" "$remote"; then
            echo '异地备份失败，保留本地备份，请检查 rclone 与 BACKUP_REMOTE' >&2
        fi
    fi
else
    echo '已按 --no-backup 跳过备份' >&2
fi
manage migrate
manage restart
echo '部署完成。请确认前端静态目录和 /api/v1/ 反向代理已指向本机网关。'
