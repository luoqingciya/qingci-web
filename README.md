# qingci-web

qingci-web 是单账号个人网站，包含博客、动态、服务导航、静态托管、短链、待办与笔记、考试和服务器管理。支持文章版本恢复、阅读偏好、全站搜索、后台自定义快捷操作和夜景主题。

[下载正式版本](https://github.com/luoqingciya/qingci-web/releases/latest) · [部署与升级](docs/deploy-guide.md) · [备份恢复](docs/backup-restore.md) · [AGPLv3](LICENSE)

## 快速安装

Linux amd64 服务器先安装 Docker 和 Compose 插件。从正式版部署包解压目录或对应标签的源码根目录运行。新安装推荐一体化镜像，默认启用内置搜索。已有实例请先看[升级和回退](docs/deploy-guide.md)。

```bash
bash allinone-manage.sh init
```

一体化首次部署可直接导入后台域名的证书 ZIP 或 PEM 文件。已启动但打不开 HTTPS 时，参照[首次配置 HTTPS](docs/deploy-guide.md#首次配置-https) 补装证书，无需重新初始化。

分容器安装使用 `bash docker-setup.sh --up`。仅生成配置可省略 `--up`。生产环境在 `https://admin.example.com/setup` 初始化。请将示例域名换成实际域名，先配置解析与 HTTPS。

**离线安装**需要同一版本的 `SHA256SUMS`、`-deploy.tar.gz` 工具包及 `-allinone.tar.gz` 或 `-compose.tar.gz` 镜像包。按[部署指南第三节](docs/deploy-guide.md)校验，解开工具包后运行 `bash install-offline.sh allinone init`，分容器将 `allinone` 换成 `compose`。安装脚本不联网拉取镜像。

**WebDAV 迁移**前请在后台导出密钥灾备包。缺少旧密钥时可选择[保留本站账号与凭据](docs/backup-restore.md#丢失旧密钥时恢复业务数据)，恢复文章等业务数据。

**搜索**可在“站点设置 → 备案与维护 → 全文搜索”查看引擎状态与重建索引。默认只索引公开文章和按考试隔离的题目。生活动态由 `SEARCH_INDEX_SHARES` 单独控制。关闭引擎后文章仍可用数据库检索。

## 技术栈

| 层面 | 选型 | 说明 |
| --- | --- | --- |
| Rust 统一网关与平台引擎 | Axum + SQLx + Tokio (`qingci-gateway`) | 承接公开内容、搜索与分享卡片、会话查询与退出、首页配置、动态读写、文章历史版本、工作台仪表盘、待办与笔记读写、WebSSH/SFTP、Nginx `auth_request` SSO、静态站托管、导航门户、短链、加密剪贴板、文件中转、HTTP 定时任务、健康探针与实时流量统计 |
| Rust 原生计算加速 | PyO3 + maturin (`qingci_accel`) | 加速图片压缩、SVG 消毒、文本摘要/高亮、考试统计、证书签发（ACME DNS-01）、系统监控与备份打包 |
| Python 后端控制面 | FastAPI + SQLAlchemy 2.0 (async) + MySQL 8.4 + Alembic | 负责账号初始化与登录、Passkey/TOTP、文章编辑、考试、工作台 AI 与数据库规整、到期提醒、文件上传、索引重建、证书、运维、备份与数据库迁移 |
| 前端 | Vue 3 + Vite + TypeScript（`~5.9.x`） | 同一份 `dist` 按域名分发全部板块；支持经典首页 / 平台导航门户切换与模块开关 |
| 可选外部服务 | OpenAI 兼容 AI / SMTP | 均默认可降级或关闭，不阻塞核心功能 |
| 生产部署 | All-in-One 单镜像（`Dockerfile.allinone`）或 Docker Compose | All-in-One 内置 Nginx + MySQL 8.4 + Meilisearch 1.12.8 + Rust 网关 + FastAPI，单容器单卷（`/data`）开箱即用 |

> `asyncmy` 连接 MySQL 8 `caching_sha2_password` 依赖 `requirements.txt` 中的 `cryptography`，勿移除。

## 核心模块与访问入口

| 板块 | 生产域名 / 路由 | 本地路径 | 说明 |
| --- | --- | --- | --- |
| 首页与服务门户 | `www.<域名>`（`/portal`） | `/`、`/portal` | 经典或门户布局，支持首页挂件、服务导航及实时健康状态 |
| 博客与动态 | `blog.<域名>`、`share.<域名>` | `/blog`、`/share` | 文章/归档/搜索/XSS 防护、多图动态、图片排序、心情选择、排版预览、受模块开关控制 |
| 托管静态站点 | 独立域名或 `/s/<slug>/` | `/s/:slug/` | 列表与卡片视图、访问入口预览、Rust 解压与防越界校验，支持 SPA 回退、自动匹配 SSL、目录浏览与 SSO 保护 |
| 个人工具公开入口 | `/go/{code}`、`/p/{slug}`、`/d/{token}` | 同左 | 短链毫秒级 302、AES-256-GCM 加密剪贴板（阅后即焚）、带提取码文件中转 |
| 后台 & 运维平台 | `admin.<域名>` | `/admin` | 分为「概览 / 门户与内容 / 个人工具 / 服务托管 / 基础设施」5 大域 |
| 考试 & 刷题 | `exam.<域名>/{token}` | `/exam/:token` | 刷题、错题本、正式考试、切屏与截屏监考、统计与多格式导出 |

### 首页挂件

在「后台 → 站点设置 → 首页与页脚」分别开关时钟、每日一言和随机文章，点击保存并确认。旧站点默认显示三个挂件，全部关闭后首页不保留挂件栏。时钟和短句按访客本地时间更新，访客可手动换一句或收起挂件。收起偏好保存在当前浏览器。随机文章只从公开文章中选择，关闭文章模块或没有公开文章时会隐藏。

### 域名与路径跳转

在「后台 → 服务托管 → 重定向」管理整域名和精确路径的 301、302 跳转。建议先用 302 测试，确认后再切换为 301。详见[匹配优先级与部署条件](docs/deploy-guide.md#redirect-rules)。

## 目录结构

```text
qingci-web/
├── backend/
│   ├── app/
│   │   ├── main.py                      # 应用工厂、中间件、静态拦截与异常注册
│   │   ├── cli.py                       # 运维 CLI（账号解锁、清理抓拍/会话/孤儿、重建搜索、提醒）
│   │   ├── core/                        # 配置、异步库会话、响应、分页、CRUD、缓存、安全、日志
│   │   └── modules/                     # auth / backup / blog / exam / home / notify / ops / platform / search / share / shell / ssl / system / upload / workspace
│   ├── alembic/                         # 异步数据库迁移
│   ├── gateway/                         # qingci-gateway Rust 统一网关与个人 Web 平台引擎（Axum + SQLx）
│   ├── rust/                            # qingci_accel Rust/PyO3 加速扩展（图片/SVG/文本/统计/ACME/系统监控/备份）
│   ├── tests/                           # pytest 集成与单测
│   ├── .env.example / .env.dev          # 环境变量全量模板 / 本地开发模板
│   ├── Dockerfile                       # 多阶段构建 Rust 扩展与 Python 3.14 运行时镜像
│   ├── docker-entrypoint.sh             # 自动迁移、初始化搜索并启动网关和 uvicorn
│   ├── requirements.txt                 # 依赖声明
│   ├── requirements-dev.txt             # 开发与测试依赖（含 maturin）
│   ├── requirements.lock                # Python 3.14 精确锁定（生产镜像专用）
│   ├── pyproject.toml                   # pytest / ruff / black / mypy 配置
│   └── manager.sh                       # 仅本地开发启停（生产由 Docker Compose 接管）
├── frontend/
│   ├── Dockerfile                       # 多阶段构建前端dist并打包为 Nginx 运行时镜像
│   ├── src/                             # api / components / composables / router / stores / styles / utils / views
│   └── tests/e2e/smoke.mjs              # 无头 Chrome + CDP 虚拟认证器端到端冒烟
├── deploy/
│   ├── docker/                          # Docker Web 容器内置 Nginx 主配置、路由与安全头
│   └── openresty/                       # 历史 1Panel OpenResty 宿主机模板参考
├── .github/workflows/                   # GitHub Actions CI 门禁与 GHCR 镜像发布工作流
├── docker-compose.yml                   # 生产 Docker 编排（api + web，可选 db / search profile）
├── allinone-manage.sh                   # 一体化安装、快照、升级与索引重建
├── install-offline.sh                   # 与 Release 部署包中的 VERSION 和 IMAGES.sha256 配合
├── docker-setup.sh                      # 交互式部署配置向导（生成 .env 与外部 Docker 网络配置）
├── .env.example                         # Docker 生产环境唯一配置模板（复制为根目录 .env）
├── release.sh / deploy.sh               # 传统宿主机 tar 包发布/备份脚本（兼容保留）
└── docs/                                # 工程文档（详见 docs/README.md）
```

## 本地开发快速启动

### 1. 创建本地数据库与测试库

```bash
mysql -h 127.0.0.1 -u root -p -e "
  CREATE DATABASE IF NOT EXISTS qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
  CREATE DATABASE IF NOT EXISTS qingci_web_test DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
```

### 2. 配置并启动后端

```bash
cd backend
cp .env.dev .env                         # 按需修改 DATABASE_URL 中的账号密码
uv venv .venv --python 3.14              # 或 python3 -m venv .venv
uv pip install --python .venv/bin/python -c requirements.lock -r requirements-dev.txt
VIRTUAL_ENV="$PWD/.venv" .venv/bin/maturin develop --release -m rust/Cargo.toml
.venv/bin/python -m alembic upgrade head
.venv/bin/python -m uvicorn app.main:app --reload --port 8000
```

常用调试端点：`http://localhost:8000/docs`（Swagger UI）、`http://localhost:8000/api/health`、`http://localhost:8000/api/health/db`。

另开终端，在 `backend` 下执行 `cargo run --manifest-path gateway/Cargo.toml` 启动网关（8001）。Vite 将会话查询、首页配置、博客阅读、动态、搜索、工作台仪表盘、待办、笔记和平台请求转发给网关。开发时需同时运行两个进程，详见[路由分工](docs/dev-guide.md#rust-routes)。开发环境没有搜索实例时，在 `backend/.env` 中设置 `MEILI_ENABLED=false`。若启用，确保相关变量指向独立开发实例，再运行 `.venv/bin/python -m app.cli rebuild-search`。

### 3. 启动前端

```bash
cd frontend
npm ci                                   # 推荐 Node 22.12+
npm run dev                              # 监听 127.0.0.1:5173 并代理 /api 与 /uploads
```

> **本地必须访问 `http://localhost:5173`**（不要用 `127.0.0.1:5173`）：`.env.dev` 中 `RP_ID=localhost`、`RP_ORIGIN=http://localhost:5173`，用 IP 访问会因 WebAuthn origin 不匹配导致 Passkey 报 `SecurityError`。

首次访问 `http://localhost:5173/admin/setup` 创建单账号（密码 + 必绑 Passkey + 可选 TOTP）。之后可用 Passkey 直接登录，或密码 + TOTP（若已绑定）登录。

## 常用命令速查

| 场景 | 命令 |
| --- | --- |
| 网关与一体化镜像联调 | `bash deploy/allinone/test-rust-routes.sh qingci-web-allinone:local`（在隔离测试容器中暂停 Python，验证工作台等 Rust 路由） |
| Rust 扩展测试与检查 | `cd backend/rust && cargo fmt --check && PYO3_PYTHON="$(cd .. && pwd)/.venv/bin/python" cargo test && PYO3_PYTHON="$(cd .. && pwd)/.venv/bin/python" cargo clippy --all-targets -- -D warnings` |
| 编译安装 Rust 扩展到 venv | `cd backend && VIRTUAL_ENV="$PWD/.venv" .venv/bin/maturin develop --release -m rust/Cargo.toml` |
| 后端并行全测 | `bash backend/test-parallel.sh`（需要开发依赖、已编译的扩展和 Docker，自动创建并清理测试服务，详见[测试说明](docs/dev-guide.md#backend-tests)） |
| 无 MySQL 快测 | `cd backend && .venv/bin/pytest -m no_db` |
| 后端本地串行检查 | `cd backend && .venv/bin/ruff check app tests alembic && .venv/bin/black --check app tests && .venv/bin/mypy app && .venv/bin/pytest` |
| 前端类型、单测与构建 | `cd frontend && npm run type-check && npm run test -- --run && npm run build` |
| 浏览器 E2E 冒烟（需空库） | `cd frontend && npm run test:e2e` |
| 运维 CLI（在 `backend/` 或容器内） | `python -m app.cli {status\|unlock\|reset-password\|purge-snapshots\|purge-sessions\|rebuild-search\|purge-orphans\|notify-todo-due}` |
| 生成 Alembic 迁移 | `cd backend && .venv/bin/python -m alembic revision --autogenerate -m "描述" && .venv/bin/python -m alembic upgrade head` |
| 生成 Docker 生产配置 | `./docker-setup.sh`（交互式配置 `.env` 与 Docker 外部网络） |
| 启动生产 Docker 服务 | `docker compose pull && docker compose up -d`（详见 [`docs/deploy-guide.md`](docs/deploy-guide.md)） |

## 文档导航

### 活跃文档

| 文档 | 内容 | 适用时机 |
| --- | --- | --- |
| [`docs/README.md`](docs/README.md) | 文档索引与维护规则 | 查找对应手册时 |
| [`docs/dev-guide.md`](docs/dev-guide.md) | 架构分层、安全边界、模块实现约定与排坑规则 | 修改或新增代码前 |
| [`docs/database.md`](docs/database.md) | 迁移链表、表结构与索引约束说明 | 修改模型或写迁移时 |
| [`docs/deploy-guide.md`](docs/deploy-guide.md) | Docker Compose 部署、GitHub Actions (GHCR) 发布、外层反代与回滚全流程 | 首次部署、发版、排障 |
| [`docs/backup-restore.md`](docs/backup-restore.md) | 数据库与上传目录备份、恢复演练与验证口径 | 配置计划任务、灾备恢复 |
| [`docs/launch-checklist.md`](docs/launch-checklist.md) | 上线与版本升级逐项核对清单 | 每次正式发布前后 |

### 历史归档

- [`docs/plan.md`](docs/plan.md)：项目初始技术规划基线（历史背景参考）。
- [`docs/review-2026-11.md`](docs/review-2026-11.md)：2026-11 全项目审阅与整改台账快照。

## 开源许可

本项目代码使用 [GNU Affero General Public License v3.0](LICENSE)（`AGPL-3.0-only`）。前台页脚“源代码”指向相应版本。发布自己的修改版时，请将 `frontend/src/components/SiteFooter.vue` 中的链接更新到实际部署的对应源码。依赖及打包组件见[第三方说明](docs/third-party.md)。
