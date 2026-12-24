#!/bin/sh
set -eu

# Bound glibc arena proliferation in threaded services.
export MALLOC_ARENA_MAX="${MALLOC_ARENA_MAX:-2}"

DATA_DIR="${DATA_DIR:-/data}"
MYSQL_DATA_DIR="${DATA_DIR}/mysql"
UPLOAD_DIR="${UPLOAD_DIR:-${DATA_DIR}/uploads}"
CERT_DIR="${CERT_DIR:-${DATA_DIR}/certs}"
SITES_DIR="${SITES_DIR:-${DATA_DIR}/sites}"
DROPS_DIR="${DROPS_DIR:-${DATA_DIR}/drops}"
LOG_DIR="${LOG_DIR:-${DATA_DIR}/logs}"
SECRETS_FILE="${DATA_DIR}/secrets.env"
RUNTIME_ENV="/etc/qingci/runtime.env"

mkdir -p "$MYSQL_DATA_DIR" "$UPLOAD_DIR" "$CERT_DIR" "$SITES_DIR" "$DROPS_DIR" "$LOG_DIR" /run/mysqld /etc/qingci /etc/nginx/snippets /etc/nginx/conf.d
chown -R mysql:mysql "$MYSQL_DATA_DIR" /run/mysqld
chown -R appuser:appuser "$UPLOAD_DIR" "$CERT_DIR" "$SITES_DIR" "$DROPS_DIR" "$LOG_DIR"
touch "$LOG_DIR/nginx-error.log" "$LOG_DIR/nginx-access.log" "$LOG_DIR/app.log" "$LOG_DIR/gateway.log"
chown www-data:appuser "$LOG_DIR/nginx-error.log" "$LOG_DIR/nginx-access.log"
chmod 640 "$LOG_DIR/nginx-error.log" "$LOG_DIR/nginx-access.log"
chown appuser:appuser "$LOG_DIR/app.log" "$LOG_DIR/gateway.log"
chmod 640 "$LOG_DIR/app.log" "$LOG_DIR/gateway.log"

# Generate persistent secrets on first boot so restarts preserve keys & DB credentials
if [ -f "$SECRETS_FILE" ]; then
  set -a
  # shellcheck disable=SC1090
  . "$SECRETS_FILE"
  set +a
fi

persist_secret() {
  key="$1"
  val="$2"
  printf '%s=%s\n' "$key" "$val" >> "$SECRETS_FILE"
}

touch "$SECRETS_FILE"
chmod 600 "$SECRETS_FILE"

if [ -z "${SECRET_KEY:-}" ]; then
  SECRET_KEY="$(python -c 'import secrets; print(secrets.token_urlsafe(48))')"
  persist_secret SECRET_KEY "$SECRET_KEY"
fi
if [ -z "${FERNET_KEY:-}" ]; then
  FERNET_KEY="$(python -c 'from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())')"
  persist_secret FERNET_KEY "$FERNET_KEY"
fi
if [ -z "${MYSQL_PASSWORD:-}" ]; then
  MYSQL_PASSWORD="$(python -c 'import secrets; print(secrets.token_hex(16))')"
  persist_secret MYSQL_PASSWORD "$MYSQL_PASSWORD"
fi
if [ -z "${MYSQL_ROOT_PASSWORD:-}" ]; then
  MYSQL_ROOT_PASSWORD="$(python -c 'import secrets; print(secrets.token_hex(16))')"
  persist_secret MYSQL_ROOT_PASSWORD "$MYSQL_ROOT_PASSWORD"
fi

# Safe production defaults
export QINGCI_RUST_ROUTES=1
export APP_ENV="${APP_ENV:-production}"
export APP_NAME="${APP_NAME:-qingci-web}"
export SITE_DOMAIN="${SITE_DOMAIN:-localhost}"
export RP_ID="${RP_ID:-${SITE_DOMAIN%%:*}}"
export MEILI_ENABLED="${MEILI_ENABLED:-true}"
export MEILI_URL="${MEILI_URL:-http://127.0.0.1:7700}"
if [ "$MEILI_ENABLED" = true ]; then
  if [ "$MEILI_URL" = http://127.0.0.1:7700 ]; then
    if [ -z "${EMBEDDED_SEARCH_KEY:-}" ]; then
      EMBEDDED_SEARCH_KEY="$(openssl rand -hex 32)"
      persist_secret EMBEDDED_SEARCH_KEY "$EMBEDDED_SEARCH_KEY"
    fi
    export MEILI_MASTER_KEY="$EMBEDDED_SEARCH_KEY"
  elif [ -z "${MEILI_MASTER_KEY:-}" ]; then
    echo "External Meilisearch requires MEILI_MASTER_KEY" >&2
    exit 1
  fi
fi
export FORCE_HTTPS="${FORCE_HTTPS:-false}"
export EMBEDDED_MYSQL="${EMBEDDED_MYSQL:-true}"
export MYSQL_DATABASE="${MYSQL_DATABASE:-qingci_web}"
export MYSQL_USER="${MYSQL_USER:-qingci_web}"
export MYSQL_BUFFER_POOL_SIZE="${MYSQL_BUFFER_POOL_SIZE:-128M}"
export UPLOAD_DIR CERT_DIR SITES_DIR DROPS_DIR LOG_DIR SECRET_KEY FERNET_KEY MYSQL_PASSWORD MYSQL_ROOT_PASSWORD
export CERT_RELOAD_CMD="${CERT_RELOAD_CMD:-sudo -n /usr/local/bin/qingci-reload-nginx}"
export FORWARDED_ALLOW_IPS="${FORWARDED_ALLOW_IPS:-127.0.0.1,::1}"

if [ -z "${RP_ORIGIN:-}" ]; then
  if [ "$FORCE_HTTPS" = "true" ] || ls "$CERT_DIR"/*/fullchain.pem >/dev/null 2>&1; then
    export RP_ORIGIN="https://${SITE_DOMAIN}"
  else
    export RP_ORIGIN="http://${SITE_DOMAIN}"
  fi
fi

# Write non-secret runtime env for qingci-reload-nginx (invoked via sudo -n)
cat > "$RUNTIME_ENV" <<EOF
CERT_DIR=${CERT_DIR}
SITE_DOMAIN=${SITE_DOMAIN}
FORCE_HTTPS=${FORCE_HTTPS}
EOF
chmod 644 "$RUNTIME_ENV"

# Track background PIDs for graceful shutdown
MEILI_PID=""
MYSQL_PID=""
GATEWAY_PID=""
UVICORN_PID=""
NGINX_PID=""

shutdown() {
  echo "[qingci-allinone] shutting down gracefully..."
  if [ -n "$NGINX_PID" ] && kill -0 "$NGINX_PID" 2>/dev/null; then
    nginx -s quit >/dev/null 2>&1 || kill -TERM "$NGINX_PID" 2>/dev/null || true
    wait "$NGINX_PID" 2>/dev/null || true
  fi
  if [ -n "$UVICORN_PID" ] && kill -0 "$UVICORN_PID" 2>/dev/null; then
    kill -TERM "$UVICORN_PID" 2>/dev/null || true
    wait "$UVICORN_PID" 2>/dev/null || true
  fi
  if [ -n "$GATEWAY_PID" ] && kill -0 "$GATEWAY_PID" 2>/dev/null; then
    kill -TERM "$GATEWAY_PID" 2>/dev/null || true
    wait "$GATEWAY_PID" 2>/dev/null || true
  fi
  if [ -n "$MEILI_PID" ] && kill -0 "$MEILI_PID" 2>/dev/null; then
    kill -TERM "$MEILI_PID" 2>/dev/null || true
    wait "$MEILI_PID" 2>/dev/null || true
  fi
  if [ -n "$MYSQL_PID" ] && kill -0 "$MYSQL_PID" 2>/dev/null; then
    kill -TERM "$MYSQL_PID" 2>/dev/null || true
    wait "$MYSQL_PID" 2>/dev/null || true
  fi
  echo "[qingci-allinone] shutdown complete"
}
trap 'shutdown; exit 0' TERM INT

# ---------------- 1. Embedded MySQL 8.4 ----------------
if [ "$EMBEDDED_MYSQL" = "true" ]; then
  mkdir -p /etc/mysql/conf.d
  cat > /etc/mysql/conf.d/qingci.cnf <<EOF
[mysqld]
character-set-server = utf8mb4
collation-server = utf8mb4_unicode_ci
bind-address = 127.0.0.1
port = 3306
mysqlx = 0
datadir = ${MYSQL_DATA_DIR}
socket = /run/mysqld/mysqld.sock
pid-file = /run/mysqld/mysqld.pid
innodb_buffer_pool_size = ${MYSQL_BUFFER_POOL_SIZE}
# Keep performance_schema active for operations, with smaller statement histories.
innodb_log_buffer_size = 16M
table_open_cache = 512
performance_schema_digests_size = 1024
performance_schema_events_statements_history_long_size = 512
performance_schema_events_transactions_history_long_size = 512
performance_schema_events_stages_history_long_size = 512
performance_schema_events_waits_history_long_size = 512
max_connections = 150
skip-name-resolve
EOF

  if [ ! -d "${MYSQL_DATA_DIR}/mysql" ]; then
    echo "[qingci-allinone] initializing embedded MySQL 8.4 datadir at ${MYSQL_DATA_DIR}..."
    mysqld --initialize-insecure --user=mysql --datadir="$MYSQL_DATA_DIR"
  fi

  echo "[qingci-allinone] starting embedded MySQL 8.4..."
  mysqld --user=mysql --datadir="$MYSQL_DATA_DIR" &
  MYSQL_PID=$!

  READY=0
  for _ in $(seq 1 60); do
    if ! kill -0 "$MYSQL_PID" 2>/dev/null; then
      echo "[qingci-allinone] mysqld exited unexpectedly during startup" >&2
      exit 1
    fi
    if mysqladmin --socket=/run/mysqld/mysqld.sock ping --silent >/dev/null 2>&1; then
      READY=1
      break
    fi
    sleep 1
  done
  if [ "$READY" -ne 1 ]; then
    echo "[qingci-allinone] timed out waiting for embedded MySQL 8.4" >&2
    exit 1
  fi

  if [ ! -f "${MYSQL_DATA_DIR}/.qingci_initialized" ]; then
    echo "[qingci-allinone] provisioning MySQL database and user..."
    # Escape SQL single quotes safely
    ESC_ROOT="$(printf '%s' "$MYSQL_ROOT_PASSWORD" | sed "s/'/''/g")"
    ESC_PASS="$(printf '%s' "$MYSQL_PASSWORD" | sed "s/'/''/g")"
    mysql --socket=/run/mysqld/mysqld.sock -u root <<SQL
ALTER USER 'root'@'localhost' IDENTIFIED BY '${ESC_ROOT}';
CREATE DATABASE IF NOT EXISTS \`${MYSQL_DATABASE}\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE USER IF NOT EXISTS '${MYSQL_USER}'@'localhost' IDENTIFIED BY '${ESC_PASS}';
CREATE USER IF NOT EXISTS '${MYSQL_USER}'@'127.0.0.1' IDENTIFIED BY '${ESC_PASS}';
GRANT ALL PRIVILEGES ON \`${MYSQL_DATABASE}\`.* TO '${MYSQL_USER}'@'localhost';
GRANT ALL PRIVILEGES ON \`${MYSQL_DATABASE}\`.* TO '${MYSQL_USER}'@'127.0.0.1';
FLUSH PRIVILEGES;
SQL
    touch "${MYSQL_DATA_DIR}/.qingci_initialized"
    chown mysql:mysql "${MYSQL_DATA_DIR}/.qingci_initialized"
  fi

  if [ -z "${DATABASE_URL:-}" ]; then
    ENC_PASS="$(python -c 'import os, urllib.parse; print(urllib.parse.quote(os.environ["MYSQL_PASSWORD"], safe=""))')"
    export DATABASE_URL="mysql+asyncmy://${MYSQL_USER}:${ENC_PASS}@127.0.0.1:3306/${MYSQL_DATABASE}"
  fi
fi

# ---------------- 2. Alembic Migrations ----------------
cd /app
if [ "${RUN_MIGRATIONS:-true}" = "true" ]; then
  echo "[qingci-allinone] running alembic upgrade head..."
  gosu appuser alembic upgrade head
fi

# Start the embedded index only on loopback. Never expose a master key in argv.
if [ "$MEILI_ENABLED" = true ] && [ "$MEILI_URL" = http://127.0.0.1:7700 ]; then
  SEARCH_DIR="$DATA_DIR/meili"
  install -d -o appuser -g appuser -m 700 "$SEARCH_DIR"
  touch "$LOG_DIR/meili.log"
  chmod 600 "$LOG_DIR/meili.log"
  (
    cd "$SEARCH_DIR"
    export MEILI_ENV=production MEILI_NO_ANALYTICS=true MEILI_HTTP_ADDR=127.0.0.1:7700
    export MEILI_MAX_INDEXING_MEMORY="${MEILI_MAX_INDEXING_MEMORY:-128MiB}"
    export MEILI_MAX_INDEXING_THREADS="${MEILI_MAX_INDEXING_THREADS:-1}"
    exec gosu appuser /opt/meili/ld-musl-*.so.1 --library-path /opt/meili /opt/meili/meilisearch
  ) >> "$LOG_DIR/meili.log" 2>&1 &
  MEILI_PID=$!
  for i in $(seq 1 30); do
    curl -fs --max-time 1 "$MEILI_URL/health" >/dev/null && break
    kill -0 "$MEILI_PID" 2>/dev/null || break
    sleep 1
  done
  if curl -fs --max-time 2 "$MEILI_URL/health" >/dev/null; then
    gosu appuser python -m app.cli rebuild-search --if-missing ||
      echo "[qingci-allinone] search bootstrap failed; run reindex after checking logs" >&2
  else
    echo "[qingci-allinone] search unavailable; article search will use SQL" >&2
  fi
fi

# ---------------- 3. Nginx Listeners & Auto-TLS ----------------
sh /usr/local/bin/qingci-trusted-proxies
: > /etc/nginx/snippets/ip-blacklist.conf
: > /etc/nginx/snippets/block-ip-direct.conf
: > /etc/nginx/snippets/hsts.conf
printf 'client_max_body_size 20m;\n' > /etc/nginx/snippets/client-max-body.conf
: > /etc/nginx/conf.d/proxy-auto.conf
: > /etc/nginx/conf.d/sites-auto.conf
: > /etc/nginx/conf.d/redirects-auto.conf
if [ -r /proc/net/if_inet6 ]; then
  printf 'listen 80 default_server;\nlisten [::]:80 default_server;\n' > /etc/nginx/snippets/listen-http.conf
  printf 'listen 443 ssl http2;\nlisten [::]:443 ssl http2;\n' > /etc/nginx/snippets/listen-https.conf
else
  printf 'listen 80 default_server;\n' > /etc/nginx/snippets/listen-http.conf
  printf 'listen 443 ssl http2;\n' > /etc/nginx/snippets/listen-https.conf
fi
/usr/local/bin/qingci-reload-nginx

# ---------------- 4. Start Core Services ----------------
echo "[qingci-allinone] starting Rust gateway on 127.0.0.1:8001..."
gosu appuser env GATEWAY_BIND="127.0.0.1:8001" CERT_DIR="$CERT_DIR" SITES_DIR="$SITES_DIR" DROPS_DIR="$DROPS_DIR" CERT_RELOAD_CMD="$CERT_RELOAD_CMD" /usr/local/bin/qingci-gateway >> "$LOG_DIR/gateway.log" 2>&1 &
GATEWAY_PID=$!

echo "[qingci-allinone] starting FastAPI backend on 127.0.0.1:8000..."
gosu appuser uvicorn app.main:app \
  --host 127.0.0.1 \
  --port 8000 \
  --workers "${UVICORN_WORKERS:-2}" \
  --proxy-headers \
  --forwarded-allow-ips="${FORWARDED_ALLOW_IPS}" &
UVICORN_PID=$!

echo "[qingci-allinone] starting Nginx on :80 / :443..."
nginx -g "daemon off;" &
NGINX_PID=$!

# Safe copytruncate log rotation (keeps open O_APPEND descriptors valid without multi-worker races)
rotate_logs_if_needed() {
  max_bytes="${LOG_MAX_BYTES:-10485760}"
  for lf in "$LOG_DIR/meili.log" "$LOG_DIR/app.log" "$LOG_DIR/gateway.log" "$LOG_DIR/nginx-error.log" "$LOG_DIR/nginx-access.log"; do
    [ -f "$lf" ] || continue
    sz="$(wc -c < "$lf" 2>/dev/null || echo 0)"
    if [ "$sz" -gt "$max_bytes" ]; then
      cp -f "$lf" "${lf}.1" 2>/dev/null || true
      : > "$lf" 2>/dev/null || true
    fi
  done
}

# ---------------- 5. Supervise All Processes ----------------
LOOP_TICK=0
while true; do
  if [ -n "$MYSQL_PID" ] && ! kill -0 "$MYSQL_PID" 2>/dev/null; then
    echo "[qingci-allinone] mysqld exited unexpectedly" >&2
    shutdown
    exit 1
  fi
  if ! kill -0 "$GATEWAY_PID" 2>/dev/null; then
    echo "[qingci-allinone] qingci-gateway exited unexpectedly" >&2
    shutdown
    exit 1
  fi
  if ! kill -0 "$UVICORN_PID" 2>/dev/null; then
    echo "[qingci-allinone] uvicorn exited unexpectedly" >&2
    shutdown
    exit 1
  fi
  if ! kill -0 "$NGINX_PID" 2>/dev/null; then
    echo "[qingci-allinone] nginx exited unexpectedly" >&2
    shutdown
    exit 1
  fi
  if [ -n "$MEILI_PID" ] && ! kill -0 "$MEILI_PID" 2>/dev/null; then
    echo "[qingci-allinone] search exited; using SQL until restart" >&2
    MEILI_PID=""
  fi
  LOOP_TICK=$((LOOP_TICK + 1))
  if [ $((LOOP_TICK % 150)) -eq 0 ]; then
    rotate_logs_if_needed
  fi
  sleep 2
done
