# syntax=docker/dockerfile:1

FROM node:22-alpine AS builder

WORKDIR /app/frontend

COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci

COPY frontend/ ./
RUN npm run build

FROM nginx:1.27-alpine AS runtime

COPY --chmod=755 deploy/docker/trusted-proxies.sh /docker-entrypoint.d/15-trusted-proxies.sh
COPY --chmod=755 deploy/docker/camera-policy.sh /docker-entrypoint.d/16-camera-policy.sh
COPY --chmod=755 deploy/docker/git-host.sh /docker-entrypoint.d/17-git-host.sh
COPY deploy/openresty/qingci-git-locations.conf /etc/nginx/snippets/qingci-git-locations.conf
COPY deploy/docker/nginx.conf /etc/nginx/nginx.conf
COPY deploy/docker/default.conf /etc/nginx/conf.d/default.conf
COPY deploy/docker/security-headers.conf /etc/nginx/snippets/security-headers.conf
COPY deploy/openresty/qingci-access-log.conf /etc/nginx/snippets/qingci-access-log.conf
COPY deploy/docker/csp.conf /etc/nginx/snippets/csp.conf
COPY --from=builder /app/frontend/dist /usr/share/nginx/html

COPY LICENSE /usr/share/nginx/html/LICENSE.txt
LABEL org.opencontainers.image.licenses="AGPL-3.0-only"

EXPOSE 80

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["wget", "-q", "-O", "/dev/null", "http://127.0.0.1/nginx-health"]
