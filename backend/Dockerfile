FROM rust:1-slim-bookworm AS backend-builder
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev build-essential cmake && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY rust/ ./rust/
COPY gateway/ ./gateway/
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/build/gateway/target,sharing=locked \
    cargo build --manifest-path gateway/Cargo.toml --locked --release --bin qingci-gateway && \
    install -m 755 gateway/target/release/qingci-gateway /usr/local/bin/qingci-gateway

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git openssl && rm -rf /var/lib/apt/lists/* && \
    groupadd --system appuser && useradd --system --gid appuser --home /app appuser && \
    install -d -o appuser -g appuser -m 700 /app/git-backups && \
    mkdir -p /app/uploads /app/certs /app/sites /app/drops /app/logs && chown -R appuser:appuser /app
WORKDIR /app
COPY --from=backend-builder /usr/local/bin/qingci-gateway /usr/local/bin/qingci-gateway
COPY --chmod=0755 docker-entrypoint.sh /usr/local/bin/qingci-entrypoint
USER appuser
ENV FILE_BROWSER_HOST_DIR=/mnt/host-files GIT_BACKUP_DIR=/app/git-backups
LABEL org.opencontainers.image.licenses="AGPL-3.0-only"
EXPOSE 8001
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 CMD curl -fsS http://127.0.0.1:8001/api/v1/health/db >/dev/null
ENTRYPOINT ["/usr/local/bin/qingci-entrypoint"]
