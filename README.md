# qingci-web

单账号个人网站：集成主页展示、博客、生活分享、个人工作台（待办 / 笔记 / AI 辅助）、在线考试（刷题、错题本、正式监考、统计与导出）与全站聚合搜索。

## 技术栈

| 层面 | 选型 | 说明 |
| --- | --- | --- |
| 后端 | FastAPI + SQLAlchemy 2.0 (async) + MySQL 8 + Alembic + Rust (`qingci_accel`) | Python ≥ 3.11（生产镜像基于 Python 3.14），热点计算由 PyO3 原生扩展加速并带纯 Python 回退 |
| 前端 | Vue 3 + Vite + TypeScript（`~5.9.x`） | 同一份 `dist` 按域名分发全部板块；自研深色设计系统 + 按需 ECharts / Highlight.js |
| 可选外部服务 | Meilisearch / OpenAI 兼容 AI / SMTP | 均默认可降级或关闭，不阻塞核心功能 |
| 生产部署 | Docker Compose（`api` + `web` 容器）+ GitHub Actions (GHCR) | 摆脱 1Panel 运行环境依赖；推送 `v*` 版本标签或手动触发自动构建发布镜像 |

> `asyncmy` 连接 MySQL 8 `caching_sha2_password` 依赖 `requirements.txt` 中的 `cryptography`，勿移除。

## 核心模块与访问入口

| 板块 | 生产域名 | 本地路径 | 说明 |
| --- | --- | --- | --- |
| 首页 | `www.<域名>`（根域 301 跳转） | `/` | 全屏大图轮播、站点配置、关于页、SEO/RSS/Sitemap |
| 博客 | `blog.<域名>` | `/blog` | 文章/分类/标签、归档、阅读量、吸顶目录与搜索分页、Markdown 双层 XSS 防护 |
| 分享 | `share.<域名>` | `/share` | 短文本 + 多图动态、心情标签筛选、纯文本渲染、与博客单向桥接 |
| 后台 & 工作台 | `admin.<域名>` | `/admin` | Passkey + 密码 + 可选 TOTP 登录、待办/笔记、AI 辅助、全站管理 |
| 考试 & 刷题 | `exam.<域名>/{token}` | `/exam/:token` | 刷题、错题本、正式考试、切屏与截屏监考、统计与多格式导出 |

## 目录结构

```text
qingci-web/
├── backend/
│   ├── app/
│   │   ├── main.py                      # 应用工厂、中间件、静态拦截与异常注册
│   │   ├── cli.py                       # 运维 CLI（账号解锁、清理抓拍/会话/孤儿、重建搜索、提醒）
│   │   ├── core/                        # 配置、异步库会话、响应、分页、CRUD、缓存、安全、日志
│   │   └── modules/                     # auth / blog / exam / home / notify / search / share / upload / workspace
│   ├── alembic/                         # 异步数据库迁移
│   ├── rust/                            # qingci_accel Rust/PyO3 加速扩展（图片压缩/SVG 消毒/文本/统计）
│   ├── tests/                           # pytest 集成与单测
│   ├── .env.example / .env.dev          # 环境变量全量模板 / 本地开发模板
│   ├── Dockerfile                       # 多阶段构建 Rust 扩展与 Python 3.14 运行时镜像
│   ├── docker-entrypoint.sh             # 自动迁移并启动 uvicorn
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
uv pip install --python .venv/bin/python -r requirements-dev.txt
.venv/bin/python -m alembic upgrade head
.venv/bin/python -m uvicorn app.main:app --reload --port 8000
```

常用调试端点：`http://localhost:8000/docs`（Swagger UI）、`http://localhost:8000/api/health`、`http://localhost:8000/api/health/db`。

### 3. 启动前端

```bash
cd frontend
npm ci                                   # 要求 Node 20+
npm run dev                              # 监听 127.0.0.1:5173 并代理 /api 与 /uploads
```

> **本地必须访问 `http://localhost:5173`**（不要用 `127.0.0.1:5173`）：`.env.dev` 中 `RP_ID=localhost`、`RP_ORIGIN=http://localhost:5173`，用 IP 访问会因 WebAuthn origin 不匹配导致 Passkey 报 `SecurityError`。

首次访问 `http://localhost:5173/admin/setup` 创建单账号（密码 + 必绑 Passkey + 可选 TOTP）。之后可用 Passkey 直接登录，或密码 + TOTP（若已绑定）登录。

## 常用命令速查

| 场景 | 命令 |
| --- | --- |
| Rust 扩展测试与检查 | `cd backend/rust && cargo fmt --check && PYO3_PYTHON="$(cd .. && pwd)/.venv/bin/python" cargo test && PYO3_PYTHON="$(cd .. && pwd)/.venv/bin/python" cargo clippy --all-targets -- -D warnings` |
| 编译安装 Rust 扩展到 venv | `cd backend && VIRTUAL_ENV="$PWD/.venv" .venv/bin/maturin develop --release -m rust/Cargo.toml` |
| 后端全套门禁 | `cd backend && .venv/bin/ruff check app tests alembic && .venv/bin/black --check app tests && .venv/bin/mypy app && .venv/bin/pytest` |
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
