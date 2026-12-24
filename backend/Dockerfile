# syntax=docker/dockerfile:1

FROM rust:1-slim-bookworm AS rust-toolchain

FROM python:3.14-slim-bookworm AS builder

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH="/usr/local/cargo/bin:/opt/venv/bin:${PATH}"

COPY --from=rust-toolchain /usr/local/cargo /usr/local/cargo
COPY --from=rust-toolchain /usr/local/rustup /usr/local/rustup
COPY --from=ghcr.io/astral-sh/uv:latest /uv /usr/local/bin/uv

RUN apt-get update \
    && apt-get install -y --no-install-recommends gcc libc6-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

COPY requirements.lock ./
RUN uv venv /opt/venv \
    && uv pip install --python /opt/venv/bin/python --no-cache -r requirements.lock maturin

COPY rust ./rust
RUN maturin build --release -m rust/Cargo.toml --interpreter /opt/venv/bin/python -o /tmp/wheels \
    && uv pip install --python /opt/venv/bin/python --no-cache /tmp/wheels/qingci_accel-*.whl \
    && uv pip uninstall --python /opt/venv/bin/python maturin \
    && rm -rf /tmp/wheels

COPY gateway ./gateway
RUN cargo build --release --manifest-path gateway/Cargo.toml \
    && install -m 0755 gateway/target/release/qingci-gateway /usr/local/bin/qingci-gateway \
    && rm -rf gateway/target

FROM python:3.14-slim-bookworm AS runtime

ENV PATH="/opt/venv/bin:${PATH}" \
    PYTHONUNBUFFERED=1 \
    PYTHONDONTWRITEBYTECODE=1

RUN groupadd --system appuser \
    && useradd --system --gid appuser --home /app appuser

WORKDIR /app

COPY --from=builder /opt/venv /opt/venv
COPY --from=builder /usr/local/bin/qingci-gateway /usr/local/bin/qingci-gateway
COPY app ./app
COPY alembic ./alembic
COPY alembic.ini docker-entrypoint.sh ./

RUN chmod +x /app/docker-entrypoint.sh \
    && mkdir -p /app/uploads /app/certs /app/data /app/logs \
    && chown -R appuser:appuser /app

USER appuser

LABEL org.opencontainers.image.licenses="AGPL-3.0-only"

EXPOSE 8000 8001

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD ["python", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8001/health', timeout=2); urllib.request.urlopen('http://127.0.0.1:8000/api/health', timeout=2)"]

ENTRYPOINT ["./docker-entrypoint.sh"]
