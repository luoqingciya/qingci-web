# 开发约定

本手册记录现行代码遵循的架构约束、安全边界、模块实现约定与已踩坑规则。表结构详见 [`database.md`](database.md)，部署与发版见 [`deploy-guide.md`](deploy-guide.md)。

---

## 一、后端通用约定

### 1. 分层与模块边界

```text
router  →  service  →  repository  →  model
（HTTP）    （业务）      （数据访问）    （ORM）
```

| 层 | 职责 | 禁止 |
| --- | --- | --- |
| `router.py` | 参数声明、依赖注入、调 service、返回 `ok()` | 写业务逻辑、写 `try/except`、直接操作 ORM |
| `service.py` | 业务规则、事务边界、抛 `BizError` | 接触 `Request` / `Response` |
| `repository.py` | SQL / ORM 查询构造 | 写业务判断 |
| `models.py` | SQLAlchemy ORM 模型 | 写业务方法 |
| `schemas.py` | Pydantic 请求 / 响应模型 | 访问数据库 |

- **跨模块调用只走 `service` 层**，禁止直接引用其他模块的 `repository` 或 `model`。
- **不使用 ORM `relationship`**：全异步下隐式懒加载会触发 `MissingGreenlet`，关联数据由 `repository` 显式批量加载。
- 新增模块步骤：建 `app/modules/<name>/` → 在 `router.py` 声明 `APIRouter` → 注册到 `app/modules/__init__.py` 的 `ROUTERS` → 若含模型则导入到 `alembic/env.py` 并生成迁移 → 补测试。

### 2. 统一响应、错误码与 PATCH 语义

- 正常接口统一返回 `ok(data)`（信封 `{code: 0, message, data}`）；业务失败一律 `raise BizError(ErrorCode.XXX)`，由全局异常处理器转换。
- 新增错误码需同步维护 `app/core/errors.py` 的 `ErrorCode`、`DEFAULT_MESSAGES` 及必要的 `_HTTP_STATUS_OVERRIDES`。
- 部分更新优先复用 `core/crud.py` 的 `extract_patch` / `apply_patch`（基于 `model_dump(exclude_unset=True)` 区分「未传」与「显式传 `null`」）：
  - **两处例外**：`workspace.update_note` 的 `tags` 为派生字段，只用 `extract_patch`；`Exam` / `Share` 无 `updated_at` 列，调 `apply_patch` 需传 `touch_updated_at=False`。

### 3. 分页、时间与配置

- 分页统一用 `PageDep` + `paginate` + `page_response`；排序字段必须经 `params.resolve_sort(WHITELIST, default)` 白名单校验，禁止拼接用户输入。
- **业务时间一律存 naive UTC**：当前时间统一调 `core/utils.py` 的 `utc_now()` / `utc_now_naive()`，**禁用 `datetime.now()`**；响应序列化用 `to_iso8601()` 输出 `Z` 后缀，前端按浏览器本地时区渲染。
- **配置唯一入口**：所有环境变量在 `app/core/config.py` 声明，业务代码通过 `settings` 读取，**禁止在其他模块直接用 `os.getenv`**；新增配置同步更新根目录 `.env.example`（Docker 生产唯一模板）、`backend/.env.example` 与 `backend/.env.dev`。
  - `_drop_blank_env` 会丢弃 `.env` 中的留空键（如 `API_DOCS_ENABLED=`），使其安全回落到默认值，避免空串触发 `bool_parsing`。
  - `APP_ENV=production` 下强制拒绝 `.env.dev` 默认密钥（`SECRET_KEY`、`FERNET_KEY`，以及 `MEILI_ENABLED=true` 时的 `MEILI_MASTER_KEY`），且 `EXPOSE_ERROR_DETAIL`、`API_DOCS_ENABLED`、`CORS_ORIGINS`、`LOG_TO_FILE` 默认关闭或留空。
- **日志显示时区与落盘**：`core/logging.py` 按 `LOG_TIMEZONE`（默认 `Asia/Shanghai`）格式化时间，不依赖容器 `TZ`。`LOG_TO_FILE` 留空时生产关闭——`--workers 2` 下两个进程写同一文件无跨进程轮转锁，生产统一走 stderr 由 Docker 日志驱动收集。

<a id="backend-tests"></a>
### 4. 数据库会话、测试与环境注意点

#### 快速运行后端测试

在仓库根目录运行。先按 [README](../README.md) 安装 `backend/requirements-dev.txt` 中的依赖并编译 `qingci_accel`。并行脚本需要 Bash、Docker、curl、OpenSSL 和 sha256sum。

```bash
# 默认 6 个进程，独立启动临时 MySQL 与 Meilisearch，执行全部 pytest 用例
bash backend/test-parallel.sh --durations=10

# 资源受限时按需减少进程，也可以指定测试文件（相对 backend）
TEST_WORKERS=2 bash backend/test-parallel.sh tests/test_auth_totp.py

# 不启动 MySQL。未指定真实搜索服务时会跳过相关集成测试
(cd backend && .venv/bin/pytest -m no_db -ra)
```

并行脚本仅发布本机随机端口，退出时清理本次容器和临时数据。首次运行会拉取缺少的镜像并下载固定版本的 ip2region 测试库，校验 SHA-256 后存入 `backend/.pytest_cache/ip2region/`。离线运行时可提前准备 `mysql:8.4.11`、`getmeili/meilisearch:v1.12.8`，通过 `IP2REGION_XDB` 指定本地文件的绝对路径。pytest 的耗时不包含容器启动和数据下载。

直接运行 `.venv/bin/pytest` 仍为串行，使用独立测试库 `qingci_web_test`。也可用 `TEST_DATABASE_URL` 指定可清空的测试库。自行运行 `.venv/bin/pytest -n 4 --dist=worksteal` 时，需预先建立同名加 `_gw0` 至 `_gw3` 后缀的独立库并向测试账号授权。CI 在临时 MySQL 中执行 `tests/worker_databases.sql`，脚本按官方镜像的 `test` 账号准备 6 个库。不要让多个测试任务共用同一组库。

#### 隔离和覆盖范围

- pytest 根据夹具依赖自动标记 `no_db`。访问 MySQL 的测试要显式依赖 `client`、`db` 或 `_schema`，间接依赖也可以。无数据库用例跳过建表和清表，意外执行 SQL 会使测试失败。
- 每个测试进程单独创建表和临时上传、证书、日志目录。清理连接只在会话事件循环内复用。每个数据库用例前用一次查询检查全部表，按外键依赖倒序删除有数据的表中的记录。自增值不会重置，请使用接口返回的 ID。跨连接提交的变更也会被清理。
- 普通测试只降低测试进程中生成新盐的 bcrypt 成本，保留真实哈希和校验。`test_auth_bcrypt.py` 直接验证生产参数。站点配置与动态的无效输入样本位于 `gateway/tests/fixtures/invalid_public_content.json`，Rust 和 Python 共同校验 HTTP 状态与业务错误码。Python 逐项校验模型，兼容接口复用一次账号初始化。


- `get_db` 只管会话生命周期与异常回滚，**不隐式提交**；写操作由 `service` 层显式 `await db.commit()`。
- **MySQL 跨会话读取**：InnoDB 默认 `REPEATABLE READ`，测试夹具 `db` 读取 HTTP 请求刚提交的变更前需先 `await db.rollback()` 刷新快照。
- **Alembic 注意点**：
  - `alembic.ini` 注释必须保持**纯 ASCII**（避免 GBK locale 下 `configparser` 报 `UnicodeDecodeError`）。
  - `requirements.txt` 中的 `cryptography` 不可移除（`asyncmy` 连接 MySQL 8 `caching_sha2_password` 必需）。
  - `autogenerate` 生成的 `downgrade()` 会先 `drop_index` 再 `drop_table`，在 MySQL 上会因外键依赖索引报 `1553`。`downgrade()` 一律按外键依赖倒序直接写 `op.drop_table()`，写完必须实测 `alembic downgrade base && alembic upgrade head`。
- **提交前门禁**：Rust 扩展需通过 `cargo fmt --check`、`cargo test` 与 `cargo clippy --all-targets -- -D warnings`；后端需通过 `ruff check app tests alembic`、`black --check app tests`、`mypy app` 与 `pytest`；前端通过 `npm run type-check && npm test -- --run && npm run build`；遵循 Conventional Commits（`feat:` / `fix:` / `refactor:` / `docs:` / `test:` / `chore:`）。
- **Rust 原生加速扩展（`backend/rust` → `qingci_accel` + `app/core/accel.py`）**：
  - `qingci_accel` 是 FastAPI 的必需依赖，使用 PyO3 和 maturin（`abi3-py311`）构建。首次启动 FastAPI 前先将扩展安装到所用的虚拟环境。独立的 Rust 网关不经过 PyO3。
  - `app/core/accel.py` 封装图片缩放与压缩、SVG 消毒、Markdown 摘要、检索高亮、IP 归属地查询、考试判分与统计、题目导入和表格导出等功能。
  - 直连 FastAPI 的 `http://127.0.0.1:8000/api/health` 查看 `data.accel.backend` 和 `data.accel.version`。经 Nginx 或 Vite 访问同一路径时，请求由网关处理，`data.server` 为 `rust`，此时无法判断 Python 扩展是否已加载。
  - 本机执行 `cargo test` / `cargo clippy` 时需显式指定 `PYO3_PYTHON="$(cd .. && pwd)/.venv/bin/python"`，避免绑定到系统无开发库的 Python 解释器；修改 `backend/rust/` 代码后需执行 `VIRTUAL_ENV="$PWD/.venv" .venv/bin/maturin develop --release -m rust/Cargo.toml` 刷新 `.venv` 内的扩展。

---

## 二、认证与安全

### 1. 登录路径与规则

| 场景 | 流程 |
| --- | --- |
| 首次初始化 | 用户名 + 密码（≥ 10 位）→ 注册首枚 Passkey（**必需**）→ 可选绑定 TOTP（绑定时生成 8 组一次性恢复码）。设 `SETUP_TOKEN` 时请求需携带引导口令 |
| 日常登录 A（Passkey） | WebAuthn 断言通过 → 直接签发会话（Passkey 已含设备持有 + 用户验证，免除 TOTP，由 `test_passkey_login_skips_totp_even_when_bound` 固化） |
| 日常登录 B（密码） | 校验密码 → 已绑 TOTP 则返回 `pending_token`，需再过 TOTP 或恢复码；未绑 TOTP 则直接签发会话 |

### 2. Passkey（`fastapi-passkeys` Layer B）

- 不使用库自带 `Passkeys` 门面（响应结构不符合 `{code, message, data}` 规范），而是直接装配 `RegistrationService` / `AuthenticationService`。
- `SqlCredentialRepository` 对接 `passkey_credentials` 表；协议中的字符串 `user_id` 转 BIGINT 失败时按空操作处理。
- **`SqlChallengeStore`（HMAC 令牌 + DB 一次性消费）**：先由 `StatelessChallengeStore` 签发令牌（兼容 `--workers 2` 无共享内存），再将 `challenge_hash` 写入 `passkey_challenges`；`consume` 时用条件 `UPDATE ... WHERE used IS FALSE` 原子消费（`affected_rows == 0` 视为重放），验证失败路径同样调用 `mark_challenge_used` 作废并提交，顺手清理过期行。
- 策略：`UserVerification.REQUIRED`（禁止降级为 `PREFERRED`，否则丢失本地验证前提）；`SignCountPolicy.STRICT_REJECT`（若同步型 Passkey 误报克隆，可在 `app/modules/auth/passkey_store.py` 调整或用恢复码登录）。

### 3. 密码、第二因子、Step-Up 与会话

- **密码强度**（`auth/password.py` `validate_password_strength`）：采用 NIST 长度优先规则（≥ 10 位、非用户名、不在内置常见弱口令集、非纯重复/纯连续字符、首尾无空白；未接入 HaveIBeenPwned）；同时前置拦截超过 72 字节 UTF-8 上限的密码与恢复码（`bcrypt` 截断上限）。
- **防爆破计数落库**：`users.failed_login_count` 与 `locked_until` 存库（避免 `--workers 2` 计数翻倍），连续失败 5 次起锁定 30 秒并翻倍封顶 15 分钟；锁定期间正确密码、`2FA` 校验与 `require_step_up` 密码核验同样拒绝；Passkey 登录成功或 CLI 解锁时清零。
- **第二因子单次消费**（`pending_2fa_tokens`）：密码验证通过后签发高熵随机令牌并落库其 SHA-256 哈希，5 分钟有效；最多允许 **5 次** TOTP/恢复码失败尝试，超限或验证成功立即标记 `used` 作废；`claim_totp_timestep` 与 `claim_recovery_code` 以条件 `UPDATE` 原子抢占，阻止并发重放同一动态码或恢复码。
- **Step-Up 二次核验**：关闭 2FA、重发恢复码、增删 Passkey 必须调用 `require_step_up` 校验当前密码或动态码（**首枚 Passkey 注册除外**，注册第 2 枚及以上需完整二次核验；不能删除最后一枚 Passkey）。
- **会话与设备列表**：
  - Cookie 令牌落库 SHA-256 哈希；7 天滑动续期时同步更新数据库 `expires_at` 并回写响应 `Set-Cookie`（带新 `Expires` / `Max-Age`），同时受 `SESSION_MAX_AGE_DAYS = 30` 绝对生命周期约束。
  - `change_password` 成功后轮换当前设备会话令牌，并作废其余全部会话。
  - 已登录设备列表展示 `user_agent` / `ip_address` / `last_seen_at`（写入做 5 分钟节流），禁止在列表中撤销当前会话；注意区分按 token 登出的 `revoke_session` 与按 id 踢设备的 `revoke_session_by_id`。
- **密钥落库形态**：会话 / 挑战 / `pending_token` 均存 SHA-256 哈希；TOTP secret 用 `FERNET_KEY` 加密（生产变更密钥会作废已绑定 TOTP）；密码与恢复码存 bcrypt 哈希。

### 4. 运维 CLI（`app/cli.py`）

`python -m app.cli <子命令>` 支持注入 `session_factory`（供测试传 `NullPool`），密码重置默认走 `getpass` 交互输入（脚本化传 `--stdin`，不提供明文参数以防进 shell 历史）：

| 子命令 | 用途 |
| --- | --- |
| `status` / `unlock` / `reset-password` | 查看单账号状态 / 解除锁定 / 重置密码并全量踢下线 |
| `purge-snapshots [--days 30]` | 按保留期清理过期考试抓拍文件及记录 |
| `purge-sessions` | 清理过期 `sessions`、过期 `passkey_challenges` 与过期 `pending_2fa_tokens` |
| `rebuild-search` | 全量重建 Meilisearch 索引。加 `--if-missing` 在三个索引都存在时跳过 |
| `purge-orphans [--force]` | 巡检 `uploads/` 下未被引用的孤儿文件（不加 `--force` 只列出不删除；刻意不碰 `proctor/`） |
| `notify-todo-due [--tz-offset -480]` | 发送今日到期 / 已逾期待办邮件摘要（未配完整 SMTP 时静默跳过） |

---

## 三、内容、上传与工作台

### 1. 博客（`blog`）

- 分类与标签由 `repository.load_taxonomy()` 两条查询批量装载（公开详情复用 `_detail_payload_with_tags` 避免二次查询）。
- **列表列裁剪**：`repository._defer_content`（`defer(Post.content)`）让列表 / 归档 / 相邻文章 / sitemap / RSS 不拉取 `LONGTEXT` 正文；`list_published_entries` 默认带正文以供搜索全量重建。
- **状态与部分更新**：新建一律为草稿（`status=0`），草稿对未登录访客返回 404 防存在性枚举；转草稿不清空 `published_at`。`PostUpdate` 显式传 `title=null` / `content=null` 报错，`slug=null` 按标题重新生成。`_slugify()` 使用 `pypinyin.lazy_pinyin` 将中文转拼音并折叠非 ASCII 字符，纯符号标题退化为 `post` / `category` / `tag` 后接 6 位随机十六进制后缀。后台接口统一 `/admin` 前缀（公开按 `slug`，后台按 `id`），分类/标签改名或合并同步触发相关已发布文章搜索索引更新。

### 2. 统一上传（`upload`）

- **校验流水线**：`scene` 存在性 → 扩展名白名单 → `read_limited` 流式读与大小校验（取 scene 上限与 `UPLOAD_MAX_SIZE_MB` 较小值，`UPLOAD_MAX_SIZE_MB` 默认 `12`）→ 真实内容校验（Pillow 打开位图，或 `defusedxml` 解析 SVG）。
- **WebP 转换与两处有意例外**：
  1. 常规位图统一按 `IMAGE_MAX_EDGE` / `IMAGE_QUALITY` 转 WebP，并按 scene 决定是否生成 400px 缩略图；
  2. **动图 GIF 例外**：优先尝试转动态 WebP（保留帧与循环），失败时回退原样保存 GIF，以免丢失动画；
  3. **`RAW` 类型例外**：`beian_icon`（png/svg）与 `site_icon`（png/svg/ico）保持原格式，避免官方标识或浏览器 favicon 失效。
- **SVG 双层 XSS 防护与静态边界**：
  1. 落盘前经 `upload/service.py` 的 `_sanitize_svg`：使用 `defusedxml` 解析（禁 DTD/外部实体）并按白名单元素/属性重建，剥离所有 `on*` 事件属性，拒绝 `data:image/svg+xml` 载荷，阻止 `style` 中出现 `url(`，解析失败直接拒收；
  2. 下载/直服 `/uploads` 响应携带 `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox`（应用层中间件 + OpenResty 模板各一层）。
  3. `UploadsStaticHeadersMiddleware` 在响应前规范化路径分段，阻断 `/uploads//proctor/...`、`/uploads/x/../proctor/...` 与含 `..` 的路径穿越；`cleanup.remove_unreferenced` 同步校验路径位于上传根且排除 `proctor/`，并流式扫描 `Post.content`、`Note.content` 与 `Share.content` 引用。
- 带占位符的目录模板（如 `proctor_snapshot` 的 `context`）由 `_resolve_directory` 校验路径 `is_relative_to` 上传根目录，防目录穿越。

### 3. 生活分享（`share`）

- 与 `posts` 分离建表；无草稿态，发布即公开；正文按纯文本渲染（`white-space: pre-wrap`，无 `v-html`）。
- 公开时间线 `GET /api/share/shares` 支持按 `mood` 精确筛选；前端时间线心情标签支持点击切换筛选。
- 500 字边界仅为前端引导提示，后端 `MAX_CONTENT_LENGTH = 5000`；超出时经 `sessionStorage`（`qingci:handoff:post`）交接至博客编辑器。
- **单向依赖桥接**：分享转博客草稿（`POST /api/blog/admin/posts/from-share`）与文章首次发布自动发动态（仅 `published_at is None` 时触发）均落在 `blog/service.py`，保持 `blog → share` 单向调用。
- `shares` 与 `posts` 列表均以 `id` 为次级排序键（MySQL `DATETIME` 无微秒精度）。

### 4. 工作台与 AI（`workspace` / `notify`）

- 后台导航由 `App.vue` 在登录后的工作区统一挂载，新增管理页直接使用 `ContentPage area="admin"`。按 `/` 聚焦当前列表搜索，按 `Ctrl/⌘ + /` 打开全局搜索。笔记列表可用上下方向键选中、回车打开，编辑时按 `Ctrl/⌘ + S` 保存。
- 仪表盘、待办和笔记都要求登录。Rust 网关的 `src/routes/dashboard.rs` 在同一事务中用 5 次查询读取最近文章、动态、待办和笔记统计、草稿总数（`drafts_count`）、到期任务及待评卷分组。文章预览先取最近 5 篇，再关联分类与标签，避免标签多的文章挤占名额。
- 「今日到期」按客户端本地日历日判定。前端传入 `Date.getTimezoneOffset()` 对应的 `tz_offset_minutes`（范围 `[-840, 840]`，东八区为 `-480`）。仪表盘与待办列表共用 Rust 的 `workspace/todos.rs` 中的 `day_bounds()`，提醒邮件沿用 Python 的 `core/utils.py` 中的 `client_day_bounds()`。两端都按 UTC 换算本地零点到次日零点的左闭右开区间。已完成的待办不算逾期。
- 笔记正文变更且未显式传 `tags` 时，自动从正文 `#标签` 重新提取并覆盖 `notes.tags`。
- **AI 骨架与连接复用**：`AIProvider` 协议默认使用 `OpenAICompatibleProvider`（惰性复用单个 `httpx.AsyncClient` 连接池并在 `app.main` lifespan 退出时 `close_provider()`）；所有上游异常在 `AIService._call` 统一转为 `AI_UPSTREAM_ERROR`；JSON 解析依次尝试直接解析、提取代码块、提取首个 `{...}`。
- 前端 `useAI` 模块级缓存 + 并发去重，未启用或不可用时隐藏全部 AI 入口；待办解析只预填表单不自动创建；摘要/改写支持 `AbortController` 中途取消并先预览再应用（笔记插入正文开头引用块，博客填入 `summary`）。
- 交卷通知 `notify_service.exam_submitted_task` 为 `async def` 后台任务直接 `await send_exam_submitted(...)`（内部经 `asyncio.to_thread` 跑带 `ssl.create_default_context()` 的 SMTP）。

---

## 四、考试、监考与搜索

### 1. 模式隔离、入场与防泄题

- `GET /take/{token}/questions`、`POST /take/{token}/check` 与 `GET /search?type=question` 仅限 `ExamMode.PRACTICE`（正式考试调取返回 `EXAM_STATE_CONFLICT (33006)`），且响应及索引永不含 `answer` / `analysis`。
- 考试 `token` 默认 20 位去混淆随机字符（防枚举）；已结束考试入口返回 `ended: true` 供查分，查分要求同时校验 `name + student_no`，未命中返回统一防枚举提示。

### 2. 答卷会话、判分与导入

- **双凭证绑定**：`start` 下发签名 `submission_token`（同时绑定 `sid`、`eid` 与随机 `session_nonce`，密钥由 `derive_subkey(SECRET_KEY, "exam-submission")` 派生）并将 `session_nonce` 写入 `exam_submissions.session_nonce` 与 7 天 HttpOnly Cookie。保存、交卷与续考均以行锁校验 Cookie 及 `session_nonce`；未提交重复 `start` 仅在 Cookie 匹配时幂等回填作答（受 `UNIQUE(exam_id, participant_id)` 约束）；换设备或清 Cookie 需管理员调 `POST /api/exam/submissions/{submission_id}/reset-session` 解绑。
- **惰性超时与批处理**：截止时间为 `min(started_at + duration_min, exam.end_at)`；保存/提交/查分时由 `_ensure_active` 检查超时并加行锁幂等触发 `_finalize_submission`（`get_result` 对 `UNPUBLISHED` 考试拒绝访问，对已超时仍为 `IN_PROGRESS` 的答卷自动结算后放行；`settle_expired_submissions` 在 `RUNNING` / `FINISHED` 考试下按顺序结算且避免惰性加载关系；`score_answer` 拒绝 `IN_PROGRESS` 答卷，允许对已交卷答卷重改分并重算总分）。
- **判分状态机**（`exam/grading.py` 纯函数，无库依赖）：
  - 空作答优先判 0 且 `needs_manual_review=False`（避免未答题淹没待评判队列）；
  - 单选 / 多选 / 判断：精确比对，对给满分、错给 0；
  - 填空 / 代码：一致给满分，**不一致转人工评判（不直接判 0）**；
  - 简答：非空一律转人工评判；
  - 错题本客观题复习采用不依 `needs_manual_review` 的客观题专属判分（空白主观测评通过时允许自评生效）。
  - 分数汇总使用 `Decimal`，调用 `sum()` 必须传初始值 `Decimal("0")`。
- **防交卷丢分顺序**：`ExamPanel.doSubmit` 必须严格按序执行 `cancelPendingSave() → await flushSave() → await waitForSaves() → await stopProctor() → submit`，并在保存触发 `33004`（已被交卷）时先 `await stopProctor()`，既防止 800ms 防抖与切题保存丢失末题，也避免最后一批监控事件在交卷后撞上 409。
- **批量导入**：`read_limited` 限流 10MB；`importers.py` 强制限制 `.xlsx` 解压体积（64MB）、题目行数（`MAX_QUESTION_ROWS = 500`）与名单行数（`MAX_PARTICIPANT_ROWS = 5000`）并校验 64 字符学号上限、拒绝 `.xlsm`，通过 `asyncio.to_thread` 解析并显式 `workbook.close()`；替换导入（`replace=True`）及改题干/改题型/删题前校验是否已有答卷；新增题目自动取 `max_order_no + 1` 避免并发序号冲突。

### 3. 抓拍访问

抓拍图片属于考生敏感屏幕数据，生产与开发依赖**三层拦截**同时生效，缺一不可：

1. **应用层中间件与路由拦截**（`app/main.py`）：`UploadsStaticHeadersMiddleware` 规范化路径分段阻断 `/uploads//proctor/...` 等变体，并在 `app.mount("/uploads", ...)` 之前注册 `GET|HEAD /uploads/proctor/{rest:path}` 直接返回 404；
2. **后台鉴权接口**：`GET /api/exam/proctor/snapshots/{id}/file`（需管理端登录，路径经 `is_relative_to` 防穿越校验），前端以同源 `<img src="/api/exam/proctor/snapshots/{id}/file">` 取图；
3. **OpenResty 静态拦截**：`location ^~ /uploads/proctor/ { return 404; }` 必须排在 `location /uploads/` 之前。

- **抓拍压缩与并发控制**（`scenes.py` `proctor_snapshot`）：上传上限 200KB、长边 640、质量阶梯 `(50, 40, 35)`、`webp_method=4`、压缩目标 30KB（全阶梯仍超限时取末位照常保存，不拒收监考证据）。`save_snapshot` 使用 `lock_submission` 与 `FOR UPDATE` 行锁串行计数，防并发突破每卷配额。
- **事件上报与监控面板**：`ProctorEventIn.payload` 序列化上限 4KB、ClientInfo 的 `user_agent` 截断至 512 字符；切屏/失焦/拒权用 `navigator.sendBeacon`，心跳与积压补送用普通 POST（按每批最多 50 条分片上报，队列上限 200，仅 `NETWORK_ERROR_CODE` 回队）；`useProctor` 复用视频流前先 `detachVideo` 清理旧绑定，上报失败只记 `lastError` 不阻断答题。服务端 `get_monitor_overview` 先按 `submission_id` 预分组事件计数避免 `O(S * E)` 扫描；心跳间隔 15 秒，按 `OFFLINE_AFTER_SECONDS = 45` 判离线；面板显示「已交卷」优先于离线状态。

### 4. IP

监考使用 `core/utils.py` 的 `resolve_client_ip`，仅作展示与异常分组。登录会话、密码审计和按 IP 临时限制使用 `auth/ip_guard.py` 的 ASGI 对端地址。容器入口统一重写来源头，API 服务只应接受受控反向代理请求，参见[部署手册](deploy-guide.md)。

- `ip_region` 由 `exam/ip_region.py`（vendored `vendor/ip2region`）读取本地 `ip2region_v4.xdb`（默认 `backend/data/ip2region_v4.xdb`，可通过 `IP2REGION_XDB` 覆盖）经 `asyncio.to_thread` 查询；数据文件不入库不入发布包，文件缺失或为内网/保留地址时静默返回 `None`。
- 设备指纹仅使用 canvas + 字体探测，不写 Cookie / localStorage。

### 5. 统计、导出与删除

- **统计口径与缓存**（`exam/statistics.py` 纯计算 + `exam/stats_service.py` 装配）：
  - 仅统计已提交答卷（含待评判并输出 `pending_review_count`）；参考率分母为名单总人数；正确率分母为已提交人数；总体标准差除以 $n$，单样本标准差与百分位返回 `None`；区分度取高低各 `ceil(n * 27%)`，小班退化为各取一半，$n < 2$ 返回 `None`；得分率固定 5 档（`<60 / 60-69 / 70-79 / 80-89 / >=90`），不随 `pass_score`（默认 60%）漂移；同 IP / 指纹按三级标记不直接作弊定性；对外数字一律经 `_opt_float` 转换防 `Decimal` 序列化成字符串。
  - `_STATS_CACHE`（`SimpleCache` 60 秒 TTL）：写入与命中均做深拷贝隔离内存变更，写路径 9 处主动调用 `invalidate_exam_stats` 失效缓存，命中时跳过快照 upsert。
- **同步流式导出**（`exam/export.py`）：
  - 成功返回文件字节流（RFC 5987 `filename*=UTF-8''`），失败返回统一 JSON；前端共用 `utils/download.ts` 以 `fetch` 检查 `content-type` 与 `Content-Disposition` 附件头（同时兼容带 attachment 头的 `.json` 下载），禁止 `<a href>` 直链；
  - CSV 带 UTF-8 BOM 并对公式前缀（`=` / `+` / `-` / `@` / `\t` / `\r`）做中和；Excel 筛选范围在写入末尾摘要前截断并同样中和公式注入；百分比统一保留两位小数；PDF 使用 ReportLab 内置 `UnicodeCIDFont("STSong-Light")`、转义 XML 特殊字符（`& < >`）并按每 20 项分页绘制知识点柱状图防长列表 `LayoutError`。
- **软删除与彻底删除**：进行中考试禁止归档或软删；含待评判答卷软删需传 `?confirm=true`（否则 33007）；回收站内考试允许导出留底（`allow_deleted=True`），统计与单人报告返回 404；彻底删除需「已在回收站 + 逐字输入考试标题」，并按「先 `to_thread` 删 `uploads/proctor/{exam_id}/` 再删 `exams` 行（靠 `ON DELETE CASCADE` 级联清库）」顺序执行。

### 6. 搜索（`search`）

- 一体化镜像和分容器向导默认启用 Meilisearch 1.12.8。独立开发配置按环境变量启用。首次启动自带引擎时，入口脚本在迁移后调用 `rebuild-search --if-missing`。外部引擎需要手动初始化。使用独立实例，重建会清空并重写同名索引。
- 管理员可在“站点设置 → 备案与维护 → 全文搜索”查询 `GET /api/search/status` 并确认执行 `POST /api/search/rebuild`。批量写入每批最多 500 条，等待清空和写入任务成功。单条增量同步沿用后台任务。
- 真机测试变量 `MEILI_TEST_URL` 和 `MEILI_TEST_KEY` 只能指向可丢弃的测试实例。每个用例创建带随机前缀的临时索引，结束时仅删除本用例的索引。CI 使用单独的 MySQL 和 Meilisearch 服务，覆盖中文分词、题目过滤和异步写入可见性。


- Meilisearch 为可选依赖：`MEILI_ENABLED=false` 或引擎不可用时，写入侧在 `BackgroundTasks` 内记录日志并静默跳过，读取侧先校验参数与 `exam_token` 再在仅 `all`/`post` 口径下自动降级 SQL 匹配已发布文章（转义 LIKE `%` / `_` 通配符并标 `degraded: true`；题目与动态在降级时不返回）。
- 只索引已发布文章（`filter=status = 1`）；题目索引不含答案，检索强制传 `exam_token` 并校验开放状态；改考试标题、整场重推题目与重建索引保持同步（`delete_by_filter` 清旧文档后再 upsert）；`ensure_indexes` 修改设置后逐一 `wait_for_task`。
- 支持 `offset` 分页与真实总命中数（Meilisearch 读取 `estimated_total_hits`，SQL 降级先执行 `COUNT(*)`）；前端搜索页接入 `Pagination` 并将命中高亮经 `DOMPurify.sanitize(val, { ALLOWED_TAGS: ['em'], ALLOWED_ATTR: [] })` 消毒。
- 验证分三层：`test_search.py`（内存假引擎）、`test_search_meili_contract.py`（HTTP 契约录制）、`test_search_meili.py`（真机集成，含中文分词验证）。

---

## 五、前端约定

### 1. 目录、客户端与路由

- **分层**：`src/api/` 封装请求（组件不直接调用 axios）；`api/client.ts` 统一解包 `{code, message, data}`、导出 `toParams()` 过滤空查询参数并将非 0 或网络错误转为 `ApiError`，开启 `withCredentials` 携带 HttpOnly Cookie；视图与 store 只处理 `ApiError`。
- **两套路由表**（`src/router/index.ts`）：开发环境按路径前缀（`/`、`/blog`、`/share`、`/admin`、`/exam/:token`），生产按 `window.location.hostname` 分发子域路由，因此单份构建产物服务全子域；同子域页面优先 `<RouterLink>`，跨板块链接由 `utils/nav.ts` 的 `areaUrl()` 生成。
- **后台守卫**：按路由名判断；`/setup` 仅未初始化或刚完成第 1 步创建账号正在绑定首枚 Passkey 的已登录态可访问；本地开发必须打开 `http://localhost:5173`。

### 2. 依赖、性能与构建约束

- **TypeScript 锁定 `~5.9.x`**：`vue-tsc` 依赖 `typescript/lib/tsc` 内部路径，升级至 TS 7 会触发 `ERR_PACKAGE_PATH_NOT_EXPORTED`。
- **`vite.config.ts`**：显式配置 `server.host = '127.0.0.1'`；`manualChunks` 保持**函数形式**将 `vendor-vue`、`vendor-markdown`、`vendor-echarts`、`vendor-http` 拆块。
- **按需引入与懒加载**：`HomeView` 走动态 import；代码高亮仅引入 `highlight.js/lib/common`；`composables/useEcharts.ts` 按需注册柱状图与雷达图，用 `watch(container)` 处理 `v-if` 延迟挂载与重新计算重载（知识点少于 3 维不画雷达图；统计页柱状图按条数动态算高并启用 `containLabel: true`）；hero 轮播仅挂载当前与相邻张图片 URL。
- **静态资源**：`public/favicon.svg` + `index.html` 静态 meta；**禁止在 `public/` 放 `robots.txt`**（会遮蔽后端 `seo.py` 按 Host 动态生成规则）。下载逻辑统一走 `utils/download.ts`。

### 3. 视觉主题与样式规范

- **四层结构与设计系统规范**：`src/styles/global.css` `:root` 语义变量（8pt/4pt 间距 `--space-1`~`--space-12`、12 列响应式栅格 `.grid-12`/`.col-span-*` 与 `--grid-gutter`、5 级深度阴影 `--shadow-inset`/`--shadow-canvas`/`--shadow-card`/`--shadow-popover`/`--shadow-modal` + 顶部内高光 `--color-hairline`、同心圆角尺度 `--radius-xs(6px)`/`--radius-sm(8px)`/`--radius-md(12px)`/`--radius-lg(16px)`/`--radius-xl(20px)`/`--radius-pill`、`--z-nav: 30` 到 `--z-toast: 90` 单调递增层级、`--color-input` 输入框凹槽底色）→ `.app-bg` 背景层 → `global.css` 基础组件层（含 `.card--interactive`、`.button--sm/md/lg`、`.mono`、`@media print`）→ 各 `.vue` `<style scoped>` 仅写布局不覆写 `.link`/输入底色，`.item` 刻意保留组件语义不全局抽离。
- **阅读与交互增强**：博客详情页在桌面端展示右侧吸顶目录、正文图片接入 `ImageLightbox`、分类与标签可点击筛选跳转；非后台内容页右下角提供遵循系统动效偏好的 `BackToTop`；`DialogHost` 统一支持 `optional`、`requireAnyField` 与纯化确认状态判断；后台评卷支持已评题目「修改评分」与 `?filter=pending` 入 URL。
- **运行时主题**（`utils/theme.ts` `buildThemeVars`）：写入前先清空全部 `MANAGED_THEME_VARS`；三段渐变仅限默认金配色；主色上文字颜色按相对亮度（阈值 `0.179`）自动计算 `--color-on-accent`；后端 `PUT /api/home/config` 对 `theme` 做字段合并而非整对象覆盖；`useEcharts.ts` 提供 `readChartTheme()` 运行时读取 `:root` CSS 变量，使 ECharts 随自定义主色联动（同时保留 `CHART_THEME` 兜底与导出）。

### 4. 安全渲染、UA 解析与前端测试

- **Markdown 渲染**（`composables/useMarkdown.ts`）：`markdown-it({ html: false })` + `DOMPurify.sanitize()` 双层 XSS 防护。
- **设备 UA 解析**（`utils/device.ts`）：不引入百 KB 级三方库；按「品牌标识（含 PC/iOS 变体）→ 应用内浏览器 → `; wv)` WebView → `ArkWeb`/`HarmonyOS` → `Chrome`/`Safari` 内核」5 档顺序识别，`HarmonyOS` 判在 `Android` 之前；悬停 `title` 展示原始 UA。
- **测试**：`npm run test` 用 Vitest 跑纯函数、工具与 composable 单测（`base64url`、`client`、`device`、`download`、`scroll`、`theme`、`useDialog`、`useEcharts` 等）；`npm run test:e2e` 用无头 Chrome + CDP 虚拟认证器在空库下跑通全流程（mock `navigator.mediaDevices.getDisplayMedia` 拒绝分支防止无头挂起，用结构选择器定位提交按钮防文本包含误点）。

---

## 六、构建、CI/CD 与运维脚本分工

一体化镜像入口为 `deploy/allinone/entrypoint.sh`。控制脚本是 `allinone-manage.sh`，分容器向导是 `docker-setup.sh`。维护者通过 `deploy/package-offline.sh` 生成部署包、两种镜像包和校验清单，用户通过 `install-offline.sh` 在本地加载。构建和部署详见[部署指南](deploy-guide.md)。

前台通过快捷键 Ctrl/⌘ + K 或 / 打开搜索。文章分享链接走 `/social-card/{slug}`，由 Rust 网关输出公开文章元数据。关停博客会同步关闭 RSS 和分享预览。页脚链接指向当前版本的源代码，发布修改版时应让链接指向实际运行版本。


| 产物 / 脚本 | 运行位置 | 职责 | 详情 |
| --- | --- | --- | --- |
| `.github/workflows/ci.yml` | GitHub Actions | 对 `main` 与 PR 运行 Rust / 前端 / 后端（含 MySQL 8.4 Alembic `upgrade`/`downgrade`/`check` 与 `pytest`）全量门禁 | [`deploy-guide.md`](deploy-guide.md) |
| `.github/workflows/docker-publish.yml` | GitHub Actions | 校验两份 Compose，推送 api、web、allinone 到 GHCR，正式版本标签另打包离线镜像并发布到 GitHub Release | [`deploy-guide.md`](deploy-guide.md) |
| `docker-compose.yml` | 生产宿主 | 编排 `api`（Rust 网关 + FastAPI + `qingci_accel`）与 `web`（Nginx + `dist`），可选 `db` / `search` profile | [`deploy-guide.md`](deploy-guide.md) |
| `backend/docker-entrypoint.sh` | `api` 容器内 | 按 `RUN_MIGRATIONS` 自动执行 `alembic upgrade head`，按配置初始化搜索并启动 Rust 网关和 `uvicorn` | [`deploy-guide.md`](deploy-guide.md) |
| `backend/manager.sh` | 仅本地开发 | 本地多 worker 启停、健康轮询、`logs/manager.log` 与 `logs/app.log` 分流 | — |
---

## 七、Rust 统一网关与个人 Web 服务平台（`backend/gateway`）

`qingci-gateway`（Axum + SQLx + Tokio）直接处理公开内容、部分后台读写、WebSSH/SFTP 和个人 Web 服务平台请求。

- **共享基础设施**：
  - `src/auth.rs`：`AuthUser` / `OptionalAuthUser` 提取器直接校验 `qingci_session` Cookie 的 SHA-256 摘要（与 FastAPI 共用 `sessions` / `users` 表）；`GET /api/gateway/auth/verify` 供 Nginx `auth_request` 子请求完成全站统一 SSO 鉴权并返回 `X-Qingci-User`。
  - `src/crypto.rs`：基于 `SECRET_KEY` 的用途隔离密钥派生（HMAC-SHA256）、AES-256-GCM 文本加解密（加密剪贴板）及加盐 SHA-256 提取码哈希。
- **模块化子系统（`src/modules/`）**：
  - `sites.rs`：静态网站 CRUD、`.zip` / `.tar.gz` 原子发布（严格校验 Zip-Slip / 符号链接、限 5000 文件与 200 MB 解压上限、支持 `strip_root` 与 `replace`/`merge`）、单文件管理及 `/s/{slug}/` 子路径直服；变更同步 `.static-sites.tsv` 并触发 `CERT_RELOAD_CMD`。
  - `gateway_rules.rs`：自定义 301/302 重定向规则（同步 `.redirects.tsv`）与服务健康探针（60s 巡检反代与门户卡片，状态跃迁写入 `ops_audit_logs`）。
  - `portal.rs`：个人服务导航门户（公开访客仅见 `public`，管理员登录态可见 `admin` 与实时状态）、一键同步静态站/反代，以及模块开关与首页模式（`ops_kv_state.platform_modules`）。
  - `shortlinks.rs`：短链 CRUD 与 `/go/{code}` 毫秒级 302 跳转（支持过期时间与原子最大点击计数）。
  - `pastes.rs`：AES-256-GCM 加密剪贴板（`GET /api/platform/pastes/s/{slug}` 对密码/阅后即焚仅返回元数据防预抓取误销毁，`POST .../unlock` 校验并消费）。
  - `fileshare.rs`：文件中转站（流式下载、SHA-256、提取码、过期清理与原子最大下载次数）。
  - `cron.rs`：HTTP 定时任务 / Webhook 自动化（15s 调度器，拦截 `169.254.169.254` 等云元数据地址，每任务保留最近 50 条日志）。
  - `traffic.rs`：全网关中间件实时统计总请求、状态码分布、平均延迟、热门路径与 24 小时滚动分桶。

<a id="rust-routes"></a>
### 请求如何分配

开发环境同时启动 8001 上的 Rust 网关和 8000 上的 FastAPI。浏览器访问 Vite 或 Nginx 提供的统一入口。可通过响应头 `X-Qingci-Runtime: rust` 确认请求由网关处理。

| 功能 | Rust 网关 | FastAPI |
| --- | --- | --- |
| 账号 | `GET /api/auth/setup/status`、`GET /api/auth/me`、`POST /api/auth/logout` | 初始化、密码登录、Passkey、TOTP、恢复码及设备管理 |
| 首页与动态 | 首页配置读写、关于页、动态列表和详情、动态创建、修改及删除 | 附件上传、动态转文章 |
| 文章 | 公开列表和详情、归档、分类和标签、后台版本列表和快照、RSS、站点地图、robots.txt、分享卡片 | 后台文章编辑、发布与分类标签管理 |
| 搜索 | `GET /api/search` 和 `GET /api/search/status`，搜索引擎不可用时仅对文章回退到 MySQL 查询 | `POST /api/search/rebuild` 及文章、考试索引写入 |
| 工作台 | `GET /api/ws/dashboard`、`/api/ws/todos` 和 `/api/ws/notes` 的列表、详情、增删改及 `PATCH /api/ws/todos/{id}/status` | `/api/ws/ai/*`、`/api/ws/maintenance`、`/api/ws/maintenance/run` 及到期提醒任务 |
| 平台 | `/api/platform/*`、`/api/gateway/*`、`/s/*`、`/go/*`、`/api/shell/ws` | 终端主机管理、考试、证书、运维与备份 |

两个进程共用 MySQL 会话表以及 `SESSION_EXPIRE_DAYS` 和 `SESSION_MAX_AGE_DAYS`。网关对写操作校验请求来源。代理要保留包含端口的 Host 和原始协议。搜索摘要与高亮逻辑共用 `backend/rust/src/search_text.rs`，单独编译网关时也要保留同级 `rust` 目录。

官方容器的启动脚本设置 `QINGCI_RUST_ROUTES=1`，FastAPI 不再注册已迁移的业务接口。单独运行 Uvicorn 时默认保留旧接口，方便兼容测试。要复现部署模式，在启动 Uvicorn 前设置这个变量，保留网关进程。FastAPI 的 OpenAPI 只列出该进程注册的接口。

新增网关路由时同步修改 `frontend/vite.config.ts`、`deploy/allinone/qingci-locations.conf`、`deploy/docker/default.conf` 和 `deploy/openresty/qingci-locations.conf`。检查相邻路径，搜索重建、工作台 AI 和数据库规整仍应走 8000。

### 如何验证

在仓库根目录运行以下命令。主机需要 Bash、Docker、curl、jq 和 OpenSSL。

```bash
docker build -f Dockerfile.allinone -t qingci-web-allinone:local .
bash deploy/allinone/test-rust-routes.sh qingci-web-allinone:local
```

发布流程会在打包离线镜像前对目标标签执行此检查。脚本创建临时容器，仅向本机开放随机端口。它先直连 8000，确认已迁移的工作台等路由返回 404，再用新数据库初始化账号、写入文章、重建索引。

脚本通过 `SIGSTOP` 暂停测试容器内的 Python 服务，经 Nginx 验证 Rust 独立处理会话、内容读写、历史版本、分享卡片和 Meilisearch 查询。工作台检查覆盖待办与笔记的增删改查、到期和标签筛选、状态切换及仪表盘统计。退出后继续用原 Cookie 请求仪表盘、待办和笔记，预期返回 401。脚本结束时销毁临时容器及匿名卷，不读取部署密钥。

- **门禁**：修改 `backend/gateway` 后需通过 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 与 `cargo test`（注意勿与 `pytest` 并发操作 `qingci_web_test`）。

