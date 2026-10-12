# qingci-web

单账号个人网站：博客、生活分享、个人工作台、考试与练习。

- **需求与设计基线**：[`docs/plan.md`](docs/plan.md)（spec of record，代码与文档冲突时以此为准）
- **后端**：FastAPI + SQLAlchemy 2.0 (async) + MySQL 8 + Alembic
- **前端**：Vue 3 + TypeScript + Vite（P2 起落地）
- **部署**：1Panel 运行环境 + OpenResty 反向代理，不额外 Docker 化

## 环境要求

| 组件 | 版本 | 说明 |
|---|---|---|
| Python | 3.11+ | 本项目开发环境实测 3.13.15 |
| Node | 20+ | 前端构建用 |
| MySQL | 8.0+ | 复用 1Panel 实例；本地实测 8.4.11 |

> MySQL 8.x 默认使用 `caching_sha2_password` 认证，`asyncmy` 需要 `cryptography` 包，
> 已写入 `requirements.txt`，请勿移除。

## 目录结构

```
qingci-web/
├── backend/
│   ├── app/
│   │   ├── main.py              # 应用工厂、中间件、异常处理注册
│   │   ├── core/                # 配置 / 数据库 / 响应 / 分页 / 异常 / 日志 / 安全
│   │   └── modules/             # 八个业务模块，路由在此挂载
│   ├── alembic/                 # 数据库迁移（异步 env.py）
│   ├── tests/                   # pytest
│   ├── uploads/                 # 上传文件（运行时生成，不入库）
│   ├── logs/                    # 应用日志（运行时生成，不入库）
│   ├── .env.example             # 全量环境变量模板
│   ├── .env.dev                 # 本地开发模板（可提交）
│   ├── requirements.txt
│   ├── requirements-dev.txt
│   ├── pyproject.toml           # pytest / ruff / black / mypy 配置
│   └── manager.sh               # 生产启停脚本
└── docs/
    ├── plan.md                  # 规划书
    ├── dev-guide.md             # 开发约定
    ├── database.md              # 表结构说明
    └── backup-restore.md        # 备份与恢复
```

## 本地开发

### 1. 准备环境变量

```bash
cd backend
cp .env.dev .env          # 或 cp .env.example .env 后逐项填写
```

`.env.dev` 中的密钥仅供本机使用；`DATABASE_URL` 里的 `CHANGE_ME` 需替换为实际密码：

```
DATABASE_URL=mysql+asyncmy://root:<你的密码>@127.0.0.1:3306/qingci_web
```

### 2. 安装依赖

```bash
cd backend
uv venv .venv --python 3.13
uv pip install --python .venv/Scripts/python.exe -r requirements-dev.txt
```

无 `uv` 时可用标准流程：

```bash
python -m venv .venv
.venv/Scripts/pip install -r requirements-dev.txt
```

### 3. 建库与迁移

```bash
mysql -h 127.0.0.1 -u root -p -e "CREATE DATABASE IF NOT EXISTS qingci_web \
  DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
cd backend
.venv/Scripts/python.exe -m alembic upgrade head
```

### 4. 启动

```bash
cd backend
.venv/Scripts/python.exe -m uvicorn app.main:app --reload --port 8000
```

| 地址 | 用途 |
|---|---|
| `http://localhost:8000/docs` | Swagger UI |
| `http://localhost:8000/api/health` | 健康检查（不访问数据库） |
| `http://localhost:8000/api/health/db` | 数据库连通性检查 |

前端在 P2 阶段接入，开发端口 5173，通过 Vite proxy 把 `/api` 转发到 `localhost:8000`。

## 常用命令

```bash
cd backend

# 测试（需先建测试库，见下）
.venv/Scripts/python.exe -m pytest

# 代码检查与格式化
.venv/Scripts/python.exe -m ruff check .
.venv/Scripts/python.exe -m black .

# 类型检查
.venv/Scripts/python.exe -m mypy app

# 生成迁移（需数据库可连）
.venv/Scripts/python.exe -m alembic revision --autogenerate -m "描述"
.venv/Scripts/python.exe -m alembic upgrade head

# 查看当前版本
.venv/Scripts/python.exe -m alembic current
```

### 测试数据库

测试会**无条件**把 `DATABASE_URL` 指向 `qingci_web_test`，确保不会写到开发库。
首次运行前先建库：

```bash
mysql -h 127.0.0.1 -u root -p -e "CREATE DATABASE IF NOT EXISTS qingci_web_test \
  DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
```

表结构由测试自动创建（`create_all`）；迁移链路由 `alembic upgrade/downgrade` 单独验证。
如需指向别的测试库，设置环境变量 `TEST_DATABASE_URL`。

## 认证（P1）

首次部署后访问 `/admin/setup`（本地 `localhost:5173/admin/setup`），流程为：

1. `POST /api/auth/setup` 创建单账号（仅当 `users` 为空）→ 立即签发会话
2. `POST /api/auth/passkey/register/begin` + `finish` 注册第一枚 Passkey
3. `POST /api/auth/totp/setup` + `confirm` 绑定 TOTP，返回 8 组恢复码（仅显示一次）

之后登录为：Passkey 断言 → 若已绑定 TOTP 则要求第二因子（TOTP 或恢复码）→ 签发会话。

| 方法 | 路径 | 鉴权 |
|---|---|---|
| GET | `/api/auth/setup/status` | 公开 |
| POST | `/api/auth/setup` | 公开（仅 `users` 为空时可用） |
| POST | `/api/auth/passkey/register/begin` / `finish` | 需登录 |
| GET | `/api/auth/passkey/credentials` | 需登录 |
| PATCH / DELETE | `/api/auth/passkey/credentials/{id}` | 需登录 |
| POST | `/api/auth/passkey/login/begin` / `finish` | 公开 |
| POST | `/api/auth/totp/setup` / `confirm` / `disable` | 需登录 |
| POST | `/api/auth/totp/verify` | 公开（需 `pending_token`） |
| POST | `/api/auth/recovery/verify` | 公开（需 `pending_token`） |
| POST | `/api/auth/recovery/regenerate` | 需登录 |
| GET | `/api/auth/me` | 需登录 |
| POST | `/api/auth/logout` | 公开（幂等） |

认证实现要点与已知权衡见 `docs/dev-guide.md`。

## 首页与站点设置（P2）

| 方法 | 路径 | 鉴权 |
|---|---|---|
| GET | `/api/home/config` | 公开（带 5 分钟进程内缓存） |
| PUT | `/api/home/config` | 需登录（更新后主动清空缓存） |
| GET | `/api/home/about` | 公开 |

`site_config` 是单行表，默认行由迁移插入；即使该行缺失，读接口也会回退到内置默认值，
不会 404。`about_content` 不随 `/config` 返回，由 `/about` 单独提供。

## 前端

Vue 3 + TypeScript + Vite + Pinia + Vue Router + Axios。

### 本地开发

需要两个终端：

```bash
# 终端 1：后端
cd backend && .venv/Scripts/python.exe -m uvicorn app.main:app --reload --port 8000

# 终端 2：前端（5173，/api 与 /uploads 代理到 8000）
cd frontend && npm install && npm run dev
```

打开 http://localhost:5173/ 。**请用 `localhost` 而非 `127.0.0.1` 访问**：
WebAuthn 的 `RP_ORIGIN` 固定为 `http://localhost:5173`，用 IP 访问会得到不匹配的 origin，
导致 Passkey 校验失败。`vite.config.ts` 已显式绑定 IPv4 回环，两种写法都能连通，
但只有 `localhost` 是正确的 origin。

### 构建与检查

```bash
cd frontend
npm run type-check   # vue-tsc --noEmit
npm run build        # 类型检查 + 产出 dist/
npm run preview      # 本地预览构建产物
```

前端约定（路由分发、API 客户端、依赖版本约束）见 `docs/dev-guide.md` 第十三节。

## 部署（1Panel）

1. 1Panel 新建库 `qingci_web`，安装 Python 3.11+ 运行环境
2. 上传代码到 `/www/wwwroot/qingci-web/`
3. `cp .env.example .env` 并填写生产变量（`APP_ENV=production`、各子域名、`RP_ID`/`RP_ORIGIN` 等）
4. 安装后端依赖并执行 `alembic upgrade head`
5. 构建前端：`cd frontend && npm ci && npm run build`，产物在 `frontend/dist/`
6. `chmod +x manager.sh && ./manager.sh start`
7. 1Panel「网站」中为各子域名创建反向代理站点，目标 `http://127.0.0.1:8000`；
   前端静态产物与 `/uploads` 由站点静态目录直服

详见 `docs/plan.md` 第十四章。

## 开发进度

| 阶段 | 内容 | 状态 |
|---|---|---|
| P0 | 骨架：分层、MySQL 连接、迁移、统一响应、分页、配置 | ✅ 已完成 |
| P1 | 认证：Passkey、TOTP、恢复码、会话 | ✅ 已完成 |
| P2 | 首页与站点设置 | ✅ 已完成 |
| P3 | 博客 | 待开始 |
| P4 | 分享 | 待开始 |
| P5 | 工作台 | 待开始 |
| P6 | 考试 | 待开始 |
| P7 | 监控与分析 | 待开始 |
| P8 | 搜索 | 待开始 |
| P9 | AI | 待开始 |
| P10 | 部署 | 待开始 |
