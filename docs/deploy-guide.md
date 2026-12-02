# 部署指南

本指南覆盖首次上线、常规发版、回滚与常见故障排查。上线核对清单见 [`launch-checklist.md`](launch-checklist.md)，灾备策略见 [`backup-restore.md`](backup-restore.md)。

## 部署架构与前置约定

```text
开发机 (Linux + Node 20+ + Python 3.11+)     服务器 (1Panel MySQL + Python 3.14 容器 + OpenResty)
─────────────────────────────────────────     ──────────────────────────────────────────────────
./release.sh                                  /opt/qingci-web/          ← 发布包解压目录
  ├─ 后端测试 + 前端 type-check/test            ├─ backend/             ← 挂载为容器工作目录 /app
  ├─ 构建 frontend/dist                         │   ├─ .env             ← 手工填写（不进发布包）
  └─ 打 .tar.gz + .sha256                       │   └─ uploads/         ← 用户数据（升级需保留）
                                                └─ frontend/dist/       ← OpenResty 只读挂载直服
scp ────────────────────────────────────────▶ 第 6 步解包 → 第 7–8 步配 .env → 第 9–10 步起容器
                                              → 第 11–12 步配 OpenResty → 第 13–14 步初始化与定时任务
```

- **不可变发布包**：服务器不需要 Git、Node、Python 解释器或 `.venv`；前端在开发机构建，后端依赖与数据库迁移由 1Panel Python 容器启动命令完成。
- **开发机前提**（仅打包机首次准备）：Node 20+（`cd frontend && npm ci`）、Python 3.11+（`requirements-dev.txt`，用于跑打包门禁）、`bash 4+` / `rsync` / `tar` / `sha256sum`（非 Linux 可用 WSL2）。

---

## 一、服务器准备（第 1–3 步）

### 第 1 步：安装基础组件

在 1Panel 应用商店安装 **MySQL 8.0+** 与 **OpenResty**（可选装 **Meilisearch**；不装则在 `.env` 设 `MEILI_ENABLED=false`）。确认 1Panel「容器」列表中 MySQL 与 OpenResty 均为 `Running`。

### 第 2 步：建库并记录 MySQL 容器地址

在 1Panel「数据库 → MySQL」新建数据库与专用用户（或进入 MySQL 终端执行建库）：

```sql
CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
```

查询 MySQL 容器 IP（第 7 步写 `DATABASE_URL` 用；也可以直接使用同网络下的容器名，重建容器后名字不变）：

```bash
docker inspect 1Panel-mysql-xxxx --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}'
```

> 后端运行在独立容器内，`127.0.0.1` 指向后端容器自身，`host.docker.internal` 在 Linux 1Panel 下无默认解析，因此主机位必须填 **MySQL 容器 IP 或容器名**。

### 第 3 步：规划部署目录

```bash
mkdir -p /opt
```

部署完成后 `/opt` 下会保留 `/opt/qingci-web`（当前运行版本）与 `/opt/qingci-web-prev`（上一版，供秒级回滚）。

---

## 二、打包与上传（第 4–6 步）

### 第 4 步：在开发机打包

```bash
cd /path/to/qingci-web
./release.sh                 # 跑门禁 → 构建 frontend/dist → 生成发布包
# 常用参数：--no-frontend（未改前端时跳过构建） / --skip-checks / --out <目录>
```

产物输出到 `release/`：`qingci-web-<版本>-<时间>.tar.gz`、`.sha256` 校验文件以及同内容固定副本 `qingci-web-latest.tar.gz` 与 `qingci-web-latest.tar.gz.sha256`（`release.sh` 在跑门禁前自动执行 `npm ci` 确保锁依赖同步）。包内包含 `backend/app`、`backend/alembic`、`backend/requirements.lock`、`frontend/dist`、`deploy/` 与脚本；刻意排除 `.env`、`.env.dev`、`.venv/`、`node_modules/`、`frontend/src`、`uploads/`、`logs/`、`.backups/` 与 `.git/`。

### 第 5 步：上传到服务器并校验

```bash
scp release/qingci-web-latest.tar.gz{,.sha256} root@<服务器IP>:/tmp/
ssh root@<服务器IP> "cd /tmp && sha256sum -c qingci-web-latest.tar.gz.sha256"
# 确认输出：qingci-web-latest.tar.gz: OK
```

### 第 6 步：首次解包到 `/opt/qingci-web`

```bash
cd /opt
tar -xzf /tmp/qingci-web-latest.tar.gz
NEW=$(ls -dt qingci-web-* | grep -v '^qingci-web-prev$' | head -1)
mv "$NEW" qingci-web
cd qingci-web && chmod +x deploy.sh release.sh

# 验证关键产物在位
ls /opt/qingci-web/deploy.sh /opt/qingci-web/backend/requirements.lock /opt/qingci-web/frontend/dist/index.html
```

> 此步仅适用于**首次部署**；后续升级请按「[第 15 步：常规发版](#第-15-步常规发版)」保留旧目录与 `uploads/`。

---

## 三、配置后端 `.env`（第 7–8 步）

### 第 7 步：生成并填写 `backend/.env`

```bash
cd /opt/qingci-web && ./deploy.sh --first-run
```

脚本会从 `.env.example` 生成权限为 `600` 的 `backend/.env` 后中止。编辑 `/opt/qingci-web/backend/.env` 填写核心字段：

```ini
APP_ENV=production
SECRET_KEY=<python3 -c "import secrets; print(secrets.token_urlsafe(48))">
FERNET_KEY=<python3 -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())">
DATABASE_URL=mysql+asyncmy://qingci_web:<密码>@<MySQL容器IP或容器名>:3306/qingci_web
RP_ID=admin.<你的域名>
RP_ORIGIN=https://admin.<你的域名>
SITE_DOMAIN=<你的域名>
SETUP_TOKEN=<openssl rand -hex 16>
MEILI_ENABLED=false
MEILI_MASTER_KEY=<若启用搜索，请与 Meilisearch 启动参数一致且勿用 .env.dev 默认值>
CORS_ORIGINS=
LOG_TO_FILE=
```

填写要点：

- **密码转义**：`DATABASE_URL` 密码中的 `@ : / ? #` 必须做百分号转义（如 `@` → `%40`）。
- **禁止沿用开发密钥**：`APP_ENV=production` 下若 `SECRET_KEY`、`FERNET_KEY` 或（开启搜索时的）`MEILI_MASTER_KEY` 仍等于 `.env.dev` 默认值，应用会拒绝启动（`MEILI_ENABLED=false` 时 `MEILI_MASTER_KEY` 允许留空）。`FERNET_KEY` 变更会作废已绑定 TOTP，须离线备份。
- **WebAuthn 精确匹配**：`RP_ID` 与 `RP_ORIGIN` 必须与实际访问域名逐字一致，否则浏览器报 `SecurityError`。
- **引导保护与安全默认**：设置 `SETUP_TOKEN` 可防止未建账号前被他人抢先访问 `/setup`（建完账号后从 `.env` 删除即可）；`CORS_ORIGINS` 生产留空（`.env.example` 已默认留空，各子域经 OpenResty 同域反代 `/api/`，无需 CORS）；`UPLOAD_MAX_SIZE_MB` 默认 `12`、`LOG_TO_FILE` / `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` 留空即跟随生产默认关闭；需要考生 IP 省份识别时，将离线 `ip2region_v4.xdb` 放到宿主机 `/opt/qingci-web/backend/data/`。

### 第 8 步：只读预检

```bash
cd /opt/qingci-web && ./deploy.sh --check-only
```

确认无缺失目录、缺失前端产物或无效 `DATABASE_URL` 主机告警。

---

## 四、创建并启动后端容器（第 9–10 步）

### 第 9 步：创建 1Panel Python 运行环境容器

在 1Panel「运行环境 → Python → 创建运行环境」按下表填写：

| 字段 | 填写内容 |
| --- | --- |
| 名称 / 容器名称 | `qingci-web` |
| 项目目录 | `/opt/qingci-web/backend`（容器内自动挂载为 `/app`，日志出现 `/app/...` 属正常现象） |
| 语言 / 版本 | Python `3.14`（`backend/requirements.lock` 按 3.14 精确锁定） |
| 端口映射 | **`127.0.0.1:8000` → 容器 `8000`**（严禁绑定 `0.0.0.0:8000`，防止绕过 OpenResty 拦截规则） |
| 环境变量 | 留空（统一由 `backend/.env` 读取） |
| 启动命令 | 见下方三段 `&&` 串联命令 |

```bash
pip install --no-cache-dir -i https://pypi.tuna.tsinghua.edu.cn/simple -r requirements.lock \
  && alembic upgrade head \
  && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
```

> 生产务必使用 `requirements.lock`（变动依赖后在本地用 `uv pip compile requirements.txt --python-version 3.14 -o requirements.lock` 重新生成）；uvicorn 须监听 `0.0.0.0` 供宿主机端口转发，并开启容器开机自启。

### 第 10 步：启动容器并验证健康检查

```bash
docker logs -f --tail 50 qingci-web       # 等待出现 Application startup complete
curl -sS http://127.0.0.1:8000/api/health
curl -sS http://127.0.0.1:8000/api/health/db
```

两项均返回 `code: 0`（且 `database: up`）说明后端与数据库链路正常。

---

## 五、配置 OpenResty 反向代理（第 11–12 步）

### 第 11 步：挂载目录、建站、替换 `root.conf` 与签发证书

按以下顺序操作，完整对照示例见 [`deploy/openresty/qingci-web.conf.example`](../deploy/openresty/qingci-web.conf.example)：

1. **挂载项目目录到 OpenResty 容器**（后端不提供前端页面，不挂载则全站 404）：
   1Panel「容器 → `1Panel-openresty-xxxx` → 编辑 → 挂载」添加本机目录：宿主机 `/opt/qingci-web` → 容器 `/opt/qingci-web`（权限选 **只读**）。保存后验证：
   ```bash
   docker exec 1Panel-openresty-xxxx ls /opt/qingci-web/frontend/dist/index.html
   ```
2. **创建 6 个站点**：
   - `example.com`：重定向 `301` → `https://www.example.com`；
   - `www` / `blog` / `share` / `admin` / `exam` 五个子域名：类型均选「反向代理」，目标 `http://127.0.0.1:8000`（共用同一份 `frontend/dist`）。
3. **整体替换默认 `proxy/root.conf`**：1Panel 默认 `root.conf` 含 `location ~ /` 正则，优先级高于 `/api/`、`/assets/`，**必须整体替换而非新增文件**（根域名 301 站点除外）：
   ```bash
   for sub in www blog share admin exam; do
     SITE=/opt/1panel/www/sites/${sub}.<你的域名>
     cp "$SITE/proxy/root.conf" "$SITE/proxy/root.conf.bak"
     cp /opt/qingci-web/deploy/openresty/qingci-locations.conf "$SITE/proxy/root.conf"
   done
   docker exec 1Panel-openresty-xxxx nginx -t && docker exec 1Panel-openresty-xxxx nginx -s reload
   ```
4. **申请证书与强制 HTTPS**：各站点申请 Let's Encrypt 证书并开启「强制 HTTPS」（80 → 443 跳转），防止会话 Cookie 走明文。

### 第 12 步：核对安全规则、限流与 gzip

`qingci-locations.conf` 已内置前五项关键配置，上线前仍须逐项核对：

1. **抓拍静态拒绝（最关键）**：`location ^~ /uploads/proctor/ { return 404; }` 必须位于 `/uploads/` 之前：
   ```bash
   curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp   # 必须为 404
   ```
2. **真实客户端 IP**：`/api/` 转发带 `X-Real-IP` 与 `X-Forwarded-For`（口径见 [`dev-guide.md`](dev-guide.md)「IP」一节）。
3. **入口不缓存**：`location = /index.html` 配 `Cache-Control "no-cache, must-revalidate"`，避免发版后引用已删旧 hash 资源白屏。
4. **`/uploads/` CSP 沙箱**：携带 `Content-Security-Policy "default-src 'none'; style-src 'unsafe-inline'; sandbox"` 作为 SVG 第二道防线。
5. **安全响应头**：Nginx `add_header` 不向下层继承，故各带 `add_header` 的 `location` 均已 `include` `qingci-security-headers.conf`（与 HTML 入口的 `qingci-csp.conf`）。
6. **网关限流（建议启用）**：OpenResty 主配置 `http { }` 内加入 `include /opt/qingci-web/deploy/openresty/qingci-limits.conf;`，各站点 `server { }`（`qingci-locations.conf` 之后）加入 `include /opt/qingci-web/deploy/openresty/qingci-locations-limits.conf;`（仅限流 5 个凭据校验入口，避免误伤 `/api/auth/me` 与考场同 IP 考生），重载前跑 `nginx -t`。
7. **开启 gzip**（首访性能关键，入口 JS 约 25KB 可压至 ~9KB；指令不能写进 location 片段）：在 OpenResty `http {}` 或各站点 `server {}` 块内添加：
   ```nginx
   gzip on;
   gzip_min_length 1k;
   gzip_comp_level 5;
   gzip_types text/plain text/css application/javascript application/json image/svg+xml application/wasm;
   gzip_vary on;
   ```
   验证：`curl -sI -H 'Accept-Encoding: gzip' https://admin.<域名>/ | grep -i content-encoding`。

---

## 六、初始化与计划任务（第 13–14 步）

### 第 13 步：首次账号初始化与验收

1. 打开 `https://admin.<域名>` 自动跳转 `/setup`，填入 `SETUP_TOKEN`（若有）、设置密码、绑定首枚 Passkey、按需绑定 TOTP 并**离线保存一次性恢复码**；完成后从 `backend/.env` 删除 `SETUP_TOKEN` 并 `docker restart qingci-web`。
2. 进后台「站点设置」完善站点信息；若启用 Meilisearch，执行一次全量索引：
   ```bash
   docker exec qingci-web python -m app.cli rebuild-search
   ```
3. 按 [`launch-checklist.md`](launch-checklist.md) 逐项验收（包含 HTTPS 下带 Cookie 的写接口验证）。

### 第 14 步：配置备份、清理与时区说明

- **备份任务**（详见 [`backup-restore.md`](backup-restore.md)）：在 1Panel「计划任务」配置每日 03:00 备份 MySQL `qingci_web`（保留 14 份）、每周备份 `backend/uploads/`（保留 4 份）、随库备份站点反代配置；`.env` 单独离线保管，Meilisearch 索引不备份。
- **容器内清理与运维任务**（1Panel「计划任务 → Shell 脚本」，执行用户 `root`）：

| 任务 | 建议频率 | 命令 | 说明 |
| --- | --- | --- | --- |
| 抓拍保留期 | 每日一次 | `docker exec qingci-web python -m app.cli purge-snapshots --days 30` | 清理超 30 天考试抓拍 |
| 过期会话与令牌 | 每日一次 | `docker exec qingci-web python -m app.cli purge-sessions` | 清理过期会话、Passkey 挑战与二步令牌 |
| 孤儿上传巡检 | 每周一次 | `docker exec qingci-web python -m app.cli purge-orphans --force` | 首次请先不加 `--force` 核对列表；刻意不碰 `proctor/` |
| 待办到期提醒 | 每日 08:00 | `docker exec qingci-web python -m app.cli notify-todo-due` | 未配完整 SMTP 时静默跳过 |
| 搜索兜底重建 | 每日凌晨 | `docker exec qingci-web python -m app.cli rebuild-search` | 仅启用 Meilisearch 时需要 |

- **容器时区说明**：容器默认为 UTC 不影响业务——业务时间一律由应用写入显式 UTC，日志时间由 `LOG_TIMEZONE`（默认 `Asia/Shanghai`）自行转换，无需强行修改容器 `TZ`。

---

## 七、常规发版（第 15 步）

### 第 15 步：按改动范围选择升级路径

| 改动范围 | 路径 | 说明 |
| --- | --- | --- |
| 仅 `frontend/` | **15.1 纯前端升级** | 直接替换宿主 `frontend/dist`，不重启容器、不备份库 |
| 含 `backend/`、`requirements*` 或迁移 | **15.2 全量升级** | `./release.sh` → 迁移 `.env` 与 `uploads` → `./deploy.sh` → `docker restart qingci-web` |

#### 15.1 纯前端升级

```bash
# 开发机
cd /path/to/qingci-web/frontend && npm run build
cd dist && tar -czf /tmp/qingci-dist.tar.gz . && scp /tmp/qingci-dist.tar.gz root@<服务器IP>:/tmp/

# 服务器
cd /opt/qingci-web/frontend
mkdir -p dist.new && tar -xzf /tmp/qingci-dist.tar.gz -C dist.new
mv dist "dist.bak.$(date +%Y%m%d_%H%M%S)" && mv dist.new dist
```

#### 15.2 含后端或迁移升级

```bash
# 开发机：./release.sh && scp release/qingci-web-latest.tar.gz{,.sha256} root@<服务器IP>:/tmp/
# 服务器：校验后解包覆盖
cd /tmp && sha256sum -c qingci-web-latest.tar.gz.sha256
cd /opt && tar -xzf /tmp/qingci-web-latest.tar.gz
NEW=$(ls -dt qingci-web-* | grep -v '^qingci-web-prev$' | head -1)

cp qingci-web/backend/.env "$NEW/backend/.env"
cp -r qingci-web/backend/uploads "$NEW/backend/uploads"
[ -d qingci-web/backend/data ] && cp -r qingci-web/backend/data "$NEW/backend/data"

rm -rf qingci-web-prev
mv qingci-web qingci-web-prev && mv "$NEW" qingci-web
cd qingci-web && chmod +x deploy.sh release.sh
./deploy.sh                    # 预检 + 自动备份数据库到 .backups/（含 14 份轮转）
docker restart qingci-web      # 自动安装 requirements.lock → alembic upgrade head → uvicorn
```

`deploy.sh` 常用参数：`--first-run`（首次生成 `.env`）、`--check-only`（只读预检）、`--no-backup`（跳过备份，不建议）。若目录 `/opt/qingci-web/.backups/` 需保留长期历史，升级时可一并迁入或定期归档。

---

## 八、回滚与日常运维（第 16 步）

### 第 16 步：秒级回滚与日常命令

**代码回滚（无需重建容器）**：

```bash
cd /opt && docker stop qingci-web
mv qingci-web qingci-web-broken && mv qingci-web-prev qingci-web
docker start qingci-web
```

若本次发版包含数据库迁移，停容器前执行 `docker exec qingci-web alembic downgrade -1` 或按 [`backup-restore.md`](backup-restore.md) 从 `.backups/` 恢复迁移前备份，再重启容器并用 `GET /api/health`、`GET /api/health/db` 与 `alembic current` 复核。

**日常容器与日志命令**：

```bash
docker restart qingci-web                  # 重启并重新执行「装依赖 → 迁移 → uvicorn」
docker logs -f --tail 100 qingci-web       # 生产默认日志出口（含应用日志与未捕获崩溃栈）
docker ps --filter name=qingci-web --format '{{.Status}}\t{{.Ports}}'
```

> 生产默认 `LOG_TO_FILE` 留空，日志由 Docker 收集轮转，不再写入 `backend/logs/app.log`（仅显式设 `LOG_TO_FILE=true` 时落盘）。`backend/manager.sh` 仅供本地开发使用。

---

## 附录 A：常见故障排查

| 现象 | 常见原因 | 处理方式 |
| --- | --- | --- |
| 容器反复重启（`Restarting`） | 启动命令被截断 / `DATABASE_URL` 主机错 / `.env` 缺项 / 迁移冲突 / 8000 端口被占 | 执行 `docker logs --tail 80 qingci-web` 看末尾报错，对应回第 7 / 9 / 16 步处理 |
| `ValidationError for Settings` | `backend/.env` 不存在，或必填项留空 / 生产用了 `.env.dev` 默认密钥 | 检查 `/opt/qingci-web/backend/.env` 与容器 `pwd`（应为 `/app`） |
| 反代 502 / `Connection refused` | 后端容器未映射 `127.0.0.1:8000->8000` 或进程尚在装依赖启动中 | 核对第 9 步端口映射及 `curl http://127.0.0.1:8000/api/health` |
| 站点打开空白或全站 404 | 未将 `/opt/qingci-web` 挂入 OpenResty、未替换 `proxy/root.conf`、或缺 `frontend/dist` | 检查 OpenResty 容器内 `ls /opt/qingci-web/frontend/dist/index.html` 与第 11 步 |
| 报数据库连接失败 | `DATABASE_URL` 误写 `127.0.0.1` 或密码特殊字符未转义 | 改为 MySQL 容器 IP / 容器名并用 `%40` 等转义，再 `docker restart qingci-web` |
| 修改 `.env` 未生效 | 修改后未重启容器，或误改了 1Panel 容器「环境变量」栏 | 所有配置只认 `backend/.env`，改完执行 `docker restart qingci-web` |

## 附录 B：本地验证发布包（可选）

```bash
./release.sh --no-frontend
mkdir -p /tmp/pkgtest && tar -xzf release/qingci-web-latest.tar.gz -C /tmp/pkgtest
cd /tmp/pkgtest/qingci-web-* && cp /path/to/qingci-web/backend/.env.dev backend/.env
./deploy.sh --check-only
```
