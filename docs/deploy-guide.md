# 部署指南

本指南覆盖基于 Docker Compose 与 GitHub Actions (GHCR) 的首次上线、常规发版、版本回滚与日常运维。不依赖 1Panel Python 运行环境；上线核对清单见 [`launch-checklist.md`](launch-checklist.md)，灾备策略见 [`backup-restore.md`](backup-restore.md)。

## 部署架构与前置约定

```text
GitHub Actions (CI & Docker Publish)              生产服务器 (Docker Engine + Compose v2)
──────────────────────────────────────            ───────────────────────────────────────────────
push main (CI) / tag v* (镜像构建)                docker-compose.yml + .env（只需这 1 份配置）
  ├─ ci.yml (Rust / 前端 / 后端+MySQL 8.4)          ├─ web (Nginx 1.27 + frontend/dist) ─▶ 127.0.0.1:8080
  └─ docker-publish.yml                            ├─ api (Python 3.14 + qingci_accel)  ─▶ 内网 :8000
       ├─ ghcr.io/luoqingciya/qingci-web-api       ├─ volume: uploads_data (/app/uploads ↔ /data/uploads)
       └─ ghcr.io/luoqingciya/qingci-web-web       └─ 可选 profile: mysql (8.4) / meilisearch (v1.12)
                                                              ▲
                                                              │ HTTPS 反代 (Caddy / Nginx / 宿主机网关)
                                                         公网 443 流量
```

- **镜像交付**：服务器不再安装 Node、Rust 工具链、Python 解释器或宿主机 `.venv`，也不依赖 1Panel 运行环境；镜像由 GitHub Actions 多阶段构建并推送至 GHCR，线上只需 `docker compose pull && docker compose up -d`。
- **前后端职责划分**：
  - `web` 容器内置 `deploy/docker/` 完整 Nginx 配置（入口 CSP、安全响应头、认证限流、屏蔽 `/uploads/proctor/` 直连、SPA 回退与静态资源缓存），对外默认仅绑定 `127.0.0.1:8080`。
  - `api` 容器内置编译好的 Rust 原生扩展 `qingci_accel`，启动时由 `backend/docker-entrypoint.sh` 自动执行 `alembic upgrade head`（可通过 `RUN_MIGRATIONS=false` 关闭）并拉起 `uvicorn`（默认 `--workers 2`，开启 `--proxy-headers`）。
- **数据库与搜索**：可复用宿主机 / 外部已有 MySQL 8.0+ 与 Meilisearch，也可直接通过 Compose profile（`--profile db`、`--profile search`）由 Compose 统一拉起。

---

## 一、GitHub Actions 流水线与镜像发布

仓库内置两套工作流：

1. **`.github/workflows/ci.yml`**（推送 `main` 与所有 PR 触发；忽略 `docs/**` 与 `**/*.md` 纯文档变更）：
   - `rust-check`：`cargo fmt --check`、`cargo test`、`cargo clippy --all-targets -- -D warnings`。
   - `frontend-check`：`npm ci`、`npm run type-check`、`npm test -- --run`、`npm run build`。
   - `backend-check`：拉起 MySQL 8.4 服务，编译安装 `qingci_accel`，依次执行 `ruff check`、`black --check`、`mypy`、`alembic upgrade head -> downgrade base -> upgrade head -> check` 与 `pytest`。
2. **`.github/workflows/docker-publish.yml`**（仅在推送 `v*` 版本标签或手动在 Actions 页面触发 `workflow_dispatch` 时运行，日常向 `main` 推代码不会重复构建镜像）：
   - 先用 `docker compose config -q` 校验编排配置。
   - 多阶段矩阵构建 `api`（`backend/Dockerfile`）与 `web`（`frontend/Dockerfile`），并利用仓库内置 `GITHUB_TOKEN` 推送到 GHCR：
     - `ghcr.io/luoqingciya/qingci-web-api:<tag>`
     - `ghcr.io/luoqingciya/qingci-web-web:<tag>`
   - 自动生成的标签包括完整语义化版本（`v1.2.0`）、次版本（`v1.2`）、`latest`（推送非预发布 `v*` 标签，或手动触发勾选 `push_latest` 时更新）与提交短哈希 `sha-<commit>`（用于精确版本锁定与回滚）。

> 若仓库设为私有，或需在服务器上拉取私有包，请在 GitHub 生成带 `read:packages` 权限的 PAT，并在服务器执行 `docker login ghcr.io -u <github_user>`；公开包无需登录即可直接拉取。

---

## 二、服务器首次部署

### 第 1 步：准备目录与编排文件

在服务器（如 `/opt/qingci-web`）获取仓库配置或检出代码：

```bash
mkdir -p /opt/qingci-web && cd /opt/qingci-web
git clone https://github.com/luoqingciya/qingci-web.git .
```

> 若服务器无法直连 GitHub 且后续采用「本地导出镜像并上传」，无需在服务器检出完整源码：只需在本地将 `docker-compose.yml`、`.env.example` 与 `docker-setup.sh` 通过 `scp` 传至 `/opt/qingci-web/` 即可。后续发版无需重传源码，仅当 `docker-compose.yml` 本身调整时同步更新。

### 第 2 步：交互式配置向导（推荐）或手动填写 `.env`

#### 推荐方式：运行 `./docker-setup.sh` 自动完成网络与 `.env` 配置

在 `/opt/qingci-web` 目录执行交互式配置向导（只需按提示回车或输入，无需手改任何文件）：

```bash
cd /opt/qingci-web
chmod +x docker-setup.sh
./docker-setup.sh
```

向导会自动完成以下工作（再次运行可安全重配，默认保留现有密钥并自动备份旧 `.env`）：
- **镜像标签与端口**：自动识别本机 `docker load` 导入的镜像标签（如 `v1.0.0`），设置 `IMAGE_TAG` 与 `HTTP_BIND`。
- **Docker 网络**：可选择仅使用独立桥接网络（`DOCKER_NETWORK`，默认 `qingci-net`），或列出宿主机现有网络（如 `1panel-network`），**自动生成 `docker-compose.override.yml`** 将 `api` 与 `web` 一并接入目标外部网络。
- **MySQL 数据库**：可选 Compose 内嵌 MySQL 8.4（自动写入 `COMPOSE_PROFILES=db` 并生成强密码），或连接已有外部 MySQL（自动对密码中的 `@`、`!`、`#` 等特殊字符做 URL 百分号转义）。
- **域名与安全密钥**：输入主域名后自动推导 `SITE_DOMAIN`、`RP_ID`、`RP_ORIGIN`，并自动生成 `SECRET_KEY`、`FERNET_KEY` 与可选 `SETUP_TOKEN`（最终 `.env` 自动设为 `chmod 600`）。
- **可选扩展**：交互选择是否启用 Meilisearch（自动追加 `search` profile）、AI 辅助与 SMTP 通知。

#### 备选方式：手动配置 `.env`

若需手动编辑，请按以下步骤操作并选择数据库方案：

```bash
cd /opt/qingci-web
cp .env.example .env
chmod 600 .env
```

按实际数据库环境二选一：

- **方式 A（推荐，使用 Compose 内嵌 MySQL / Meilisearch）**：无需提前手工建库建用户，直接在 `.env` 第二部分填写 `MYSQL_DATABASE=qingci_web`、`MYSQL_USER=qingci_web`、`MYSQL_PASSWORD`、`MYSQL_ROOT_PASSWORD`，将 `COMPOSE_PROFILES=db`（启用搜索则 `db,search`），并在 `DATABASE_URL` 主机位写 `mysql`。
- **方式 B（连接已有 / 外部 MySQL 8.0+）**：在已有 MySQL 中创建 UTF-8 库与专用账号：
  ```sql
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
  ```
  确保 `api` 容器可访问该 MySQL 主机（外部 IP、或通过自定义 `docker-compose.override.yml` 接入同一 Docker 外部网络填容器名；**注意**：`127.0.0.1` 在容器内指向 `api` 自身）。

### 第 3 步：核对 `/opt/qingci-web/.env` 必填项（手动配置时参考）

生成强随机密钥并写入 `/opt/qingci-web/.env`（全部变量说明与默认值已在 [`.env.example`](../.env.example) 按「必填项 / Docker 与内嵌库 / 可选功能 / 高级参数」分好区，**首次部署通常只需填第一部分**）：

```bash
python3 - <<'EOF'
import secrets
from cryptography.fernet import Fernet
print("SECRET_KEY=" + secrets.token_urlsafe(48))
print("FERNET_KEY=" + Fernet.generate_key().decode())
print("SETUP_TOKEN=" + secrets.token_urlsafe(24))
print("MEILI_MASTER_KEY=" + secrets.token_urlsafe(32))  # 仅启用搜索时使用
EOF
```

重点核对第一部分必填项：

- `IMAGE_TAG`：填本次拉取或本地导入的镜像标签（如 `v1.0.0` 或 `sha-55f9044`）。
- `DATABASE_URL`：`mysql+asyncmy://<user>:<escaped_password>@<host>:3306/qingci_web`（方式 A 内嵌库主机填 `mysql`；密码特殊字符须百分号转义，如 `@` → `%40`、`!` → `%21`、`#` → `%23`）。
- `SECRET_KEY` / `FERNET_KEY`：必填新随机串；`FERNET_KEY` 加密 TOTP 密钥，需离线备份。
- `SITE_DOMAIN`：填真实主域名（如 `www.example.com` 或 `example.com`）。
- `RP_ID` / `RP_ORIGIN`：设为真实后台域名与完整 HTTPS Origin（如 `RP_ID=admin.example.com`、`RP_ORIGIN=https://admin.example.com`）。
- `SETUP_TOKEN`：强烈建议首次上线时设置引导口令；在 `/admin/setup` 建完账号后清空该行（保留 `SETUP_TOKEN=`）并执行 `docker compose up -d api`。
- 高级项 `APP_ENV=production`、`CORS_ORIGINS=`、`API_DOCS_ENABLED=`、`EXPOSE_ERROR_DETAIL=`、`LOG_TO_FILE=` 与 `MEILI_ENABLED=false` 在模板中已配好，按需保持默认即可；若启用搜索，设 `MEILI_ENABLED=true` 并填写同一份 `MEILI_MASTER_KEY`。

### 第 4 步：获取镜像并启动服务

按服务器网络环境二选一（`ghcr.io` 在线拉取，或本地打包/导出后上传导入）：

#### 方式 1：服务器直接从 GHCR 拉取（适合服务器可直连 `ghcr.io`）

确认 CI / `Docker Publish` 工作流已在 GitHub Actions 成功推送最新镜像后：

```bash
cd /opt/qingci-web

# 若仅使用外部 MySQL，且不启用 Meilisearch：
docker compose pull
docker compose up -d

# 若使用 Compose 内嵌 MySQL 8.4（与可选 Meilisearch）：
docker compose --profile db pull
docker compose --profile db up -d
# 若同时启用 Meilisearch，增加 `--profile search`
```

#### 方式 2：本地导出/构建镜像并上传服务器导入（适合国内服务器、离线环境或本地自建镜像）

##### 关于「单文件合包」（`qingci-web-images-<版本>.tar.gz`）

本地导出的 `qingci-web-images-<版本>.tar.gz` 是一个标准的 **`docker-archive` 多镜像合包**（单文件同时封装了 `ghcr.io/luoqingciya/qingci-web-api:<版本>` 与 `ghcr.io/luoqingciya/qingci-web-web:<版本>` 两个镜像及其 `RepoTags` 与 `manifest.json`）：

- **直接整包导入**：在服务器只需执行一次 `docker load -i qingci-web-images-<版本>.tar.gz`，Docker 会**自动解压流式读取并同时载入 `api` 与 `web` 两个镜像**。
- **切勿手动 `tar -xzf` 解压**：`docker load -i` 原生支持 `.tar.gz`，手动解开只会得到裸层文件和 `manifest.json`，无法直接运行。
- **内嵌依赖镜像说明**：`qingci-web-images-<版本>.tar.gz` 默认仅包含应用自身的 `api` 与 `web` 两个镜像；若服务器完全离线且要启用 Compose 内嵌 `--profile db` / `--profile search`，需另行将 `mysql:8.4`、`getmeili/meilisearch:v1.12` 一并打包或单独 `docker save` 导入。

##### 服务器最小文件清单（不克隆源码时）

若走本地上传且服务器不拉 Git 仓库，`/opt/qingci-web/` 只需要以下文件（其余源码、Rust/Node 构建环境均已在镜像内完成）：

```text
/opt/qingci-web/
├── docker-compose.yml           # 编排文件
├── docker-setup.sh              # 交互式配置向导（推荐传上并执行）
├── .env                         # 由向导生成或从 .env.example 复制（唯一的配置文件）
├── docker-compose.override.yml  # 可选，若接入已有外部网络由向导自动生成
└── backend/
    └── data/                    # 静态只读挂载空目录（向导会自动建，或手动 mkdir -p）
```

在开发机一次性准备配置工具并传到服务器 `/opt/qingci-web/`：

```bash
ssh root@<服务器IP> "mkdir -p /opt/qingci-web/backend/data"
scp docker-compose.yml docker-setup.sh .env.example root@<服务器IP>:/opt/qingci-web/
```

> 然后登录服务器完成上述「第 2 步」直接运行 `chmod +x docker-setup.sh && ./docker-setup.sh`（或按第 2–3 步手动复制修改 `.env`），务必确认 `IMAGE_TAG` 与本地导入标签（例如 `v1.0.0`）一致。后续直接运行 `docker compose up -d --no-build` 即可匹配本地已导入镜像，避免因为默认回落到 `latest` 而尝试联网拉取。

##### 步骤 A：在开发机导出单文件镜像合包（如已有导出包可跳过此步）

**1) 准备与服务器同架构的镜像（多数云服务器为 `linux/amd64`）：**

- **选项 1（从 GHCR 拉取转运，支持 `docker` 或 rootless `podman`）**：
  ```bash
  export IMAGE_TAG=v1.0.0   # 建议使用具体版本标签（如 v1.0.0 或 sha-55f9044），避免 latest 混淆

  # 若使用 Docker：
  docker pull --platform linux/amd64 ghcr.io/luoqingciya/qingci-web-api:${IMAGE_TAG}
  docker pull --platform linux/amd64 ghcr.io/luoqingciya/qingci-web-web:${IMAGE_TAG}

  # 若本机未加 docker 组而使用 rootless Podman：
  podman pull --platform linux/amd64 ghcr.io/luoqingciya/qingci-web-api:${IMAGE_TAG}
  podman pull --platform linux/amd64 ghcr.io/luoqingciya/qingci-web-web:${IMAGE_TAG}
  ```
- **选项 2（完全不走 GHCR，直接在开发机源码构建）**：
  ```bash
  export IMAGE_TAG=local-$(date +%Y%m%d)
  # 若开发机与服务器同架构（如 x86_64 Linux）：
  IMAGE_TAG=${IMAGE_TAG} docker compose build
  # 若为 Apple Silicon (ARM64) 等跨架构构建到 x86_64 服务器，改用 buildx：
  docker buildx build --platform linux/amd64 -t ghcr.io/luoqingciya/qingci-web-api:${IMAGE_TAG} ./backend --load
  docker buildx build --platform linux/amd64 -t ghcr.io/luoqingciya/qingci-web-web:${IMAGE_TAG} -f frontend/Dockerfile . --load
  ```

**2) 打包成单个 `.tar.gz` 并验证内部标签：**

```bash
# 如服务器同样离线且使用 `--profile db` / `--profile search`，可先拉取对应平台后追加到下方 save 命令末尾：
#   mysql:8.4  getmeili/meilisearch:v1.12

# 使用 Docker 导出（多镜像合并为标准 docker-archive）：
docker save \
  ghcr.io/luoqingciya/qingci-web-api:${IMAGE_TAG} \
  ghcr.io/luoqingciya/qingci-web-web:${IMAGE_TAG} \
  | gzip > qingci-web-images-${IMAGE_TAG}.tar.gz

# 若使用 Podman 导出（必须加 `-m --format docker-archive`，确保单文件同时保留两个镜像的 RepoTags）：
podman save -m --format docker-archive \
  ghcr.io/luoqingciya/qingci-web-api:${IMAGE_TAG} \
  ghcr.io/luoqingciya/qingci-web-web:${IMAGE_TAG} \
  | gzip > qingci-web-images-${IMAGE_TAG}.tar.gz

# 生成校验文件并检查归档内包含的 RepoTags：
sha256sum qingci-web-images-${IMAGE_TAG}.tar.gz > qingci-web-images-${IMAGE_TAG}.tar.gz.sha256
tar -xzOf qingci-web-images-${IMAGE_TAG}.tar.gz manifest.json | grep -o '"ghcr.io/[^"]*"'
```

##### 步骤 B：上传服务器、导入并启动

**1) 上传镜像合包与校验文件：**

```bash
scp qingci-web-images-${IMAGE_TAG}.tar.gz{,.sha256} root@<服务器IP>:/tmp/
```

**2) 在服务器校验完整性、一次导入两个镜像并检查标签：**

```bash
cd /tmp
sha256sum -c qingci-web-images-${IMAGE_TAG}.tar.gz.sha256
# 确认输出：qingci-web-images-v1.0.0.tar.gz: OK

docker load -i qingci-web-images-${IMAGE_TAG}.tar.gz
# 正常会同时输出两行 Loaded image:
#   Loaded image: ghcr.io/luoqingciya/qingci-web-api:v1.0.0
#   Loaded image: ghcr.io/luoqingciya/qingci-web-web:v1.0.0

docker images | grep qingci-web
rm -f /tmp/qingci-web-images-${IMAGE_TAG}.tar.gz*
```

**3) 以本地已导入镜像启动（不拉取、不重编）：**

```bash
cd /opt/qingci-web
# 确认根目录 .env 中已写好 IMAGE_TAG=v1.0.0（或临时通过前缀传参），再执行 --no-build 启动：
docker compose up -d --no-build
# 若启用内嵌数据库或搜索，附加 `--profile db` / `--profile search`：
# docker compose --profile db up -d --no-build
```

> **关于 Web 面板导入的说明**：若使用 1Panel / Portainer 等 Docker Web 面板，其「镜像 → 导入镜像」在部分版本只适配单镜像 tar 包，导入多镜像合包可能会报错或只识别其中一个标签；**建议直接在服务器终端执行 `docker load -i`**（100% 原生支持多镜像合包），导入成功后在 1Panel 的「容器 → 镜像」列表即可看到这两个镜像，容器仍按 `docker-compose.yml` 编排启动，不依赖 1Panel 的 Python 运行环境。

等待容器进入 `healthy` 状态并检查加速扩展状态：

```bash
docker compose ps
docker compose logs --tail 80 api
curl -sS http://127.0.0.1:8080/nginx-health
curl -sS http://127.0.0.1:8080/api/health
```

`GET /api/health` 返回中应包含 `"accel": {"backend": "rust", "rust_available": true, ...}`，确认 Rust 原生扩展已正常启用。

---

## 三、外层 HTTPS 反向代理接入

`web` 容器默认监听 `127.0.0.1:8080`，已内置安全头、CSP、gzip、前端路由回退与 `/uploads/proctor/` 404 隔离，宿主机反代只需完成 **TLS 终结 + 根域跳转 + 透传原始 `Host` / `X-Forwarded-Proto` / `X-Real-IP`** 即可。

### 站点域名规划

- `example.com`：301 重定向至 `https://www.example.com$request_uri`
- `www.example.com`、`blog.example.com`、`share.example.com`、`admin.example.com`、`exam.example.com`：全部反代至 `http://127.0.0.1:8080`

以 Caddy（或宿主机 Nginx）为例：

```caddyfile
example.com {
    redir https://www.example.com{uri} permanent
}

www.example.com, blog.example.com, share.example.com, admin.example.com, exam.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

若外层使用 Nginx，务必透传协议头与客户端真实 IP，否则后台写接口的同源 CSRF 校验与监考 IP 记录会读取到 `http` 或反代自身 IP：

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Host              $http_host;
    proxy_set_header X-Real-IP         $remote_addr;
    proxy_set_header X-Forwarded-For   $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    client_max_body_size 20m;
}
```

> `deploy/docker/nginx.conf` 已通过 `map $http_x_forwarded_proto $forwarded_proto` 与 `$real_client_ip` 自动继承外层反代传来的协议与真实 IP。

---

## 四、首次初始化与后台定时任务

1. 打开 `https://admin.<域名>/setup` 完成单账号初始化（用户名 + ≥ 10 位密码 + 必绑首枚 Passkey + 可选 TOTP；如配置了 `SETUP_TOKEN` 需输入口令）。
2. 初始化完成后，编辑 `/opt/qingci-web/.env` 清空 `SETUP_TOKEN`（保留 `SETUP_TOKEN=`），再执行 `docker compose up -d api` 使配置生效。
3. 若启用了 Meilisearch，执行一次全量索引构建：
   ```bash
   docker compose exec api python -m app.cli rebuild-search
   ```
4. 在宿主机配置 `crontab` 定期调用容器内运维 CLI 与数据库备份（备份方案见 [`backup-restore.md`](backup-restore.md)）：
   ```cron
   0 3 * * * docker compose -f /opt/qingci-web/docker-compose.yml exec -T api python -m app.cli purge-sessions >/dev/null 2>&1
   15 3 * * * docker compose -f /opt/qingci-web/docker-compose.yml exec -T api python -m app.cli purge-snapshots --days 30 >/dev/null 2>&1
   0 9 * * * docker compose -f /opt/qingci-web/docker-compose.yml exec -T api python -m app.cli notify-todo-due --tz-offset -480 >/dev/null 2>&1
   ```

---

## 五、常规发版与版本回滚

### 常规升级

1. 本地提交并推送至 `main` 验证 `CI` 通过后，按需打版本标签推送以触发 `Docker Publish` 构建镜像（如 `git tag v1.0.1 && git push origin v1.0.1`），或在 GitHub Actions 页面手动触发 `Docker Publish`（`workflow_dispatch`）；若走本地自建则直接本地构建新 tag 镜像。
2. 升级前先备份数据库（见 [`backup-restore.md`](backup-restore.md)）。
3. 更新服务器镜像并平滑重建容器（`uploads_data` 卷自动保留）：
   - **在线拉取 GHCR**：
     ```bash
     cd /opt/qingci-web
     # 若启用了内嵌 db / search，请携带对应 --profile 参数
     docker compose pull
     docker compose up -d
     ```
   - **本地导出上传**：重复「[第 4 步方式 2](#第-4-步获取镜像并启动服务)」，使用新版本 `IMAGE_TAG`（建议每次升级递增或使用 `sha-<commit>`）导出 `.tar.gz` 上传并 `docker load -i`，随后执行：
     ```bash
     cd /opt/qingci-web
     IMAGE_TAG=<新版本标签> docker compose up -d --no-build
     ```
4. 验证健康与迁移状态：
   ```bash
   docker compose exec api alembic current
   docker compose exec api alembic check
   curl -sS http://127.0.0.1:8080/api/health
   ```

### 秒级回滚

每次由 GitHub Actions 推送（或本地按约定打标）的镜像均附带 `sha-<7位提交哈希>`、`v*` 或自定义版本号。回滚无需重新编译：

1. 若涉及数据库破坏性迁移，先停 `api` 并按 [`backup-restore.md`](backup-restore.md) 恢复升级前库备份，或执行 `docker compose exec api alembic downgrade -1`。
2. 在根目录 `.env` 中将 `IMAGE_TAG` 设为上一可用版本的 `sha-<commit>` / `vX.Y.Z`（或临时指定前缀环境变量）：
   - **在线拉取环境**：
     ```bash
     IMAGE_TAG=sha-xxxxxxx docker compose pull
     IMAGE_TAG=sha-xxxxxxx docker compose up -d
     ```
   - **本地上传 / 离线环境**：若旧版本镜像仍在宿主机（`docker images` 可见），直接执行下面命令切换回旧容器；若已清理则先对归档 `.tar.gz` 执行一次 `docker load -i`：
     ```bash
     IMAGE_TAG=sha-xxxxxxx docker compose up -d --no-build
     ```

### 在目标服务器直接从源码构建运行（可选，不走 GHCR）

若服务器本身保留了完整代码仓库且性能充足，也可跳过 GHCR 推送与本地上传，直接在目标服务器本地构建并启动：

```bash
docker compose build
docker compose up -d
```

---

## 附录 A：常见故障排查

| 现象 | 常见原因 | 处理方式 |
| --- | --- | --- |
| `api` 容器不断重启 | `DATABASE_URL` 连通失败、`.env` 必填项缺失或用了 `.env.dev` 默认密钥、Alembic 迁移报错 | `docker compose logs --tail 100 api` 查看精确异常；核对 `/opt/qingci-web/.env` 与数据库网络 |
| `Passkey` 报 `SecurityError` 或写接口 403 CSRF | 外层 HTTPS 反代未正确透传 `Host` 或 `X-Forwarded-Proto`，或 `RP_ID` / `RP_ORIGIN` 拼写与浏览器不一致 | 核对反代头与 `.env` 中 `RP_ID` / `RP_ORIGIN`，修改后 `docker compose up -d api` |
| `/api/health` 中 `rust_available` 为 `false` | 使用了旧版或非标准本地镜像未编入 `qingci_accel` | 检查 `backend/Dockerfile` 构建日志，或重新执行 `docker compose pull` / `docker compose build api` |
| 上传图片或导出返回 502 / 413 | 文件超过 20MB 限制，或外层反代 `client_max_body_size` 小于 `deploy/docker/default.conf` 的 `20m` | 同步调大外层反代请求体限制并重载反代 |
| 修改 `.env` 后未生效 | 仅执行了 `docker compose restart`（不会重载 `env_file` 与环境变量） | 必须执行 `docker compose up -d` 让 Compose 重建容器应用新配置 |
| 本地导入后 `compose up` 仍试图拉网报错 | `.env` 未设 `IMAGE_TAG`（默认去找 `latest`，但导入的是 `v1.0.0`），或误执行了 `docker compose pull` | 用 `docker images \| grep qingci-web` 核对实际标签，写入 `/opt/qingci-web/.env` 的 `IMAGE_TAG=`，改用 `docker compose up -d --no-build` |
| 容器启动报 `exec format error` | 导出/构建镜像时架构与服务器不一致（如 Mac ARM64 直接 `save` 后传到 x86_64 服务器） | 重新按 `linux/amd64` 拉取或用 `docker buildx build --platform linux/amd64 ... --load` 构建并导出 |

## 附录 B：All-in-One 单镜像部署（推荐脱离 1Panel）

仓库根目录提供 `Dockerfile.allinone`，单镜像内置 **Nginx + MySQL 8.4 + Rust 统一网关（`qingci-gateway`）+ FastAPI**，只需挂载单个持久化卷 `/data` 即可开箱即用：

```bash
docker build -f Dockerfile.allinone -t qingci-web-allinone:local .
docker run -d --name qingci-web --restart unless-stopped \
  -p 80:80 -p 443:443 \
  -v qingci_data:/data \
  -e SITE_DOMAIN=example.com \
  qingci-web-allinone:local
```

- **持久化目录结构（`/data`）**：`mysql/`（内嵌 MySQL 数据）、`uploads/`（站点上传）、`certs/`（证书与动态 Nginx 片段 `.runtime.env` / `.ip-blacklist.txt` / `.proxy-rules.tsv` / `.static-sites.tsv` / `.redirects.tsv`）、`sites/`（托管静态网站）、`drops/`（文件中转临时文件）、`logs/`（统一轮转日志）。
- **自动热重载与安全**：后台保存证书、Nginx 安全规则、反代规则（支持 `auth_request` 统一 SSO）、静态站点独立域名或重定向规则时，均通过 `sudo -n /usr/local/bin/qingci-reload-nginx` 生成配置、执行 `nginx -t` 校验（失败自动回滚）并平滑重载。
- **关键环境变量**：`CERT_DIR`（默认 `/data/certs`）、`SITES_DIR`（默认 `/data/sites`）、`DROPS_DIR`（默认 `/data/drops`）、`EMBEDDED_MYSQL`（默认 `true`）、`MYSQL_BUFFER_POOL_SIZE`（默认 `256M`）。

## 附录 C：传统宿主机脚本兼容说明

仓库仍保留 `release.sh`、`deploy.sh` 与 `deploy/openresty/` 供无 Docker Compose 场景或参考宿主机 OpenResty 头配置使用；标准生产环境请优先采用 All-in-One 单镜像或 Docker Compose + GHCR 流程。
