# 开发约定

本文件是 `docs/plan.md` 的工程落地补充：规划书回答"做什么"，本文回答"怎么写"。

## 一、分层职责

```
router  →  service  →  repository  →  model
（HTTP）    （业务）      （数据访问）    （ORM）
```

| 层 | 职责 | 禁止 |
|---|---|---|
| `router.py` | 参数声明、依赖注入、调用 service、返回统一响应 | 写业务逻辑、写 try/except、直接操作 ORM |
| `service.py` | 业务规则、事务边界、抛 `BizError` | 接触 `Request`/`Response` |
| `repository.py` | SQL / ORM 查询构造 | 写业务判断 |
| `models.py` | SQLAlchemy 模型定义 | 写业务方法 |
| `schemas.py` | pydantic 请求 / 响应模型 | 写数据库访问 |

**模块间只能通过 service 层互相调用**，不得跨模块直接引用 repository 或 model。

## 二、统一响应与错误

路由返回 `ok(data)`；失败一律 `raise BizError(...)`，由全局异常处理器转换。

```python
from app.core.errors import BizError, ErrorCode
from app.core.response import ok

@router.get("/posts/{post_id}")
async def get_post(post_id: int, db: DbSession) -> dict:
    post = await blog_service.get_post(db, post_id)
    return ok(post)
```

```python
# service 层
async def get_post(db: AsyncSession, post_id: int) -> Post:
    post = await repo.get(db, post_id)
    if post is None:
        raise BizError(ErrorCode.POST_NOT_FOUND)
    return post
```

新增错误码时，在 `app/core/errors.py` 的 `ErrorCode` 中按段位追加，并同步 `DEFAULT_MESSAGES`；
若 HTTP 状态码不能由段位推导（如 404 / 409），再补 `_HTTP_STATUS_OVERRIDES`。

## 三、分页

```python
from app.core.dependencies import PageDep
from app.core.pagination import paginate, page_response

@router.get("/posts")
async def list_posts(params: PageDep, db: DbSession) -> dict:
    sort_field, order = params.resolve_sort(POST_SORT_WHITELIST, "created_at")
    stmt = repo.build_list_stmt(sort_field, order, params.keyword)
    rows, total = await paginate(db, stmt, params)
    return page_response([PostBrief.model_validate(r) for r in rows], total, params)
```

排序字段白名单必须显式声明，禁止把用户输入直接拼进 `order_by`。

## 四、时间与时区

- 数据库统一存 UTC，字段类型 `DATETIME`
- 取当前时间一律用 `app.core.utils.utc_now()`，**禁止 `datetime.now()`**
- 序列化用 `to_iso8601()`，输出形如 `2026-10-12T14:30:00Z`
- 前端按浏览器本地时区渲染

## 五、配置

- 所有环境变量在 `app/core/config.py` 声明，业务代码通过 `settings` 读取
- **禁止在其它模块使用 `os.getenv`**
- 新增变量时同步更新 `.env.example`（含注释）与 `.env.dev`

## 六、数据库会话

`get_db` 只负责会话生命周期与异常回滚，**不隐式提交**。写操作在 service 层显式提交：

```python
post = Post(...)
db.add(post)
await db.commit()
await db.refresh(post)
```

## 七、新增一个模块

1. 新建 `app/modules/<name>/`，至少含 `__init__.py` 与 `router.py`
2. `router.py` 中定义 `router = APIRouter(prefix="/<prefix>", tags=["<name>"])`
3. 在 `app/modules/__init__.py` 的 `ROUTERS` 元组中追加
4. 按需补充 `service.py` / `repository.py` / `models.py` / `schemas.py`
5. 若引入模型，在 `alembic/env.py` 中 import 该 `models` 模块，再生成迁移
6. 补测试

## 八、提交规范

- Conventional Commits：`feat:` / `fix:` / `refactor:` / `docs:` / `test:` / `chore:`
- 主分支 `main`，功能分支 `feat/<topic>`
- 每次提交应可通过 `pytest`、`ruff check`、`black --check`

## 九、测试

- 后端 `pytest` + `httpx`（FastAPI `TestClient`）
- 考试判分逻辑必须有单元测试
- `tests/conftest.py` 用 `os.environ.setdefault` 补齐必填变量，保证无 `.env` 环境也能跑测试

## 十、已知环境注意点

- **`alembic.ini` 必须保持纯 ASCII**：Alembic 用 `configparser` 按系统 locale 编码读取该文件，
  在 GBK 环境下含中文注释会直接抛 `UnicodeDecodeError`。注释统一用英文。
- **`requirements.txt` 中的 `cryptography` 不可移除**：MySQL 8.x 默认 `caching_sha2_password`，
  `asyncmy` 缺少该包会在认证阶段抛 `RuntimeError`。
- **autogenerate 生成的 `downgrade()` 在 MySQL 上不可用**：它会先 `op.drop_index()` 再
  `op.drop_table()`，而外键依赖该索引，MySQL 直接报
  `1553 Cannot drop index ...: needed in a foreign key constraint`。
  降级一律只写 `op.drop_table()`（索引随表删除），顺序按外键依赖倒序。生成迁移后必须
  实测一次 `alembic downgrade base && alembic upgrade head`。

## 十一、认证模块（P1）实现要点

### Passkey：使用 fastapi-passkeys 的 Layer B

- **不使用 `Passkeys` 门面**。它自带的 `router` 返回自己的响应模型
  （`{publicKey, state}` 裸结构），与规划书 3.1 的统一响应格式冲突。
  改为直接构造 `RegistrationService` / `AuthenticationService`，路由自己写。
- **挑战存储必须用 `StatelessChallengeStore`**，不能用默认的 `InMemoryChallengeStore`：
  服务以 `--workers 2` 启动（本地是 `manager.sh`，生产是容器启动命令），进程内存储会导致
  worker A 签发的挑战在 worker B 上 `ChallengeNotFound`，表现为登录随机失败。
  签名密钥由 `derive_subkey(SECRET_KEY, "passkey-challenge")` 派生，无需新增环境变量。
- 无状态挑战在 TTL 内理论上可重放，但两层防线会拦下：重放断言时 `sign_count` 未推进
  触发克隆检测；重放注册时凭据唯一性检查触发 `CredentialAlreadyExists`。两者均有测试覆盖。
- `CredentialRepository` 由 `SqlCredentialRepository` 实现，落在项目自己的
  `passkey_credentials` 表上。协议里的 `user_id` 是任意字符串，而本表是 BIGINT 外键，
  因此适配器对无法转换的 id 一律按「空操作」处理（跨用户越权不得生效）。
- **已知权衡**：`sign_count_policy` 取库默认的 `STRICT_REJECT`。计数器为 `0/0` 时视为
  认证器未实现计数器并放行；若遇到同步型 Passkey（多设备共享凭据）导致计数器回退而被
  误判克隆，可改用 `FLAG_DISABLE` 或放宽 `app/modules/auth/passkey_store.py` 中的策略。
  被拦下时仍可用恢复码登录。

### 第二因子中间态

Passkey 通过后若已绑定 TOTP，不签发会话，而是下发 `pending_token`
（HMAC 签名、5 分钟有效、无状态），由 `/totp/verify` 或 `/recovery/verify` 换取会话。
这样无需为「登录中间态」新增数据表。

### 密钥落库形态

| 数据 | 落库形态 | 说明 |
|---|---|---|
| 会话 token | SHA-256 哈希（64 字符） | 明文仅存在于客户端 Cookie |
| TOTP secret | Fernet 密文 | 密钥为 `FERNET_KEY`，变更会导致无法解密 |
| 恢复码 | bcrypt 哈希 | 明文仅在生成时返回一次 |

### 依赖偏差（相对规划书）

规划书第二章写的是 `fastapi-passkeys + two-fast-auth`，实现改为
**`fastapi-passkeys` + `pyotp`**：`two-fast-auth` 是面向 `fastapi-users` 的中间件，
与本项目自建的单账号 + 会话模型不匹配，且自 2025-02 起未再更新。TOTP 部分逻辑简单，
直接用 `pyotp` 可完全掌控「Fernet 加密存储 / 恢复码兜底 / 可解绑」这些规划书要求的行为。
偏差已同步记录在 `docs/plan.md` 附录。

## 十二、测试约定

- 测试使用独立数据库 `qingci_web_test`；`tests/conftest.py` 在导入应用**之前**覆盖
  `DATABASE_URL`，因此测的是真实装配，无需覆盖依赖注入。该覆盖是无条件的，
  保证测试永远不会写到开发库。
- 测试内一律使用 `NullPool` 的自建引擎：避免连接在 pytest-asyncio 的测试事件循环与
  `TestClient` 内部事件循环之间被复用。
- Passkey 用 `fastapi_passkeys.testing.SoftwareAuthenticator` 生成真实 ES256 断言，
  因此用例覆盖的是完整密码学校验链路，而非 mock。
- 表结构用 `create_all` 创建；迁移链路由 `alembic upgrade/downgrade` 单独验证。
- **进程内缓存必须在用例间清空**：`conftest.py` 的 `_clean_tables` 会调用
  `app.core.cache.clear_all_caches()`，否则上一个用例写入的缓存会污染下一个用例。

## 十三、前端约定

### 目录与职责

| 目录 | 职责 |
|---|---|
| `src/api/` | 所有 HTTP 调用。**组件内不直接使用 axios** |
| `src/stores/` | Pinia 全局状态（跨组件共享的才放这里） |
| `src/router/` | 路由与区域分发 |
| `src/views/` | 页面级组件，按板块分目录 |
| `src/components/` | 可复用组件 |
| `src/utils/` | 与框架无关的工具函数 |
| `src/styles/` | 全局样式与 CSS 变量 |

### API 客户端

`src/api/client.ts` 统一解包后端的 `{code, message, data}`：

- `code === 0` 时直接返回 `data`，调用方拿到业务数据；
- 非 0 与网络错误都归一为 `ApiError`（携带业务码、`detail`、HTTP 状态）。

因此**视图与 store 里不要判断 `code`，也不要写解包逻辑**，只需处理 `ApiError`。
会话依赖 HttpOnly Cookie，客户端已开启 `withCredentials`。

### 路由分发（规划书 13.2）

`src/router/index.ts` 按 `import.meta.env.DEV` 切换两套路由表：

- 本地：路径前缀（`/`、`/blog`、`/share`、`/admin`、`/exam/:token`），便于单端口调试；
- 生产：按 `window.location.hostname` 决定当前子域名挂哪组路由，因此**同一份构建产物
  可以服务所有子域名**，无需为每个域名分别构建。

`src/utils/nav.ts` 的 `areaUrl()` 负责生成跨板块链接：本地返回 `/blog` 这类路径，
生产返回 `https://blog.<根域名>` 绝对地址。

### 依赖版本约束（重要）

- **TypeScript 必须锁在 `~5.9.x`**：`vue-tsc`（含最新的 3.3.x）内部 `require.resolve`
  了 `typescript/lib/tsc`，而 TypeScript 7 是原生编译器，`exports` 里已无该路径，
  会导致 `ERR_PACKAGE_PATH_NOT_EXPORTED` 直接崩溃。升级 TS 前必须先确认 vue-tsc 已适配。
- **`vite.config.ts` 必须显式 `host: '127.0.0.1'`**：Vite 默认只监听 `[::1]`，
  `127.0.0.1:5173` 会连不上。两种写法都要能通，但 WebAuthn 的 origin 只有
  `http://localhost:5173` 是对的（见 README）。

### 样式

- 前台自持样式（CSS 变量 + scoped style），不引入 UI 组件库；
  后台（P5 起）按规划书可用 Element Plus。
- 全局变量在 `src/styles/global.css`，并已通过媒体查询尊重
  `prefers-reduced-motion`。
- **按钮尺寸用全局变体类**（2026-11）：`.button--sm` / `--md` / `--lg` 与
  `--primary` / `--danger` 一样挂在 `.button` 后使用（`class="button button--sm"`），
  组件 scoped 里**不要再写 padding / font-size 覆盖**——此前 16 个视图各复制一份，
  已收敛；等宽数字用全局 `.mono`（`--font-mono` + `tabular-nums`）。
- **分页用 `components/Pagination.vue`**：props `page` / `totalPages` / `info`，
  emit `change`；视觉来自全局 `.pager` 系列类。不要再手写「上一页 / 下一页」结构
  （此前 9 处，已替换）。

### 待办：Markdown 渲染

关于页的 `about_content` 是 Markdown，P2 阶段按纯文本 + 保留换行渲染，
**刻意不使用 `v-html`**——未消毒的 HTML 注入有 XSS 风险。Markdown 渲染需要配合
消毒方案（如 markdown-it + DOMPurify），属 P3 博客模块的统一决策，届时关于页一并接入。

## 十四、博客模块（P3）实现要点

### 分层与查询

- `router.py` 只做参数声明与响应组装；业务在 `service.py`；SQL 构造在 `repository.py`。
- **不使用 ORM relationship**：全异步下隐式懒加载会抛 `MissingGreenlet`。
  文章列表的分类与标签由 `repository.load_taxonomy()` 批量加载（两条查询覆盖整页），
  避免逐篇查询造成 N+1。
- 排序字段必须走 `POST_SORT_FIELDS` 白名单，非白名单回退默认值，禁止把用户输入拼进 `order_by`。
- **列表类查询不加载正文**（2026-11）：`posts.content` 是 LONGTEXT，列表 / 归档 /
  相邻文章 / sitemap / RSS 这些场景只序列化摘要级字段，却要把可能几百 KB 的正文
  逐篇拉回来再丢弃。`repository._defer_content`（`defer(Post.content)`）让正文不进
  SELECT；这些路径误访问 `post.content` 会抛 `MissingGreenlet` 而不是悄悄回查，
  开发期就能暴露。**例外**：`list_published_entries` 默认仍带正文——搜索重建
  （`search/service.rebuild`）要索引它，调用时传 `with_content=False` 的只有
  归档 / sitemap / RSS 三处。
- 后台路径统一加 `/admin` 前缀：公开详情按 `slug`、后台按 `id`，
  否则 `/posts/{x}` 会产生路由歧义。

### 状态与可见性

- 新文章一律以草稿（`status=0`）创建，发布走 `POST /posts/{id}/publish`。
- 公开读取只返回已发布文章；**草稿详情对未登录访客返回 404**（而非 403），
  避免泄漏草稿的存在性。
- 转回草稿**不清空** `published_at`，再次发布时保留原始日期。

### 部分更新的 null 语义

`PostUpdate` 用 `exclude_unset=True` 区分「未传」与「传了 null」：

- `title` / `content` 显式传 null → 抛参数错误（这两列 NOT NULL，否则会 IntegrityError）；
- `slug` 显式传 null → 按标题**重新生成**；
- 其它字段传 null → 清空。

### slug 生成

`_slugify()` 只保留 ASCII 字母数字与连字符。**纯中文标题会得到空串**，
退化为 `post-YYYYMMDD-<随机6位>`；分类/标签同理退化为 `category-<随机>` / `tag-<随机>`。
想得到拼音 slug 需引入拼音库（当前未引入，属后续可选项）。后台编辑器可手动填写 slug。

### Markdown 渲染与 XSS 防护（重要）

`src/composables/useMarkdown.ts` 采用**双层防护**：

1. `markdown-it` 配置 `html: false` —— 正文里的原始 HTML 会被转义成文本，
   从源头消除注入面；
2. 渲染结果再过 `DOMPurify.sanitize()` 作为纵深防御。

因此详情页的 `v-html` 是安全的。已验证：注入 `<script>alert('xss')</script>` 后，
渲染结果中真实 script 元素数为 0，载荷以转义文本呈现。

**注意 `highlight.js` 的引入方式**：`import hljs from 'highlight.js'` 会打包全部约 190 种语言，
实测让详情页 chunk 膨胀到 **1049 kB**；改用 `highlight.js/lib/common`（约 40 种常用语言）
后降到 **282 kB**（gzip 105 kB）。不要改回完整包。

### 统一上传（规划书 3.4）

- 校验顺序：`scene` 是否存在 → 扩展名白名单 → 分块读取并卡大小上限 → 内容校验。
  **内容才是判据**：位图交给 Pillow 实际打开，SVG 检查是否为 XML/SVG 文本；
  仅凭扩展名或 Content-Type 放行是不安全的。
- 大小上限取「场景上限」与全局 `UPLOAD_MAX_SIZE_MB` 的较小值。
- 图片统一转 WebP（长边取 `IMAGE_MAX_EDGE`、质量取 `IMAGE_QUALITY`）并生成 400px 缩略图；
  `beian_icon` 属 `RAW` 类型，原样保存（官方标识转 WebP 会改变其用途）。
- **SVG 落盘前必须清洗**（`_sanitize_svg`，2026-11）：剥离 `<script>`、`<foreignObject>`、
  `on*` 事件属性与 `javascript:` / `data:text/html` 链接。SVG 是 XML 文本，浏览器按
  **文档**解析它，原样落盘 + `image/svg+xml` 直服等于给站点 origin 开存储型 XSS。
  第二道防线是 `/uploads` 响应的 CSP（`sandbox`，应用侧中间件 + OpenResty 模板各一层，
  两边都别删）。不引入 sanitizer 依赖：上传面仅限登录管理员，正则剥离足够。
- 动图 GIF 尝试转动图 WebP（保留帧与循环），**失败则回退原样保存**，避免丢帧。
- 文件名一律 UUID，落盘路径见规划书 3.4；开发环境由应用挂载 `/uploads` 静态目录，
  生产由 OpenResty 直服同名路径。

### 测试隔离

`tests/conftest.py` 除覆盖 `DATABASE_URL` 外，**还覆盖 `UPLOAD_DIR`** 指向
`backend/.pytest_uploads`，避免测试图片写进真实上传目录。该目录已加入 `.gitignore`。

## 十五、认证前端（规划书第六章）

### 后台路由守卫

`src/router/index.ts` 的 `beforeEach` 只对带 `meta.requiresAuth` / `meta.public`
的路由生效（即后台板块），按以下顺序判断：

| 状态 | 结果 |
|---|---|
| 未初始化（`users` 为空） | 跳 `/setup`，只有初始化页本身放行 |
| 已初始化 + 访问 `/setup` | 已登录 → 后台首页；未登录 → 登录页 |
| 已初始化 + 未登录 + 访问受限页 | 跳 `/login?redirect=<原路径>` |
| 已初始化 + 已登录 + 访问登录页 | 回后台首页 |

守卫用**路由名**而非路径判断，因此本地（`/admin/...`）与生产（admin 子域名根路径）
两种分发模式下行为一致。后端不可用时守卫放行，由页面自己展示错误，避免卡死。

`stores/auth.ts` 的 `ensureLoaded()` 只在首次进入后台区域时请求一次
（`/setup/status` + `/me`），不会每个路由都打一次接口。

### WebAuthn 封装（`composables/usePasskey.ts`）

后端返回的是 py_webauthn 的标准 JSON（二进制字段为 base64url），浏览器 API 需要
`ArrayBuffer`，转换逻辑单独抽到 `utils/base64url.ts` 并**有单测覆盖**
（含 256 种字节值的往返一致性）。

- `createPasskey()` 负责 `navigator.credentials.create`，并把结果转成
  `{id, rawId, type, response: {clientDataJSON, attestationObject, transports?}}`；
- `getAssertion()` 负责 `navigator.credentials.get`；
- `describePasskeyError()` 把 `DOMException` 转成中文，其中 `NotAllowedError`
  （用户取消）是最常见情况，单独识别。

### 必须用 `localhost` 访问（重要）

`RP_ID=localhost`、`RP_ORIGIN=http://localhost:5173`。**用 `127.0.0.1:5173` 访问时
`rp.id` 与页面 origin 不匹配，`navigator.credentials` 直接抛 `SecurityError`**，
表现为「Passkey 操作失败：SecurityError」。

这一点在 E2E 中实测复现过：脚本最初用 `127.0.0.1` 跑，注册 Passkey 必然失败，
改成 `localhost` 后全流程通过。`vite.config.ts` 虽已绑定 IPv4 回环使两种写法都能连通，
但**只有 `localhost` 的 origin 是正确的**。

### TOTP 绑定面板复用

`components/TotpBindPanel.vue` 同时被初始化引导（`SetupView`）与安全设置
（`AdminSecurityView`）使用，避免安全关键流程出现两份实现。
绑定成功通过 `bound` 事件把恢复码交给调用方展示。

## 十六、前端测试

| 层 | 命令 | 覆盖范围 |
|---|---|---|
| 单元测试 | `npm run test` | Vitest，纯函数逻辑（base64url 转换、时间与文本格式化） |
| 端到端 | `npm run test:e2e` | 无头 Chrome + CDP 虚拟认证器，真实走完 Passkey 与 TOTP 全流程 |

E2E 脚本位于 `frontend/tests/e2e/smoke.mjs`，**依赖真实浏览器能力**，
因此不用 Vitest 而用原生 Node + CDP：

- 通过 `WebAuthn.enable` + `WebAuthn.addVirtualAuthenticator` 注入虚拟认证器，
  这样 `navigator.credentials.create/get` 能真实执行，覆盖后端单测无法触达的
  浏览器侧转换与参数形状；
- 每次运行使用全新的 `mkdtemp` 浏览器 profile，保证「未登录」前置条件成立；
- 前置条件是 `users` 表为空（走首次初始化流程）；
- 覆盖范围不止认证：还包括发动态的 **500 字边界提示**与发布后前台时间线可见——
  「超过 500 字提示改为博客」这条约束只在前端生效，必须由浏览器测试守住。

单元测试只跑纯函数、不引入 DOM 环境；涉及 DOM 与渲染的行为由浏览器端冒烟验证覆盖，
避免为了少量断言引入 jsdom/happy-dom。

## 十七、生活分享模块（P4）实现要点

### 与博客的分离

`shares` 与 `posts` 是两张独立表、两套页面、两个发布入口（规划书 9.6）。
分享是「状态」：短文本 + 图片 + 心情，按时间线倒序浏览。

### 没有草稿态

规划书 9.3 只定义了「简单文本框 + 图片上传」，未定义草稿流程，因此分享**发布即公开**，
也没有独立的后台列表接口——后台管理界面直接复用公开时间线。

### 正文按纯文本渲染

分享不走 Markdown（规划书未要求），前端用 `white-space: pre-wrap` 保留换行，
**不使用 `v-html`**。这也让分享页面天然没有 XSS 面。

### 500 字边界：提示而非阻断

规划书 9.5 把「超过 500 字提示是否改为博客」定义为**前端提示**，不是后端校验。
因此后端 `MAX_CONTENT_LENGTH` 只是宽松的防滥用上限（5000），长文仍可作为动态发布。
编辑器在超限时显示提示与「改为博客」按钮，通过 `sessionStorage`
（key `qingci:handoff:post`）把内容交接给博客编辑器——用 sessionStorage 而非 URL query，
因为长文本会超出 URL 长度限制。

### 桥接的依赖方向（重要）

规划书 9.7 有双向桥接，若两边互相 import 会形成循环。处理方式：

| 方向 | 实现位置 | 依赖 |
|---|---|---|
| 分享 → 博客草稿 | `blog/service.create_post_from_share`，端点 `POST /api/blog/admin/posts/from-share` | blog → share |
| 博客发布 → 自动分享 | `blog/service.set_post_status(auto_share=True)` 调 `share_service.create_auto_share` | blog → share |

两端都落在博客侧，**`share` 模块不反向依赖 `blog`**，方向保持单向。

自动分享只在**真正首次发布**时触发：判据是 `published_at is None`。
转草稿不会清空 `published_at`，因此「转草稿 → 再发布」不会重复发动态刷屏。

### 排序必须加次级键

MySQL `DATETIME` 默认不保留微秒，同一秒内创建的多条记录主排序键相同，
只按它排序结果不确定。`shares` 与 `posts` 的列表查询都追加了 `id` 作为次级排序键。
这个问题是靠「同一秒内创建 3 条再断言顺序」的用例暴露出来的。

## 十八、工作台模块（P5）实现要点

### 「今日到期」必须由客户端提供时区

数据库统一存 UTC，但「今日到期」是按**用户本地日历日**定义的，服务端不知道客户端时区。
因此：

- 前端把 `new Date().getTimezoneOffset()` 的结果作为 `tz_offset_minutes` 传给后端；
- 后端用 `core.utils.client_day_bounds(offset)` 换算成 UTC 的日区间（左闭右开），
  再据此过滤。

该函数有独立单测覆盖（UTC / 东八区 / 西五区 / 跨月边界），因为它是最容易算错的一环。

### 待办与笔记

- `priority` 0–3、`status` 0/1/2 沿用规划书 5.5 的数值语义，前端用常量映射。
- `due_at` 由客户端传**带偏移**的 ISO 8601（前端用 `toISOString()`），
  服务端统一归一化为 naive UTC；传不带偏移的值按 UTC 解释。
- 逾期判定只在「未完成且已过期」时为真——已完成的待办不算逾期。
- 笔记标签从正文 ``#标签`` 自动提取；**只改正文时会按新正文重新提取**，
  这符合规划书 10.2「标签自动归类」的语义。

### AI 服务骨架

- provider 是 ``Protocol``，只要求实现 ``chat(messages, temperature)``；
  默认实现走兼容 OpenAI 的 ``/chat/completions``。
- **所有 provider 异常都被归一为 ``AI_UPSTREAM_ERROR``**（见 `AIService._call`）：
  否则第三方 provider 抛出的异常会变成 500，前端拿不到可读提示。
- 模型被要求输出 JSON，解析时依次尝试「直接解析 → 提取 ``` 代码块 → 提取首个 `{...}`」，
  因为模型经常在 JSON 前后加解释文字。
- 测试通过 `ai.set_provider_override()` 注入假 provider，**不发起真实外部请求**；
  `AI_ENABLED=false`（默认）时不构造 provider，端点抛 `AI_DISABLED`。

### 后台导航与落地页

- 规划书 10.4 要求「登录后进入 `/admin/dashboard`」，因此后台根路径改为重定向到仪表盘，
  文章列表移到 `/admin/posts`。
- 后台各页共用 `components/AdminNav.vue`，避免每个页面各写一套链接。
- `components/QuickNoteDialog.vue` 挂在 `ContentPage` 上（仅 admin 区域），
  监听 `Ctrl/⌘ + K`，因此**后台任意页面**都能唤起快速笔记。
  弹层打开期间每 30 秒自动保存，首次保存创建笔记、后续改为更新同一条，避免刷出一堆记录。

## 十九、考试模块（P6a）实现要点

### 判分状态机是纯函数

`exam/grading.py` 不依赖数据库，因此各类题型的等价写法与边界都能被单测覆盖
（多选顺序、判断等价写法、填空空白与大小写等）。**改动判分逻辑前先看
`tests/test_exam_grading.py`**。

规划书的三个分支容易读错，实现时的准确语义是：

| 题型 | 行为 |
|---|---|
| 单选 / 多选 / 判断 | 精确比对 → 对给满分、错给 0 |
| 填空 / 代码 | 一致给满分；**不一致转人工，不判 0**（留部分给分空间） |
| 简答 | 一律转人工 |

注意「填空/代码」**也是精确比对的一类**，不是「一律转人工」——
只有简答才无条件转人工。这个区别最初写错过，被 `test_code_behaves_like_blank` 抓到。

### 答案不下发

`GET /take/{token}/questions` 用 `question_payload(include_answer=False)`，
**不含 `answer` / `analysis`**；只有 `POST /take/{token}/check` 才返回。
这是刷题/考试场景的基本要求，改动该接口时务必保持。

### 题目导入是事务性的

`import_questions_from_file` 逐行校验，首个错误即抛 `EXAM_IMPORT_INVALID`，
此时事务尚未提交，因此不会留下半截数据
（`test_failed_file_import_rolls_back_entirely` 守住这点）。
错误信息带**行号**，便于作者定位 Excel 中的问题行。

Excel 解析用**列名映射**而非固定下标，因此模板列顺序调整不会破坏解析；
列名大小写不敏感。

### 保护规则与软删除

规划书 11.9 规定「进行中的考试禁止归档和删除」。这条规则会与测试构造数据的方式互相影响：
要构造「已删除」状态，得先用**未发布**的考试，否则会被规则拦下（返回 409）。
`test_deleted_exam_is_not_available` 的注释里记录了这一点。

`token` 默认 **20 位**随机、字符集去掉了易混淆的 `0/o/1/l`（考生链接不可枚举，
此前 6 位偏短已统一加长）；自定义 token 需满足 `[A-Za-z0-9_-]{8,32}` 且唯一。

### P6b 待补

考试模式（名单匹配、时限、提交与作答记录、人工评判、切屏与屏幕抓拍监控、
统计分析与导出）尚未实现。仪表盘的「待评判考试」目前固定返回 0，
P6b 落地后接入真实待评判数。

## 二十、考试模式（P6b）实现要点

### 答卷凭证用签名令牌，不用裸 id

`start` 成功后下发 `sign_payload({"sid", "eid", "scope": "exam"})` 生成的
`submission_token`（密钥由 `derive_subkey(SECRET_KEY, "exam-submission")` 派生）。
保存与提交都必须带上它。

**为什么不能只传 submission_id**：它是自增数字，考生可以直接枚举并提交别人的卷子。
签名令牌同时绑定了 exam_id，跨考试也会被拒绝。

### 超时自动提交是「惰性」的

项目没有后台调度器，因此超时判定发生在**下一次交互**时（保存 / 提交 / 查看成绩）：
`_ensure_active` 发现超时就先 `_finalize_submission` 再抛 `EXAM_ALREADY_SUBMITTED`。

前端也有倒计时，到点主动调用提交接口。两条路径都覆盖，但**不能只依赖前端**
（考生可以关掉页面或篡改计时）。

截止时刻取「`started_at + duration_min`」与考试 `end_at` 中**较早**者。

### 重复进入是幂等的

未提交时重复 `start` 返回**同一份**答卷并回填 `saved_answers`，用于断线重连；
已提交则抛 `EXAM_ALREADY_SUBMITTED`。`exam_submissions` 上的
`UNIQUE(exam_id, participant_id)` 是这条语义的数据库层保证。

### 空作答不进人工队列

`judge_answer` 把「空作答」的判断放在最前面：不论题型一律自动记 0 且
`needs_manual_review=False`。否则一场考试结束后，所有没写的简答都要人工点一遍，
待评判队列会被噪声淹没。

### 名单导入兼容 GBK

国内用户从 Excel「另存为 CSV」得到的是 GBK 编码，只按 UTF-8 解会直接报错。
`_decode_text` 先试 `utf-8-sig` 再试 `gbk`。表头同时接受 `姓名`/`学号` 与
`name`/`student_no`。

### Decimal 求和的坑

`sum()` 的起始值是 `int 0`，与 `Decimal` 相加会抛 `TypeError`。
涉及分数汇总的地方必须写 `sum(..., Decimal("0"))`；
且生成器表达式作为 `sum()` 的第一个参数、同时还有第二个参数时**需要额外一层括号**。

## 二十一、监控（P7a）实现要点

### 抓拍访问必须鉴权——三层都要有

抓拍图是考生的屏幕内容，属于最敏感的数据。规划书 11.5 同时写了
「OpenResty 直服 `/uploads`」和「抓拍访问需鉴权」，这两句直接冲突：
只要 OpenResty 直服整个 `/uploads`，抓拍就是公开可下载的。

因此本项目的做法是**三层**，缺一层都不安全：

1. **应用层拦截**（`app/main.py`）：在 `app.mount("/uploads", ...)` **之前**注册
   `GET|HEAD /uploads/proctor/{rest:path}` → 404。Starlette 按注册顺序匹配路由，
   挂载在后，所以这条拦截生效。开发环境与未配置 OpenResty 时靠它兜底。
2. **鉴权接口**：`GET /api/exam/proctor/snapshots/{id}/file`（需登录），
   内部会把库里的相对路径与上传根目录做 `is_relative_to` 校验，防脏数据穿越。
3. **生产 OpenResty** 必须加一条：

   ```nginx
   location ^~ /uploads/proctor/ { return 404; }
   ```

前端用 `<img src="/api/exam/proctor/snapshots/{id}/file">` 直接取图
（同源请求浏览器自动带 Cookie），点开大图走 `window.open` 同一路径。

### 抓拍压缩：质量阶梯 + 体积目标，但绝不拒收

场景定义在 `app/modules/upload/scenes.py` 的 `proctor_snapshot`：
输入上限 200KB、长边 640、质量阶梯 `(50, 40, 35)`、输出目标 30KB。
`_encode_with_ladder` 依次试阶梯，取第一个 ≤ 30KB 的结果；
**整条阶梯都超限时保留末位照常入库**。

实测数据（640×360）：

| 素材 | q50 | q40 | q35 |
|---|---|---|---|
| 纯色 | 0.5KB | 0.5KB | 0.5KB |
| 渐变 | 2.1KB | 2.0KB | 1.9KB |
| 纯噪点（理论最坏） | 71.5KB | 64.3KB | 58.4KB |

真实屏幕是白底黑字，落在前两行，首档就远低于 30KB；噪点图 30KB 物理上不可达。
拒收会直接丢掉监考证据，所以选择「体积略大也要留下」。

注意 **200KB 与 30KB 不是一回事**：200KB 是上传体积的拒收线（规划书 3.4 的 scene 表），
30KB 是压缩目标（规划书 5.6）。

### sendBeacon 只用于「页面正在被切走」的时刻

| 场景 | 投递方式 | 原因 |
|---|---|---|
| 切屏 / 失焦 / 共享被拒 | `navigator.sendBeacon` | 页面可能马上被挂起，普通 `fetch` 会被取消 |
| 心跳 / 队列积压补送 | 普通 POST | 需要拿到失败原因，且此刻页面是活的 |

队列上限 200 条；投递失败时**只在网络错误（`NETWORK_ERROR_CODE`）时放回队列**，
业务拒绝（如已交卷返回 409）直接丢弃——否则队列会无限增长。

### 监控上报一律不阻断答题

所有上报的失败只写进 `lastError`，考生界面不弹错。
监考数据丢失是遗憾，让考生答不完卷是事故。
唯一的例外是**服务端的时限**：上报走的是与保存答案同一套 `ensure_active`，
超时会触发惰性自动提交（这是期望行为）。

### 交卷顺序：先 stop 再 submit

`useProctor` 的 `stop()` 是 async 的，会投递最后一批事件。
`ExamPanel.doSubmit` 必须 `await stopProctor()` 之后再调提交接口，
否则最后一批事件会撞上「答卷已提交」被 409 拒绝。

### 在线判定：阈值在服务端，且已交卷优先

心跳每 15 秒一次（`HEARTBEAT_INTERVAL_MS`），服务端按
`OFFLINE_AFTER_SECONDS = 45`（3 个周期）判离线。阈值必须由服务端定，前端时间可篡改。

面板显示时**答卷状态优先于在线状态**：交卷后前端即停发心跳，
若仍按心跳判在线，已交卷考生会显示成「离线」，属误导。

### 环境信息：结构化字段来自前端，原始 UA 以后端为准

`ua-parser-js` 在**前端**跑，后端只做白名单与长度校验后落库，不重复解析。
但 `user_agent` 字段以请求头为准——前端字段是解析结果，原始头更可信且前端可能漏报。

`ip` 由 `core/utils.py` 的 `resolve_client_ip` 统一解析，可信度从高到低：
**`X-Real-IP`（单值、nginx 覆写）→ `X-Forwarded-For` 的最后一段 → 直连地址**。
XFF 是追加式头，客户端可以自带任意伪造段，只有我们的 OpenResty 追加的
「最后一段」是服务端写入、不可伪造的；取第一段意味着考生伪造什么就记什么，
可以污染「同 IP 多学号」异常标记。auth 模块的 `extract_client_ip` 已合并到
这一处实现（此前两处口径不一致）。注意它**只用于展示与异常标记，不参与鉴权**。

`ip_region` 由本地 **ip2region v4 离线库**解析（`app/modules/exam/ip_region.py`，
官方绑定 vendored 到 `vendor/ip2region`）：把 `ip2region_v4.xdb`（~11MB）放到
`backend/data/`（路径可用 `IP2REGION_XDB` 覆盖）即启用，文件缺失或内网 / 保留
地址时恒为空并降级，不影响上报。数据文件不入库不入发布包。

设备指纹（`utils/fingerprint.ts`）只用 canvas 渲染 + 字体探测两项，
**不写 Cookie / localStorage**，仅用于同一场考试内识别「同一台设备多次登录」。

### 上传目录的路径上下文

`proctor_snapshot` 的 `path_template` 需要 `exam_id` / `submission_id`。
`save_upload` 新增 `context` 参数填充占位符，并由 `_resolve_directory`
校验渲染结果落在上传根目录内（防 `../` 穿越）。
返回值新增 `path`（相对路径，存库用）与 `quality`（实际使用的质量，便于排查）。

### 测试时踩到的两个坑

1. **无头 Chrome 的 `getDisplayMedia` 会永久挂起**：没有屏幕可选、也没有选源弹窗，
   Promise 既不 resolve 也不 reject，状态会一直停在「准备中」。
   E2E 脚本因此显式把 `navigator.mediaDevices.getDisplayMedia` 替换为必然 reject 的函数，
   确定性地走「考生拒绝授权」降级分支。
2. **上传目录跨用例不清空**：`conftest` 只在会话开始时清理 `.pytest_uploads`，
   靠 `os.listdir` 数文件会数到上一个用例的残留。
   需要定位文件时用数据库里的 `snapshot.file_path`，不要猜目录内容。

### 后端门禁

`ruff` / `black` / `mypy` 全绿；`alembic check` 无差异；
`alembic downgrade base && upgrade head` 双向可逆。

注意 `tests/test_exam_proctor.py` 里不能用 `os.path` / `pathlib` 的阻塞调用
（ruff `ASYNC240` 会拦），文件存在性改为通过鉴权接口的 200 响应间接验证——
这反而是更强的端到端断言。

### P7b 待补

统计计算（参考率、平均 / 中位 / 标准差、分数段分布、及格率、各题正确率与得分率、
知识点掌握度、区分度）与多格式导出（Excel 多 Sheet / CSV / JSON）。
表结构（`exam_stats` / `question_stats`）与仓储读写已在 P7a 就位。

## 二十二、统计与分析（P7b）实现要点

### 纯函数与装配分离

`exam/statistics.py` 只做计算：输入是普通 dataclass（`QuestionInfo` /
`SubmissionInfo` / `AnswerInfo`），输出是可直接 JSON 序列化的 dict，**不碰数据库**。
`exam/stats_service.py` 负责 ORM → dataclass 的转换、落库与监考数据合并。

这样统计口径能用单测穷举边界（中位数偶数项、标准差单样本、分数段边界值、
小班分组人数），不必为每个口径都搭一份数据库夹具。

### 统计口径（改口径前先读这里）

- 只有**已提交**的答卷进入统计；仍在作答的不算，否则参考率与平均分会被中途状态污染。
- **待评判答卷计入**，但其主观题没分、总分偏低，因此 summary 带
  `pending_review_count`，前端必须显式提示「暂定值」。排除它们反而会静默丢数据。
- 参考率的分母是**名单人数**（含没来的），否则参考率恒为 100%。
- **正确率的分母是已提交答卷数**，漏答算没答对——这样才反映全班的掌握程度；
  想只看「答了的人对不对」应该看 `answered_count`。
- 标准差用**总体标准差**（除以 n），统计对象就是全班这个总体，不是抽样。
- **单样本不给标准差、不给百分位**，返回 `None`。0 会被误读成「毫无波动」；
  「超过了 0% 的同学」在只有 1 人时也没有意义。前端把 `None` 显示为「—」。

### 及格线：可配置，缺省 60%

规划书要求给及格率却没定义及格线，因此新增 `exams.pass_score`。
缺省按卷面满分的 60% 计算（`statistics.resolve_pass_score`）。
`exam_stats.pass_rate` 落库的是**已解析后**的及格率，而 `pass_score` 本身不落库——
它来自 `exams`，改一次及格线不需要重算历史快照。

### 实时计算 + 快照 upsert，不做「过期判定」

`GET /exams/{id}/stats` **每次实时计算**，并把规划书规定的字段 upsert 进
`exam_stats` / `question_stats`（幂等覆盖）。

不采用「读快照 + 过期重算」的原因：**人工重新评分不会改动 `submitted_at`**，
任何基于时间戳的过期判定都会漏判，老师改完分看到的还是旧统计。
班级规模下一次全量读取的成本远低于这个复杂度。

知识点掌握度**不落库**（表里没有对应列，也没有为它单独建表的必要），随每次计算返回。

### 读路径有 60 秒进程内缓存（2026-11 补充）

「实时计算」仍成立，但加了 `_STATS_CACHE`（`core/cache.py` 的 `SimpleCache`，TTL 60 秒）：
统计页刷新、导出三连发不必每次都全量拉题目 + 名单 + 答卷 + 事件 + 抓拍。
设计要点：

- **命中时返回深拷贝**——导出会往返回体里追加字段（`question_bank` 等），
  若返回共享对象会把缓存污染掉；
- **写路径主动失效**（`invalidate_exam_stats`）：答卷提交 / 超时结算
  （`_finalize_submission`）、人工评分、名单导入与删除、考试更新 / 软删 / 还原 /
  彻底删除共九处。TTL 只是兜底，正常操作后下一次刷新就是新数据；
- 命中时**跳过快照落库**——省一次 upsert 正是加缓存的目的之一；
- 多 worker 下其它进程最多沿用旧值到 TTL 到期，与 `core/cache` 的既有取舍一致；
  `conftest` 的 `clear_all_caches()` 会清掉它，测试互不污染。

### 区分度：必须定义分组边界行为

分组人数取 `ceil(n × 27%)`。**人数不足时退化为各取一半**（`2 × size > n`），
`n < 2` 时返回 `None`——否则小班会高低组重叠，区分度变成自己减自己。

区分度输出为百分数（−100 ~ 100）。前端用 `describeDiscrimination` 换算成
教育测量学口径（≥0.4 优秀 / 0.3–0.4 良好 / 0.2–0.3 尚可 / <0.2 偏低 /
负数 = 题目存疑），因为「0.42」对非教育测量的使用者没有意义。

### 分数段与及格线解耦

分数段按**得分率**固定 5 档（＜60 / 60–69 / 70–79 / 80–89 / ≥90）。
若让分段跟着可自定义的及格线漂移，两次统计就没法横向比较。

### 同一 IP / 指纹只标记不判定

`detect_shared_identities` 输出三级：`ip_groups`（共用出口 IP，机房常态，
仅记录）、`fingerprint_groups`、`strong_groups`（**同一 IP 且同一指纹**下多个学号
= 同一台设备换学号登录，前端单独强调）。

一个出口 IP 下几十个学号完全正常，把它当异常只会产生噪声并掩盖真信号。

### Decimal 会被序列化成字符串

`rate()` 返回 `Decimal`，若忘记转 `float`，FastAPI 的 `jsonable_encoder`
会把它编码成 `"50.00"`（**字符串**），前端 `50.00 + 1` 会静默变成 `"50.001"`。
这类 bug 不报错、只算错。

所有对外 payload 的数字一律经 `_opt_float`（内部 `float(_round(...))`）转换。
`tests/test_exam_stats.py` 里有专门的回归护栏
（`test_numeric_fields_are_numbers_not_decimal_strings`），新增统计字段时会被它兜住。

### 前端：ECharts 按需注册

`composables/useEcharts.ts` 只注册实际用到的图表与组件
（柱状图、雷达图 + Grid/Tooltip + Canvas 渲染器），**不注册未使用的饼图与图例**——
多注册一个就是白付的体积。实测去掉这两个后该分块从 536 kB 降到 501 kB。

图表容器常位于 `v-if` 分支里，挂载时还是 `null`，因此 `useChart` 除了监听 option，
还要**盯住容器 ref**，等它出现再补一次初始化。

知识点雷达图**需要至少 3 个维度**：少于 3 个点时雷达退化成一条线，
反而比列表更难读，此时改用条形列表。

### P7c 待补

导出（Excel 多 Sheet / CSV / JSON / PDF 单人报告）与彻底删除
（物理删除 + 磁盘抓拍清理 + 二次确认）。

## 二十四、导出与彻底删除（P7c）实现要点

### 导出同步生成，不引入任务队列

规划书 11.8 提到「大数据量导出用后台任务生成，完成后给下载链接」。
本项目**同步生成、直接返回字节流**：班级规模（几十人 × 几十题）下生成 Excel/CSV/JSON
都在几十毫秒量级，引入任务队列 + 临时文件 + 链接过期只会平添一套要维护的机制。
规模真的上去时再改（附录 A 的 D31）。

### 导出接口不套统一响应信封

它们直接返回文件字节流，浏览器用 `<a href>` 或 `window.open` 下载即可
（同源请求自动带上会话 Cookie）。这与题目/名单模板下载一致；
若套上 `{code, message, data}`，浏览器就只会把 JSON 当文件存下来。

文件名用 RFC 5987 的 `filename*=UTF-8''` 编码，否则中文标题会乱码或被截断。

### CSV 必须带 UTF-8 BOM

国内用户双击 CSV 默认用 Excel 打开，无 BOM 会整片乱码。
这与**导入**侧兼容 GBK 是同一个现实问题的两面：
读别人的文件要迁就 GBK，写给别人看的文件要用 BOM 自证编码。

### PDF 中文字体：reportlab 内置 CID 字体

内置的 Helvetica 系列不含汉字，直接画中文会变成黑块。
用 `UnicodeCIDFont("STSong-Light")`（Adobe 标准中文字体，reportlab 自带），
**不需要随包附带几 MB 的 TTF**。

额外好处：CID 字体自带 ToUnicode 映射，因此测试可以用 pypdf 把中文抽回来做断言，
而不是只能检查 `%PDF-` 魔数——「中文到底写进去没有」是可计算的。

雷达图用 canvas 图元手绘（reportlab 的标准图表库没有雷达图）；
逐题明细用 platypus 的 `Table`，自动分页。

**考生作答必须转义** `&` `<` `>`：reportlab 的 `Paragraph` 会按 XML 解析，
一条 `<script>` 作答会让整份报告生成失败。

### 百分比统一两位小数

后端算出来的是 `Decimal(…, 2)`，转成 float 后 `100.00` 会显示成 `100.0`，
同一张表里就会出现 `100.0%` 与 `50.00%` 两种精度。
导出的 `_percent` 统一 `f"{float(value):.2f}%"`。

### Excel 的筛选范围要排除摘要块

「总成绩」表末尾追加了一段统计摘要。筛选范围必须按**摘要之前**的数据范围设定
（`data_last_row = sheet.max_row` 要在写摘要前取），
否则摘要块被圈进筛选区域，一筛选就跟着消失。

### 彻底删除的两道闸门

1. **必须已在回收站**（`deleted_at IS NOT NULL`）。否则「彻底删除」就是随手可点的按钮，
   误操作的代价是整场考试数据消失。
2. **必须逐字输入考试标题**。标题是用户唯一能确定「删对了」的依据。

删除顺序：**先清磁盘再删库**。库删掉之后 `file_path` 就再也查不到了，
文件会变成孤儿；库侧由 `ON DELETE CASCADE` 连带清理（规划书 11.9）。

`_remove_proctor_dir` 刻意做成**同步函数**并由 `asyncio.to_thread` 调用：
既避免在 async 函数体里直接写阻塞文件操作（ruff ASYNC240 会拦），也便于直接单测。

### 不可逆操作要给「删除代价」预览

`GET /exams/{id}/purge-preview` 返回将删除的名单 / 答卷 / 作答 / 题目 / 监考事件 /
抓拍文件数量，前端在确认框里逐项列出。
只说「确定要删除吗」，没人知道会丢多少东西。

### 软删除的二次确认（补上 33007）

`EXAM_DELETE_NEEDS_CONFIRM`(33007) 在 P6b 就声明了却一直没用。
现在：**有待评判答卷时软删除必须显式确认**（`DELETE /exams/{id}?confirm=true`）。
不直接拒绝，只要求确认——刚考完还没评卷是常态，不让删反而会逼人去改数据库。

检查顺序上「进行中」优先于「待评判」：进行中的考试一律禁止删除（规划书 11.9），
连二次确认的机会都不给，必须先「结束」。

### 回收站里的考试仍可导出

`stats_service._require_exam` 有个 `allow_deleted` 开关，只有导出路径传 `True`。

理由：「先软删 → 导出留底 → 确认无误再彻底删」正是两步删除的正常用法。
若导出也按「已删除即不存在」处理，用户就没机会在删之前留一份底。
统计页与单人报告是实时工作视图，已删除的一律 404。

### 测试要点

- **导出测试要把文件读回来逐格比对**，而不是只看状态码：
  「接口返回 200 但表格是空的」是这类功能最常见的失败形态。
  Excel 用 openpyxl 读回、CSV 用 `csv.reader` 解析、JSON 直接 `json.loads`、
  PDF 用 pypdf 抽文本。
- **考试要先「结束」才能删**。测试里忘了这步会得到 33006 而不是预期的 33007——
  这正是规划书 11.9 的正确行为，别把它当成 bug。
- **上传目录跨用例不清空**（`conftest` 只在会话开始清一次），而 `exam_id` 会重复
  （每个用例都 TRUNCATE 库表）。断言「删了几个抓拍文件」之前，
  要先 `shutil.rmtree` 掉同名目录。
- `_exam_with_snapshot` 这类助手内部已调 `setup_account`，
  外面**不能再调一次**，否则撞上「初始化已完成」(20004)。

### P8 待补

Meilisearch 集成与聚合搜索。

## 二十五、搜索（P8）实现要点

### 三层验证，各管一段

搜索是唯一依赖**外部服务**的模块，因此验证拆成三层，缺一层就有盲区：

| 层 | 文件 | 验证什么 | 需要真引擎？ |
|---|---|---|---|
| 服务层单测 | `tests/test_search.py` | 分组、类型过滤、题目隔离、写入钩子、降级路径 | 否（内存假引擎） |
| 请求契约 | `tests/test_search_meili_contract.py` | 我们发出的**请求形状**与**响应解析** | 否（本地录制服务器） |
| 真机集成 | `tests/test_search_meili.py` | 分词、过滤语义、任务时序 | **是**（默认跳过） |

**假引擎刻意保持「笨」**：filter 只支持 `status = N` 与 `exam_id = N` 两种形式。
多支持一种语法就多一份「假引擎行为与真实引擎不一致」的假象。

契约测试用 `http.server` 起一台本地录制服务器，按 Meilisearch 的 HTTP 协议回应，
断言我们发出去的每一个请求。它能抓到「方法名写错、参数名写错、响应字段读错」这类问题
——本次就抓到 `get_all_stats()` 返回的是 pydantic 模型，
直接 `dict(model)` 得到的是 `database_size` 而 API 用的是 `databaseSize`。

**它验证不了引擎的行为是否如文档所述**。中文分词尤其关键：Meilisearch 默认按空白与
标点切词，若中文按整句成词，「青瓷」就搜不到「青瓷与诗」——这条只能靠真机跑
`test_search_meili.py`。

### 搜索是可选依赖，绝不能拖垮主流程

- **写入侧**：索引推送走 `BackgroundTasks`，异常全部吞掉只记日志。博客照常能写，只是搜不到。
- **读取侧**：引擎挂了抛 `SEARCH_UNAVAILABLE`(34001) 而不是 500——
  搜索坏了不该让前端看到「服务端错误」这种无从下手的提示。
- `MEILI_ENABLED=false` 时 `get_provider()` 返回 `None`，写入侧静默跳过，
  读取侧统一 34001。**注意不是「降级为 SQL LIKE」**（早期注释写错了）。

测试里默认注入假引擎，否则博客/题目的写接口会真的去连 `127.0.0.1:7700` 并等超时，
每个用例白等几秒，整个套件会慢到不可用。

### 题目检索必须带 exam_token

考题在开考前是保密的。若允许跨考试检索，任何人都能把别人的卷子搜出来。
因此 `type=question` 强制要求 `exam_token`，并**复用考生入口的两道校验**：

```python
exam = await submission_service.require_exam_for_take(db, token)   # 存在 + 未软删
submission_service.ensure_exam_open(exam)                          # 未发布/未开始/已结束
```

第二道容易漏：`require_exam_for_take` 只查存在与软删除，**不查开放状态**。

索引文档里**不存 answer / analysis**，从根上杜绝「搜题目把答案带出来」。

### 只索引已发布的文章

草稿进索引等于把未完成内容放到公网搜索里。`sync_post` 按状态分流：
已发布则写入，草稿或已删除则从索引移除。检索时还额外加 `filter=status = 1`，
防住历史脏数据。

### 整场重推题目时先按 exam_id 清旧文档

导入题目支持 `replace`。只 upsert 的话，被替换掉的题会永远留在索引里
（直到下一次全量重建）。因此 `sync_exam_questions` 是：

```python
await delete_by_filter(QUESTIONS_INDEX, f"exam_id = {exam_id}")   # 先清
await upsert_documents(QUESTIONS_INDEX, documents)                # 再写
```

同理，考试被删除或进回收站时要摘掉它的题目（`schedule_exam_questions_drop`），
还原时再推回去。

### 索引设置是异步任务，必须等它落地

`update_settings` 返回的是任务，不等它完成就写入，会因 `filterable_attributes`
还没生效而失败。`ensure_indexes` 里逐个 `wait_for_task`。

### 高亮片段不能直接 v-html

命中片段里的 `<em>` 是**搜索引擎**插入的，而片段原文来自用户内容、**没有被转义**。
前端用 DOMPurify 只放行 `<em>` 一种标签：

```ts
DOMPurify.sanitize(value, { ALLOWED_TAGS: ['em'], ALLOWED_ATTR: [] })
```

**标题也要取高亮版本**。引擎侧配了 `attributes_to_highlight`，
但 `_hit()` 一开始只读纯文本 `title`，把 `_formatted.title` 丢掉了——
结果是「标题命中在哪」看不出来，而引擎其实已经算好了。
现在优先取 `_formatted`，取不到才退回纯文本。

### 没有 Meilisearch 时如何验证前端

E2E 里搜索相关的两步写成**双分支**断言：

- 有结果（`.count` 存在）→ 必须渲染出条目，且高亮 `<em>` 真的在 DOM 里
  （顺带验证 DOMPurify 没把标签一起清掉）；
- 无结果 → 必须给出可读提示（「搜索服务暂不可用」/「搜索功能未启用」），不能白屏。

于是同一份脚本在两种环境下都能跑：

| 环境 | 走的分支 | 验证到什么 |
|---|---|---|
| 未启用搜索（新克隆仓库的默认状态） | unavailable | 路由、API 客户端、错误分支不崩 |
| 指向真实 Meilisearch 或 Meilisearch 形状的桩 | results | 结果渲染、分组、高亮净化 |

本机因为下不到 Meilisearch 二进制，用了一个 `_smoke/meili_stub.py`（不提交）
按 Meilisearch 的 HTTP 协议回应，把后端指向它（`MEILI_ENABLED=true MEILI_MASTER_KEY=devkey`
作为环境变量启动 uvicorn，环境变量优先于 `.env`），从而跑通 results 分支。

### 每日全量重建靠外部定时任务

项目不引入调度组件（与 D18 的惰性超时同理）。1Panel 里加一条定时任务：

```bash
curl -X POST https://admin.example.com/api/search/rebuild \
  -H "Cookie: <管理员会话>"
```

端点**同步执行**并返回各索引文档数：调用方是定时任务，需要知道这次到底成功没有。

### 部署 Meilisearch

```bash
./meilisearch --master-key "<强随机串>" --db-path /www/data/meilisearch --no-analytics
```

`MEILI_MASTER_KEY` 必须与启动参数一致；生产建议只监听 `127.0.0.1:7700`，
由后端进程访问，不对外暴露。

### 本机无法下载 Meilisearch 时的替代验证

GitHub release 的 CDN（`objects.githubusercontent.com`）在部分网络环境下会被重置，
`api.github.com` 能通但资源下不来。此时：

1. 服务层与契约层测试照常跑（不依赖真引擎）；
2. `test_search_meili.py` 会跳过，**必须在能访问 CDN 的机器上补跑一次**；
3. 不要因为「测试全绿」就认为分词与过滤语义已经验证过了。

### P9 / P10 待补

AI 前端入口（P9）；生产部署与备份演练（P10）。

## 二十六、AI 前端入口（P9）实现要点

后端 AI 骨架在 P5 就位（`AIProvider` 协议 + `OpenAICompatibleProvider` + `AIService`），
P9 只是把三个端点接进界面：

| 端点 | 用在哪 |
|---|---|
| `GET /api/ws/ai/status` | 决定 AI 入口是否渲染 |
| `POST /api/ws/ai/parse-todo` | 待办页：一句话 → 预填表单 |
| `POST /api/ws/ai/summarize` | 笔记页与博客编辑器：摘要 / 改写 |

### 未启用时整个入口不渲染

判断放在组件内部（`AiTextAssist` 自己 `v-if="enabled"`、待办页 `v-if="aiEnabled"`），
**不靠调用方加 `v-if`**——调用方总会忘，而「点了才发现不能用」是最差的交互。

`useAI` 的状态用模块级单例缓存 + in-flight Promise 去重：一次会话里不会变，
没必要每个组件各拉一次，也不会在打开页面时连发三次请求。
后端不可用时按「未启用」处理，AI 入口整体隐藏，页面其余部分照常工作。

### 解析结果只预填，不直接落库

AI 对时间与优先级的理解并不可靠。解析结果填进表单，用户扫一眼再点「添加」，
比事后去列表里改便宜得多。

### 结果先看后应用，且落点按场景区分

AI 输出不可控，**直接覆盖用户正文是不可接受的**。统一流程是：
调用 → 展示结果 → 用户点「应用」或「丢弃」。

应用落点由父组件决定，因为只有它知道上下文：

| 场景 | 摘要 | 改写 |
|---|---|---|
| 笔记 | 以 `> ` 引用块插到**正文开头**（笔记的摘要读起来就该在最上面） | 有选中替换选中，否则替换全文 |
| 博客编辑器 | 填入 `summary` 字段（文章摘要本来就该是「一句话概述」，不该往正文里塞） | 同上 |

### 处理哪段文本由视图层决定

「有选中就处理选中，否则处理全文」这个判断留在视图层——只有编辑器知道有没有选区。
选中状态通过 textarea 的 `@select` / `@keyup` / `@mouseup` 同步到 `selectedText`。

### 没有 AI 上游时如何验证

与搜索同理，E2E 的三步写成**双分支**：

- AI 启用 → 验证完整交互（解析→预填的三个字段、摘要→写入正文、摘要→填入字段）；
- AI 未启用 → 验证入口**确实不渲染**。

本机没有可用上游，于是写了个 OpenAI 兼容的桩（`_smoke/ai_stub.py`，不提交），
后端用环境变量启动即可跑通启用分支：

```bash
AI_ENABLED=true AI_API_KEY=test AI_BASE_URL=http://127.0.0.1:8899/v1 AI_MODEL=stub \
  .venv/Scripts/python.exe -m uvicorn app.main:app --port 8000
```

实测两种配置下 E2E 均 35 步全绿。

> 写桩时踩到一个坑：`json.loads(bytes)` 在非 UTF-8 输入下抛的是 **`UnicodeDecodeError`**，
> 不是 `JSONDecodeError`。只捕后者会让请求处理线程直接挂掉、客户端收到空响应
> （curl 显示 `HTTP 000`），排查时容易误判成「服务没起来」。

### P10 待补

生产部署（1Panel + OpenResty 反向代理、启动脚本、备份恢复演练）与上线前检查。

## 二十七、部署与运维（P10）实现要点

### 三个脚本的分工

| 脚本 | 在哪跑 | 职责 | 关键设计 |
|---|---|---|---|
| `release.sh` | **开发机** | 门禁 → 构建前端 → 打包成 `.tar.gz` + 校验和 | 包里不含 `.env` / `logs` / `uploads` / `.git` / `node_modules` |
| `deploy.sh` | **服务器宿主** | 加锁 → 预检 → 备份数据库 → 建运行目录 → 提示重启容器 | 任一环节失败**立即中止**；迁移前自动备份并校验完整性 |
| `backend/manager.sh` | **仅本地开发** | 启停：`start` / `stop` / `restart` / `status` / `logs` / `health` | 启动后**轮询健康检查**，不只报告「进程起来了」 |

**生产环境的后端起停者是 Docker，不是 `manager.sh`**。后端跑在 1Panel
「运行环境 → Python」创建的容器里，项目目录挂载宿主 `backend/`，
启动命令把「装依赖 → 迁移 → uvicorn」三步串起来：

```bash
pip install --no-cache-dir -r requirements.txt \
  && alembic upgrade head \
  && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
```

因此 `deploy.sh` **不装依赖、不跑迁移、不启停服务**——它只做宿主机侧的准备，
把代码更新搞定后再 `docker restart qingci-web` 让启动命令重跑一遍。

### 为什么发布物是一个压缩包，而不是「服务器上 git pull」

这条是刻意选的，不是省事：

1. **发布即快照**。包里是什么，服务器上就跑什么。不会出现「服务器上偶发多出几个
   本地改动」——那种问题只能靠 `git status` 才发现，而生产机上本来就不该有工作区。
2. **服务器上是「不可变发布」**。回滚 = 换目录，几秒钟，不用等重新拉代码、重装依赖。
3. **服务器不需要 Node**。前端在开发机构建好放进包里，生产机少一整条工具链。

代价是每次发版都要在开发机上构建。这个代价换来的是「服务器上没有构建工具，
也就没有构建工具版本不一致导致的诡异问题」。

### 包里刻意排除的东西

| 排除 | 理由 |
|---|---|
| `.env` | 含 `SECRET_KEY` / `FERNET_KEY` / 数据库口令。发布包可以随便传，`.env` 单独保管 |
| `logs/`、`uploads/`、`.backups/` | 运行产物与用户数据。**覆盖式解包会把用户上传的文件顶掉**，所以升级时要先迁 `uploads` |
| `.venv/`、`node_modules/` | 平台相关，到服务器上重建 |
| `frontend/src` | 服务器上没有构建工具，带源码只会让人误以为要 `npm install` |
| `_smoke/` | 排查脚本，不属于产品 |

`release.sh` 用 `tar -cf - | tar -xf -` 做复制而不是 `rsync`：
Windows 的 Git Bash 上没有 `rsync`，而这个脚本要在开发机上跑。

`BUILD-INFO.txt` 里明确写「前端产物：已包含 / 未包含」。
静默缺 `dist` 是发布环节最容易也最费时的误判——站点打不开，第一反应会去查反代。

### 服务器端部署脚本的三处设计

1. **目录锁防并发**（`.deploy.lock`，用 `mkdir` 做原子获取）。
   两个人同时发版、或者手贱连点两次，会让迁移撞在一起。
   用 `mkdir` 而不是 `flock`：后者在 Git Bash 上不可用，而这个脚本要能在本地验证。
2. **`logs/` 与 `uploads/` 必须显式 `mkdir -p`**。包排除了它们，缺了目录
   uvicorn 起不来、上传会 500。
3. **`--check-only` 模式**：只读检查目录、前端产物、`.env`、容器状态、数据库目标。
   生产上排障第一步就是它，比 `./deploy.sh` 猜要安全。

### 容器方案带来的三个新坑（写脚本时踩过）

1. **`.env` 的 `DATABASE_URL` 主机位不能写 `127.0.0.1`**。容器里那指向容器自身，
   连不到 MySQL。要填 **MySQL 容器的 IP**（1Panel「容器」列表的「IP 地址」列，
   形如 `172.18.0.2`；用容器名也行，重建后 IP 会变、名字不变）。
   `host.docker.internal` 是 Docker Desktop 的写法，1Panel 的 Linux 环境没有内置解析。
   `deploy.sh` 会主动识别 `127.0.0.1` / `localhost` / `host.docker.internal`
   并给出告警——这是容器化后最隐蔽的失败模式，因为报错要等到第一次真正查库才出现。
2. **宿主机上通常没有 Python，也读不了 `.env`**。脚本原本用 Python 解析 DSN
   来打印数据库目标，容器方案下这一步经常失败。这不是错误，脚本会降级为提示
   「请在容器里查」，而不是把它当成配置问题。
3. **找宿主机 Python 时要真的执行一次**。Microsoft Store 的 `python3` 是占位符：
   有可执行位（`-x` 通过），一跑就报错退出。所以 `find_host_py` 里加了
   `_py_works()`，真的跑 `"$py" -c "pass"` 才算数。

### 部署脚本最怕「前半段成功、后半段失败」

所以每个环节都 `|| fail`，绝不在半成品状态继续往后跑。迁移是唯一可能造成
**不可逆数据变更**的步骤，因此：

- 迁移前自动 `mysqldump` 到 `.backups/`；
- **校验文件里有 `Dump completed` 标记**——`mysqldump` 失败时也会留下半截文件，
  只看「文件存在」会误判。

数据库连接参数从 `.env` 读（用 Python 解析 DSN），不把口令写死在脚本里。
注意 Windows 上 Python 输出 CRLF，`readarray` 只按 `\n` 切会残留 `\r`，
让 `mysqldump` 报「Unknown suffix '\r' used for variable 'port'」——脚本里加了 `tr -d '\r'`。
### manager.sh 的三处改进（现在只服务于本地开发）

容器方案下生产的启停、开机自启、日志分别归 1Panel、容器自启策略、`docker logs`，
`manager.sh` 保留为**本地开发**的启停工具。它的这三处设计仍然有价值：

1. **目录按脚本位置推导**（`QINGCI_APP_DIR` 可覆盖）。硬编码 `/opt/...`
   让脚本换个部署位置就失效，也无法在本地验证。
2. **启动后轮询健康检查**。只报告「进程起来了」是不够的：配置错误、端口被占、
   迁移没跑都会让进程活着但不服务。失败时打印 `manager.log` 尾部。
3. **stdout 与 loguru 分文件**：`logs/manager.log`（uvicorn 启动信息、崩溃栈）
   与 `logs/app.log`（应用日志，带轮转）。写同一个文件会同时出现
   「两个写入者交错」与「loguru 轮转改名后 shell 仍握着旧 inode、日志看似消失」。

> 生产的日志查看方式是 `docker logs -f --tail 100 qingci-web`（stdout，含未捕获
> 崩溃栈）+ `backend/logs/app.log`（挂载目录里，loguru 写、自动轮转）。
> `logs/manager.log` 在生产**不再产生**——那是 shell 重定向的产物。

> 写 shell 时注意重定向顺序：`tail ... 2>/dev/null >&2` 里的 `>&2` 复制的是
> **已被改成 `/dev/null` 的 fd2**，输出会被静默丢弃。这个 bug 恰好出现在
> 「启动失败时打印日志」这条路径上——最需要它的时候它不工作。

### 多 worker 下 Passkey 挑战必须跨进程

`manager.sh` 用 `--workers 2` 启动（生产容器启动命令里同样是 `--workers 2`），
而 Passkey 的挑战在 `begin` 时生成、`finish` 时校验。
若挑战存在**进程内存**里，两次请求落到不同 worker 就会随机失败。
`StatelessChallengeStore`（HMAC 签名，无服务端状态）正是为此存在，
但此前所有测试都跑在单进程的 TestClient 上，**这个假设从未被真实多进程验证过**。

P10 补上了这次验证，并做了**反向对照**（否则「0 失败」可能只是因为请求恰好都落在同一个 worker）：

| 挑战存储 | 2 worker 下的结果 |
|---|---|
| `StatelessChallengeStore`（当前实现） | 注册 12 轮 + 登录 6 轮，**0 失败** |
| `InMemoryChallengeStore`（反向对照） | 第 3–12 轮注册全部报「挑战已失效」 |

验证脚本见 `_smoke/multiworker_passkey.py`（不提交）。两个注意点：

- **必须每次新建连接**。httpx 默认复用长连接，同一连接会被同一个 worker 一直服务，
  测试就成了空转；但又**必须保留会话 Cookie**（否则后台端点一律 401），
  所以只能自己管 Cookie 罐。
- 脚本要求**空库**。账号已存在时拿不到会话，后续 401 与「挑战跨不跨进程」无关，
  脚本会直接停下并提示重置数据库。

### 生产环境的默认差异

| 项 | 开发 | 生产 | 覆盖方式 |
|---|---|---|---|
| 错误响应 `detail` | 有 | **无** | `EXPOSE_ERROR_DETAIL=true` |
| `/docs`、`/openapi.json` | 开 | **关** | `API_DOCS_ENABLED=true` |

理由：字段名与校验原因能帮攻击者推断内部结构，完整 schema 更是一份免费的内部说明。
服务端日志始终记全，排障不受影响。

### OpenResty 配置里最容易漏的一条

```nginx
location ^~ /uploads/proctor/ { return 404; }
```

漏了它，考生的屏幕截图就是**公开可下载的**。应用层虽然注册了拦截路由，
但生产环境由 OpenResty 直服 `/uploads`，会绕过应用。

配置模板在 `deploy/openresty/`：`qingci-locations.conf`（各站点 include 的片段）
与 `qingci-web.conf.example`（完整 server 块示例）。

`/api` 转发必须带上 `X-Real-IP` 与 `X-Forwarded-For`，否则监考记录的 IP 全是代理地址。

### 上线前检查清单

见 `docs/launch-checklist.md`，按「发布包 → 环境变量 → 数据与迁移 → 反向代理 →
服务与进程 → 搜索 → 功能自检 → 移动端与隐私 → 回滚预案」九段走，
每项都有可执行的验证方式。

完整部署教程（从构建发布包到服务器上跑起来）见 `docs/deploy-guide.md`。

### 恢复演练的两条实测结论

- **不要用 `information_schema.table_rows` 校验恢复结果**：它是 InnoDB 的估算值，
  刚恢复完的表显示 0，看起来像数据丢了。用 `SELECT COUNT(*)`。
- **校验备份文件完整性**：看有没有 `Dump completed` 标记。

## 二十三、P7b 修掉的两个真实缺陷

这两个都不是新写错的代码，而是 P6b 起就潜伏、直到 P7b 的 E2E 才暴露的问题。
记录下来，因为它们都属于「不报错、只算错」的类型。

### 1. 自动保存的防抖与提交竞态（丢分）

考生端保存作答有 800ms 防抖。考生选完最后一个选项**立刻**点提交时，
这一题还没发出去，交卷就发生了 → 该题按未作答处理，**直接丢分**。

修复（`ExamPanel.doSubmit`）：提交前

```ts
cancelPendingSave()   // 取消 800ms 防抖
await flushSave()     // 补发当前题
await waitForSaves()  // 等所有在途保存落地（含切题时 fire-and-forget 的那些）
```

`waitForSaves` 依赖一个在途请求集合：`go` / `jump` 切题时的保存是
fire-and-forget，若不等待，考生切完题立刻交卷同样会丢上一题。

**为什么 P7a 的 E2E 没发现**：它只断言了答卷状态是「已完成」——而状态与得分无关，
一题没答也照样是「已完成」。P7b 加了「总分 5 / 5」的断言才把它逼出来。

### 2. `upsert_answer` 新建分支漏字段（每题耗时永远是空）

`submission_repository.upsert_answer` 在**新建**分支里没有写 `time_spent_sec`，
只在更新分支里赋值。后果：一道题如果只保存过一次（正是上面那个「选完立刻交卷」
的场景），耗时永远是 `NULL`，报告页的「每题耗时」全是「—」。

修复：新建分支的构造函数补上 `time_spent_sec=time_spent_sec`。

排查这类问题的手法值得复用：**先在客户端埋探针确认「到底发出去了没有」**。
这次在 `sendAnswer` 里把 `sessionStorage.setItem('__saveProbe', ...)` 打出来，
一眼看到 `seconds: 2` 确实发了，于是问题必然在后端——省掉了一半的猜测范围。

### 重启服务才能验证后端改动

`uvicorn` 不带 `--reload` 时不会加载新代码。这次改完 `upsert_answer` 后 E2E 仍然失败，
一度以为是修复无效，实际是**运行中的进程还是旧代码**。改后端后要么用 `--reload`，
要么重启进程再验证。



---

## 二十八、视觉主题与外观自定义（二次元改版）实现要点

用户最初的反馈只有一句：「页面都是全黑的，我要背景可以自定义的，导航栏要用悬浮玻璃，
主打二次元风格」。这一节记录落地方案，以及**为什么这么做**。

### 三层结构：改外观时按这个顺序找

| 层 | 位置 | 职责 |
| --- | --- | --- |
| 变量层 | `frontend/src/styles/global.css` 的 `:root` | 颜色、圆角、阴影、玻璃模糊强度。**绝大多数样式只引用变量** |
| 背景层 | `.app-bg` / `.app-bg__image` / `.app-bg__veil` | 夜空渐变或自定义背景图 + 模糊 + 遮罩 |
| 基础组件层 | 同文件的「基础组件层」一节 | 按钮、输入框、卡片、面板、标签、徽章、提示条、表格的原子外观 |
| 组件层 | 各 `.vue` 的 `<style scoped>` | **只放布局**（padding / font-size / flex / width），不放颜色 |

关键设计：**变量是唯一来源**。想换整体色调，只改 `:root` 里的 `--color-accent`
与 `--gradient-accent` 即可；想换某个组件，先在变量层找有没有对应的语义变量。

### 背景层：无图时不能叠遮罩

```css
/* 没有自定义图时也不叠遮罩 */
.app-bg--plain .app-bg__veil {
  display: none;
}
```

这是本次最要紧的一个坑。遮罩（`--bg-dim`）的用途是「图片上压文字」的可读性保险，
但最初的实现是**无条件**叠一层 58% 的深色，把夜空渐变又压暗了一遍——
结果就是「设了彩色背景却还是全黑」。

排查手段：截图后统计像素，而不是用眼睛判断。

```
页面             平均亮度      近黑占比
home         0.0125    98.32%     ← 遮罩叠加，实际是纯黑
blog         0.0501    23.76%     ← 修好后
```

纯黑页面的平均相对亮度在 0.007–0.02、近黑像素占比 94–100%；带渐变的主题应在
0.03 以上、近黑占比 35% 以下。这两个数就是判据。

### 基础组件层：为什么要抽

改造前 `.button` 在 22 个组件里各写一份、`.input` 7 份、`.badge` 10 份……
合计 **402 条重复声明**。抽查后发现规律非常清晰：

- **视觉属性**（`border` / `border-radius` / `background` / `color` / `cursor` /
  `transition`）**完全一致**；
- **布局属性**（`padding` / `font-size` / `flex` / `width`）各不相同。

于是：视觉属性上收到全局，布局属性留在组件。抽取由
`_smoke/unify_base_classes.py` 完成（带预演模式，可重复执行，幂等）。

**为什么组件里必须删干净**：组件是 `scoped` 的，`.button[data-v-x]` 的特异性
高于全局 `.button`。只要组件里还留着 `background: transparent`，全局的玻璃底
就永远不生效——这类「改了没反应」的问题最难查，因为两边代码看起来都对。

**`.item` 是刻意的例外**。它在项目里有两种语义：

- 后台列表的「分隔行」——靠 `border-bottom` 分行；
- 博客 / 归档里的 `<li>` 包裹层——真正的视觉是内部的 `.item__link`（自带边框圆角）。

统一到全局会让后者凭空多出一条线。发现方式：写了个检查脚本，枚举「模板里用了
但本地没定义」的类名，33 处候选里剔掉 `v-for="item in items"`、`type="button"`、
`@input` 这类误报后，真正需要确认的只有 2 处——正是这两处。
脚本见 `_smoke/check_base_class_usage.py`。

### 主题的运行时注入

后端 `site_config.theme`（JSON）→ 前端 `stores/site.ts` 的 `applyTheme()` →
`utils/theme.ts` 的 `applyThemeVars()` → 写入 `documentElement.style`。

两个约束：

1. **写入前先清空全部受管变量**（`MANAGED_THEME_VARS`）。否则用户清掉背景图后，
   内联样式里的旧 `--bg-image` 会残留，图片层继续显示。
2. **`update_config` 对 `theme` 做合并而不是替换**。后台只提交脏字段，
   整体替换会把没提交的项清空。

`utils/theme.ts` 是纯函数模块（`hexToRgba` / `isValidHexColor` / `buildThemeVars`），
因此有 15 个单测覆盖，不需要起浏览器。

### ECharts 画布读不到 CSS 变量

图表是在 `<canvas>` 上画的，`getComputedStyle` 那套对它无效。因此
`composables/useEcharts.ts` 里的 `CHART_THEME` / `BAND_COLORS` 是**硬编码的色值**，
必须与 `global.css` 的调色板手动保持一致。改主题色时**两处都要改**——
这是本次唯一无法靠变量消除的重复。

### 验证：用判据而不是「看一眼」

```
CHROME=/path/to/chrome node _smoke/visual_check.mjs   # 7 个公共页面：截图 + computedStyle
CHROME=/path/to/chrome node frontend/tests/e2e/smoke.mjs   # 末尾附带 8 个后台页面截图
./backend/.venv/Scripts/python.exe _smoke/visual_analyze.py  # 像素统计 + 断言
```

`visual_analyze.py` 断言四类东西：

1. **亮度**：平均相对亮度 ≥ 0.03，近黑像素占比 ≤ 35%；
2. **对比度**：正文对有效背景 ≥ 4.5，次要文字 ≥ 3.0（WCAG AA）；
3. **悬浮导航**：`position` 为 `sticky`/`fixed` 且 `backdrop-filter` 含 `blur`。
   前台查 `.shell__header`，后台查 `.admin-nav`；
4. **基础组件层**：按钮圆角 ≥ 100px（胶囊）、纯按钮背景不透明且带模糊、
   主按钮底为渐变、卡片/面板有 `box-shadow` 与模糊。

后台页面在登录态下才能打开，公共截图脚本覆盖不到，所以复用 E2E 已建立的会话
在末尾补 8 张后台截图（`report-admin.json`）。另写一个脚本就得重造虚拟认证器与
Passkey 注册流程，成本远高于多跑几秒。

**注意两个探针陷阱**（都踩过）：

- `getPropertyValue()` **只认 kebab-case**。传 `borderRadius` 会静默返回空串，
  断言看起来「通过」其实什么都没测。已改为传 `border-radius`；
- 断言规则表的键必须与探针选择器**逐字一致**，否则规则被静默跳过。
  现在键名对不上会直接报错。`.button` 的探针特意写成
  `.button:not(.button--primary)`——主按钮的底是 `background-image` 渐变，
  `background-color` 本就透明，混在一起会误判成「玻璃底没生效」。

### 本地预览：账号状态

E2E 走的是首次初始化流程，用的是**虚拟认证器**注册的 Passkey。跑完之后库里
留下一个真人无法登录的账号（没有对应的 Passkey，也不知道 TOTP 密钥）。
要进后台预览，先清掉认证状态：

```bash
cd backend && .venv/Scripts/python.exe ../_smoke/reset_auth.py        # 预演
cd backend && .venv/Scripts/python.exe ../_smoke/reset_auth.py --yes  # 真删
```

它只删 `sessions` / `recovery_codes` / `totp_secrets` / `passkey_credentials` /
`users` 五张表，**不动内容**（文章、分享、待办、笔记、考试、站点配置都保留），
清完访问 `/admin/setup` 用自己的设备重新初始化即可。

---

## 二十九、密码认证与两条登录路径（附录 A D50）实现要点

规划书原设计是「Passkey 为主、TOTP 为第二因子」，**完全没有密码**。按实际使用需要
补上了密码这条腿，并把 TOTP 从「Passkey 之后强制」改成「密码之后按需」。

### 目标流程

| 场景 | 步骤 |
| --- | --- |
| 首次初始化 | 用户名 + **密码** → 注册 Passkey（**必需**）→ 绑定 TOTP（**可选**）→ 绑了才有恢复码 |
| 日常登录 A | **Passkey 断言 → 直接签发会话**（不再要求动态码） |
| 日常登录 B | 密码 → 已绑 TOTP 则要求动态码/恢复码；未绑则直接签发会话 |

### 三个必须理解的取舍

**1. TOTP 必须是可选的。** 否则「初始化时跳过了 TOTP」的账号永远无法用密码登录——
`password + totp` 里的 totp 不存在时，那条路径就断了。
所以第二因子的判据是「**是否已绑定**」而不是「账号是否存在」。

**2. Passkey 免除 TOTP 是有意的降级。** Passkey 本身已含「设备持有 + 生物识别/PIN」
两道，再叠动态码只是每次多一步。**这条被测试固化**：
`test_passkey_login_skips_totp_even_when_bound` 断言 Passkey 登录后
`status == 'authenticated'` 且响应里**没有** `pending_token`。
哪天要改回强制二次因子，这个用例会失败，提醒去更新 D50 的说明——
**不要**直接改测试了事。

**3. 密码是「一条腿」，不是「唯一的锁」。** 因为站点没有邮箱，发不了重置链接。
如果只靠密码，忘记密码就等于账号永久丢失。因此：
- Passkey 在初始化时是**必需**的（它也是丢密码时的主要退路）；
- 已绑 TOTP 的账号可以用**恢复码**替代动态码；
- 最后还有服务器端的 `python -m app.cli reset-password` 兜底——
  能登上服务器的人按定义就是这台机器的所有者。

### 密码强度：为什么不做复杂度规则

采用 NIST SP 800-63B 的建议：**长度优先**，不强制大小写数字符号混合。
强制混合只会促使用户写出 `P@ssw0rd1` 这类「满足规则但很弱」的密码。

规则集中在 `app/modules/auth/password.py` 的 `validate_password_strength`（纯函数）：

| 规则 | 理由 |
| --- | --- |
| ≥ 10 位 | 长度是强度的主要来源 |
| 不等于用户名（忽略大小写） | 最常见的「看似合规」弱密码 |
| 不在常见弱口令表 | **这是最小集合，不是完整字典**（未接 HaveIBeenPwned） |
| 不是同一字符重复 | `aaaaaaaaaaaa` 长度够了但毫无熵 |
| 不是连续顺序字符 | `0123456789` / `abcdefghijkl` 同理 |
| 首尾无空白 | 几乎总是误粘贴，且会让「看着一样」的密码对不上 |

函数返回**给用户看的中文原因**而不是布尔值——前端要能直接显示「为什么不行」，
否则用户只会反复试到放弃。

### 防爆破：计数必须落库

连续失败按指数退避锁定：5 次 → 30s，6 次 → 60s，翻倍封顶 15 分钟。
`lock_seconds_for()` 是纯函数（有单测覆盖边界与封顶）。

**计数存在 `users.failed_login_count` 而不是进程内存**：
服务以 `--workers 2` 启动（本地 `manager.sh`、生产容器启动命令相同），
进程内计数等于把爆破次数翻倍。

两个容易忽略的行为：

- **锁定期间正确密码也挡住**。否则爆破只要「猜中前先等」就绕过了。
- **Passkey 登录成功也清零计数**。否则用户明明能用 Passkey 进来，
  却还被密码的锁挡着改不了密码——这就成了自己把自己锁死。
  同理，`app.cli reset-password` 也会一并解锁。

### 改密码会作废其它会话

`change_password` 成功后调用 `repo.delete_other_sessions(user_id, keep_token_hash)`，
**保留当前设备、踢掉其余会话**。理由是密码可能已经泄露给别人。
所以路由层必须把当前 Cookie 里的 token 传进来（`SessionToken` 依赖），
否则会把改密码的这台设备也踢下线。

### 错误码的语义区分（前端要据此给不同引导）

| 码 | HTTP | 场景 | 前端应做什么 |
| --- | --- | --- | --- |
| 20007 `PASSWORD_INVALID` | 401 | 密码错误 / 没证明身份 | 提示「账号或密码不正确」 |
| 20008 `PASSWORD_TOO_WEAK` | 400 | 密码不合规 | **直接显示后端给的原因**，让用户改 |
| 20009 `LOGIN_LOCKED` | 429 | 锁定中 | 显示「还有 N 秒」，不要反复重试 |
| 20010 `PASSWORD_NOT_SET` | 400 | 账号未设密码 | 引导改用 Passkey |
| 20011 `PASSKEY_REQUIRED` | 409 | 试图删掉最后一枚 Passkey | 提示先注册新设备 |

`PASSWORD_TOO_WEAK` 刻意用 **400 而不是 401**：这不是「凭据错误」而是「入参不合规」，
前端要区分「提示怎么改」与「账号密码不对」两种完全不同的处置方式。

### 服务器端 CLI（`app/cli.py`）

```
python -m app.cli status            # 账号状态
python -m app.cli reset-password    # 重置密码（交互式）
python -m app.cli unlock            # 只解锁
```

两个设计点：

- **默认交互式输入**（`getpass`），不提供 `--password` 参数——那会让密码进入 shell 历史。
  需要脚本化时用 `--stdin`。
- **`run()` 的 `session_factory` 可注入**。生产是独立进程，用默认的全局引擎没问题；
  但测试里 `asyncio.run` 每次新建事件循环，而全局引擎连接池里的连接属于上一个循环，
  复用会抛 `got Future attached to a different loop`。注入 NullPool 工厂即可。

### 前端

- `SetupView`：账号步骤加了密码与确认密码（前端只拦「两次不一致」，
  **强度规则不在前端复制一份**——规则在后端一处维护，复制迟早漂移）；
  Passkey 步骤的「下一步」按钮以 `passkeyCount > 0` 为条件，**这就是「必需」的实现**；
  TOTP 步骤加了「暂时跳过」按钮。
- `LoginView`：顶部两个胶囊标签切换 Passkey / 密码两条路径。
  Passkey 走完直接进后台；密码走完若返回 `totp_required` 才进第二因子环节。
- `AdminSecurityView`：新增密码面板，已设密码需给旧密码或动态码；
  未设密码（历史账号）可直接设置——会话本身已证明身份，再要一个不存在的旧密码是死循环。

### E2E 踩到的坑：`clickByText('登录')` 会点到标签栏

登录页新增了「密码登录」标签，而提交按钮文案是「登录」。
`clickByText` 用 `includes` 匹配并取**第一个**命中的 `<button>`——
标签在 DOM 里更靠前，于是点的是标签本身，页面看起来「点了没反应」。

改用结构定位（`.section .button--primary`）。**这类「文本包含」匹配在页面里
出现近似文案时就会静默点错**，新增文案时要留意。

### 另一个坑：跨会话断言要结束事务

MySQL InnoDB 默认 **REPEATABLE READ**：同一个事务里的第二次查询仍读第一次的快照。
测试里 `db` fixture 的会话在第一次查询后就固定了快照，于是「HTTP 请求那边刚提交的变更」
读不到——表现成 `failed_login_count` 还是 5、会话条数还是 2，看起来像功能有 bug。

修法：每次跨会话读取前 `await db.rollback()` 结束事务（测试里的 `_fresh_read` 助手）。

## 三十、已登录设备列表与 UA 解析（附录 A D53 / D54）实现要点

安全页的「已登录设备」是「这个账号此刻在哪些设备上还登着」的唯一视图，用途只有两个：
认出不认识的设备、把它踢掉。**设备名读错，这个功能就等于没有**——所以本节重点在解析。

### 服务端：三个字段 + 一条禁令

`sessions` 表加 `user_agent` / `ip_address` / `last_seen_at`（迁移 `e41d6201aeb1`），
三者**都可空**，以兼容加字段之前已存在的会话行（前端把它们显示成
「本功能上线前登录的设备」而不是笼统的「未知设备」——用户看到就知道「重新登录一次」即可）。

- `last_seen_at` 的写入做 **5 分钟节流**：否则每个请求都要 UPDATE 一次。
- IP 取自反代写入的 `X-Real-IP`（后端在容器里，`request.client.host` 只会是反代自己），
  **只用于展示、不参与任何鉴权判断**。
- **禁止撤销当前会话**：当前设备要走「退出登录」，否则用户点一下就把自己踢下线，
  而且再也回不来。
  ⚠️ 已有的 `revoke_session` 是按 token 撤销（登出用），按 id 撤销的是 `revoke_session_by_id`
  ——**加函数前先 grep 同名**，否则会静默覆盖。

### 前端：UA 解析的判据是「品牌优先于内核」

`frontend/src/utils/device.ts` 输出「浏览器 · 系统」。**不引 UA 解析库**——
只需要这一层信息，而那类库的规则表动辄几百 KB。

核心认识：**`Chrome/`、`Safari/` 是内核标识，不是品牌。** 华为、QQ、360、夸克都基于
Chromium，UA 里一律带 `Chrome/`；iOS 上的 Edge / Opera 连 `Chrome/` 都没有、只带 `Safari/`。
只判内核，「华为浏览器」就会显示成「Chrome」——用户没法据此判断「这台设备是不是我的」。

所以判据顺序必须是**最具体 → 最泛**，五档：

| 档 | 判据 | 命中示例 |
| --- | --- | --- |
| 1 | 浏览器**品牌**标识（20 余个，一律加 `i`） | `HuaweiBrowser/` → 华为浏览器 |
| 2 | 应用内浏览器（`MicroMessenger` / `QQ/8.9` / `DingTalk` / `AlipayClient` / `Weibo` / `Lark/`） | 微信内置浏览器 |
| 3 | `; wv)` —— 安卓 / 鸿蒙 WebView 的通用标记 | 应用内浏览器 |
| 4 | `ArkWeb/` / `HarmonyOS` / `OpenHarmony`（鸿蒙自带、无品牌标识） | 鸿蒙浏览器 |
| 5 | 到这一步还没命中品牌的，才是真 `Chrome/` / `Safari/` | Chrome |

⚠️ 第 1 档漏一个品牌标识，它就会被第 5 档兜底成内核名。**同一个品牌的标识在不同平台还可能不一样**，
只写一个就会漏判——已经踩过两次：

- iOS 上换名：`EdgiOS/`（Edge）、`OPiOS/`（Opera）、`FxiOS/`（Firefox）、`CriOS/`（Chrome）；
- **PC 与移动端不同**：夸克移动版是 `Quark/`、**PC 版是 `QuarkPC/`**（用户实际报上来才发现，
  线上一直显示成「Chrome」）。同一类还有 360 的 `QIHU 360SE` / `QIHU 360EE`、猎豹的 `LBBROWSER`。

所以：**新品牌一律把已知变体都写上并加 `i`，宁可多写几个永不命中的变体，也不能漏**——
多写一个错变体只是死代码，漏写一个真标识就是用户看到错的浏览器名。
规格是 `device.test.ts`，其中一条表驱动用例专门断言
「带 `Chrome/` 的国产浏览器一条都不许显示成 Chrome」。

### 认不出时怎么拿到证据

设备名悬停会显示**浏览器报上来的原始 UA**（`AdminSecurityView` 的 `title`）。
用户反馈「某浏览器显示不对」时，让他把这一行贴过来即可精确修，不必靠猜标识。
系统识别另有一处**同类**顺序陷阱：`HarmonyOS` 必须判在 `Android` 之前——
兼容 Android 的鸿蒙设备 UA 里同时含两者（见 `cd3db53`）。

### 验证方式

- 单测：`npm run test`（`device.test.ts` 13 例，纯函数、不引 DOM）。
- 端到端：`_smoke/probe_sessions.mjs` —— 生产构建 + `npm run preview`，
  用 **`admin.localhost:4173`**（生产按 hostname 分发路由，普通 `localhost` 打不到后台页），
  mock 会话接口后读回真实渲染出的设备名，并点一次「撤销登录」核对确认框里的名字。

## 三十一、性能与安全收口（2026-11 优化批次）实现要点

2026-11 做了两批全面优化（P10 后的性能 / 安全 / 质量批次），全部改动已被测试固化。
本节记录各项「为什么这么做」，按改动面分组。

### 热路径：监控与统计

- **心跳取最新不再全量拉行**（`proctor_repository.latest_heartbeat_payloads`）：
  心跳 15 秒一条，2 小时 × 50 人 ≈ 24 万行，而监控面板每 10 秒轮询一次。
  改为 `GROUP BY submission_id + MAX(id)` 子查询后按主键回查 payload，
  返回行数从「全部心跳」降到「答卷数」。配套加了
  `proctor_events(submission_id, event_type)` 复合索引（迁移 `a7c3f19d52b4`），
  让分组求最大值走索引内扫描。
- **统计的重复装配合并**：`_load` 一次性返回原始名单 / 答卷，
  `detect_shared_identities` 与 `_build_student_rows` 接受可选预载数据——
  同一请求内名单、答卷、client_info 各只查一遍（此前各查两遍）。
  逐生计数的 O(人 × 事件类型) 全量扫描改为 defaultdict 预分组；
  统计纯计算层的 `_answer_maps` 预构建消掉了题 × 卷双重循环里的反复 dict 重建。
- **公开博客读路径列裁剪**：见第十四节「列表类查询不加载正文」。
- **索引**：`posts(status, published_at)` 复合索引覆盖公开侧查询的
  「status=已发布 + published_at 条件/排序」组合（列表、归档、相邻文章、sitemap）。

### 通用 patch 助手

`core/crud.py` 的 `extract_patch` / `apply_patch` 收敛了四处 `update_*` 复制的
「`model_dump(exclude_unset=True)` → 空值检查 → 拒绝显式 null → setattr 循环」模式。
注意两个保留的例外：`workspace.update_note` 的 `tags` 是派生字段（非列），
只能用 `extract_patch`；`Exam` / `Share` 没有 `updated_at` 列，
`apply_patch` 要传 `touch_updated_at=False`。

### 前端加载

- **`HomeView` 改动态 import**：生产按子域名只挂一组路由，静态导入会让
  admin/blog/exam 用户的 entry chunk 白白背上整个首页组件。
- **`vite.config.ts` 手动分包**（`build.rollupOptions.output.manualChunks`，**函数形式**——
  对象形式与项目的 Rollup 类型不兼容）：vendor-vue / vendor-markdown / vendor-echarts /
  vendor-http 各自成块，改业务代码不再击穿 vendor 的长期缓存。入口 JS 从混装
  ~150KB 降到 ~25KB。
- **静态 `public/favicon.svg` + index.html 补静态 og / theme-color**：
  SPA 无 SSR，不执行 JS 的爬虫与分享卡片只能读到 HTML 里的静态 meta；
  favicon 之前全靠运行时注入，首访 `/favicon.ico` 404。robots.txt **不放 public**——
  后端 `seo.py` 已动态提供（含 Sitemap 行），静态文件会遮蔽它。
- **hero 轮播按需加载**：背景图不受 `loading="lazy"` 控制，全部图层绑 url 会让浏览器
  首屏并发拉所有大图。只给当前张与环形相邻张挂 url，交叉淡入前相邻张已就绪。

### 安全收口

SVG 清洗与 `/uploads` CSP、XFF 语义修正，分别见第十四节与第二十一节；
OpenResty 模板已同步加 CSP 头（部署侧验证见 `docs/deploy-guide.md` 第 14 步④、
`docs/launch-checklist.md` 反向代理一节）。
