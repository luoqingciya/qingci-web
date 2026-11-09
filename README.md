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
│   └── manager.sh               # 本地开发启停脚本（生产由 1Panel 容器接管）
├── frontend/                    # Vue 3 + TS + Vite
├── deploy/openresty/            # OpenResty 站点配置模板
│   ├── qingci-locations.conf    # 各站点 include 的 location 片段
│   └── qingci-web.conf.example  # 完整 server 块示例
├── deploy.sh                    # 服务器预检与备份脚本（不装依赖、不启停服务）
└── docs/
    ├── plan.md                  # 规划书
    ├── dev-guide.md             # 开发约定
    ├── database.md              # 表结构说明
    ├── backup-restore.md        # 备份与恢复
    └── launch-checklist.md      # 上线前检查清单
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

1. `POST /api/auth/setup` 创建单账号（**用户名 + 密码**，仅当 `users` 为空）→ 立即签发会话
2. `POST /api/auth/passkey/register/begin` + `finish` 注册第一枚 Passkey（**必需，不可跳过**）
3. `POST /api/auth/totp/setup` + `confirm` 绑定 TOTP（**可选**，可跳过），
   绑定后返回 8 组恢复码（仅显示一次）

之后登录有**两条独立路径**：

| 路径 | 步骤 |
|---|---|
| Passkey | 断言通过 → 直接签发会话（**不再要求动态码**） |
| 密码 | 密码 → 已绑 TOTP 则要求动态码或恢复码；未绑则直接签发会话 |

**为什么 Passkey 免除 TOTP**：Passkey 本身已包含「设备持有 + 生物识别/PIN」两道，
再叠一层动态码只是让每次登录多一步。这是有意的取舍，已用测试固化
（`test_passkey_login_skips_totp_even_when_bound`），详见 `docs/plan.md` 附录 A D50。

**密码规则**：至少 10 位，不限字符类型（NIST SP 800-63B 建议长度优先），
但拒绝常见弱口令、与用户名相同、纯重复字符、纯顺序字符。

**防爆破**：连续失败按指数退避锁定——5 次起 30 秒，每次翻倍，封顶 15 分钟；
锁定是自愈的，成功登录（含 Passkey 登录）会清零。

| 方法 | 路径 | 鉴权 |
|---|---|---|
| GET | `/api/auth/setup/status` | 公开 |
| POST | `/api/auth/setup` | 公开（仅 `users` 为空时可用） |
| POST | `/api/auth/passkey/register/begin` / `finish` | 需登录 |
| GET | `/api/auth/passkey/credentials` | 需登录 |
| PATCH / DELETE | `/api/auth/passkey/credentials/{id}` | 需登录（不能删到一枚不剩） |
| POST | `/api/auth/passkey/login/begin` / `finish` | 公开 |
| POST | `/api/auth/password/login` | 公开 |
| POST | `/api/auth/password/change` | 需登录 |
| POST | `/api/auth/totp/setup` / `confirm` / `disable` | 需登录 |
| POST | `/api/auth/totp/verify` | 公开（需 `pending_token`） |
| POST | `/api/auth/recovery/verify` | 公开（需 `pending_token`） |
| POST | `/api/auth/recovery/regenerate` | 需登录 |
| GET | `/api/auth/me` | 需登录 |
| POST | `/api/auth/logout` | 公开（幂等） |

认证实现要点与已知权衡见 `docs/dev-guide.md`。

### 忘记密码怎么办

站点没有邮箱，发不了重置链接，因此把兜底放在**服务器端**——能登上服务器的人
按定义就是这台机器的所有者：

```bash
cd backend
.venv/bin/python -m app.cli status            # 看账号状态（密码/Passkey/TOTP/锁定）
.venv/bin/python -m app.cli reset-password    # 交互式输入新密码（推荐）
.venv/bin/python -m app.cli unlock            # 只解除登录失败锁定
```

`reset-password` 会一并解除锁定、作废全部会话，**不影响** Passkey 与 TOTP。
另外，已绑 TOTP 的账号还可以在登录页用「使用恢复码」替代动态码。

### 后台前端入口

| 路径（本地） | 说明 |
|---|---|
| `localhost:5173/admin/setup` | 首次初始化引导（仅 `users` 为空时可用） |
| `localhost:5173/admin/login` | 登录（Passkey / 密码 + 动态码两条路径） |
| `localhost:5173/admin` | 重定向到仪表盘 |
| `localhost:5173/admin/dashboard` | 仪表盘（登录后的落地页） |
| `localhost:5173/admin/posts`、`/posts/new`、`/posts/:id` | 文章管理 / 编辑器 |
| `localhost:5173/admin/shares`、`/shares/new`、`/shares/:id` | 动态管理 / 发动态 |
| `localhost:5173/admin/todos` | 待办清单 |
| `localhost:5173/admin/notes` | 快速笔记（Ctrl/⌘ + K 全局唤起） |
| `localhost:5173/admin/security` | 安全设置（设备管理、修改密码、TOTP 绑定/解绑、重生成恢复码、登出） |
| `localhost:5173/admin/settings` | 站点设置（外观 / 站点信息 / 备案） |

后台区域带登录守卫：未初始化跳 `/admin/setup`，未登录跳 `/admin/login`，
已登录再访问登录/初始化页会回到后台首页。

**首次使用**：确保 `users` 表为空 → 打开 `http://localhost:5173/admin/setup`，
按引导设置账号密码、注册 Passkey（必需）、按需绑定 TOTP，
若绑定了 TOTP 记得保存 8 组恢复码（仅显示一次）。

## 首页与站点设置（P2）

| 方法 | 路径 | 鉴权 |
|---|---|---|
| GET | `/api/home/config` | 公开（带 5 分钟进程内缓存） |
| PUT | `/api/home/config` | 需登录（更新后主动清空缓存） |
| GET | `/api/home/about` | 公开 |

`site_config` 是单行表，默认行由迁移插入；即使该行缺失，读接口也会回退到内置默认值，
不会 404。`about_content` 不随 `/config` 返回，由 `/about` 单独提供。

## 外观与主题（可自定义背景）

视觉方向：**夜空深色 + 樱粉/天青渐变**的二次元风格。颜色、圆角、阴影、玻璃模糊
全部收敛为 `:root` CSS 变量，改外观基本只需要改一处。

| 层 | 位置 | 职责 |
| --- | --- | --- |
| 变量层 | `frontend/src/styles/global.css` 的 `:root` | 颜色、圆角、阴影、玻璃强度 |
| 背景层 | `.app-bg` | 夜空渐变，或自定义背景图 + 模糊 + 遮罩 |
| 基础组件层 | 同文件的「基础组件层」一节 | 按钮 / 输入框 / 卡片 / 面板 / 标签 / 徽章 / 提示条 / 表格 |
| 组件层 | 各 `.vue` 的 `<style scoped>` | 只放布局，不放颜色 |

### 后台可改什么

进 **后台 → 站点**（`/admin/settings`），右侧是**实时预览**：

- **背景图**：上传 / 清除（走 `site_background` 场景），可调模糊与遮罩深度；
- **主色**：预设色板或自选两个色值（主色 + 副色），即时重算渐变；
- **站点信息**：站名、标语、页脚、关于正文（Markdown）；
- **备案**：ICP 与公安备案号 + 图标。

这些存在 `site_config.theme`（JSON）里，读接口公开下发，前端 `applyThemeVars()`
写入 `documentElement.style`。**只提交改动过的字段**，服务端对 `theme` 做合并而非替换。

### 三个容易踩的点

1. **无自定义背景图时不叠遮罩**。遮罩是给「图上压字」用的；夜空渐变本身已是可读底色，
   无条件再压一层会把彩色压成纯黑（这正是最初「设了彩色背景却还是全黑」的原因）。
2. **玻璃用深色半透明，不用白色半透明**。背景可自定义，白色玻璃压在亮区上会把底色
   越垫越亮，导航里的次要文字对比度掉到 2.25:1；深色玻璃无论后面是什么颜色都往下压。
   悬浮导航另有一档更深的 `--color-glass-nav`——它压在页面最上沿（背景最亮处），
   装的是全站对比度最脆弱的次要文字。
3. **ECharts 画布读不到 CSS 变量**。`composables/useEcharts.ts` 里的 `CHART_THEME`
   是硬编码色值，改主题色时**两处都要改**。

### 视觉验收（可复跑）

```bash
CHROME=/path/to/chrome node _smoke/visual_check.mjs          # 7 个公共页面截图 + computedStyle
CHROME=/path/to/chrome node frontend/tests/e2e/smoke.mjs     # 末尾附带 8 个后台页面截图
./backend/.venv/Scripts/python.exe _smoke/visual_analyze.py  # 像素统计 + 断言
```

判据全部是数字，不靠「看一眼」：平均亮度 ≥ 0.03（黑页判据，附合成色块对照实验）、
正文对比度 ≥ 4.5 / 次要文字 ≥ 3.0（WCAG AA）、悬浮导航 `sticky` 且带 `backdrop-filter`、
按钮圆角为胶囊、主按钮底为渐变、卡片/面板有阴影与模糊。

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
npm run test         # Vitest（纯函数单测）
npm run build        # 类型检查 + 产出 dist/
npm run preview      # 本地预览构建产物
```

构建走手动分包：vue / markdown / echarts / axios 各自成 vendor chunk，
入口 JS 约 25KB（gzip ~9KB），改业务代码不会击穿 vendor 的长期缓存；
所有视图路由（含首页）均为动态 import，各子域名入口只下载自己用得到的代码。

### 端到端测试（认证 + 分享 + 工作台 + 考试、监考、统计、导出、搜索与 AI）

`npm run test:e2e` 会用 CDP 给无头 Chrome 装一个**虚拟认证器**，真实走完 39 步：
「创建账号与密码 → 注册 Passkey → 绑定 TOTP → 保存恢复码 → 登出 →
**Passkey 登录（直接进入，不要求动态码）** → **密码 + 动态码登录** → 进入后台 →
发动态的 500 字边界提示 → 发布动态 → 前台时间线可见 →
仪表盘 → 新建待办 → Ctrl+K 快速笔记 → 创建刷题 → 导入题目 → 开放 →
进入刷题页 → 题内搜索 → 刷题判题 →
建考试（`mode=2`）→ 导入名单与题目 → 考生知情同意进入 →
监考状态条与屏幕共享降级 → 切屏/失焦上报 → 作答提交 → 后台监控面板核对 →
统计分析页（分数段与知识点图表渲染）→ 单人成绩报告（知识点雷达图）→ 报告入口 →
导出中心（xlsx 真下载、CSV 带 BOM）→ 报告 PDF 下载 → 彻底删除（输入标题确认）→
博客搜索页 → 待办 AI 解析 → 笔记 AI 摘要 → 博客写作助手 →
**错误密码被拒绝** → **修改密码** → **旧密码失效** → **新密码登录生效**」。

> **搜索与 AI 的四步都是双分支断言**：能力启用时验证完整交互
> （搜索结果与高亮、AI 解析预填、摘要写入与应用），
> 未启用时验证入口**确实不渲染或给出可读提示**。
> 因此同一份脚本在「全默认配置」（搜索与 AI 都关闭）与「都启用」两种环境下都能跑通，
> 实测两种配置下均全绿。

> 末尾还会顺带把 8 个后台页面截图写入 `_smoke/visual/`（复用已建立的会话），
> 交给 `_smoke/visual_analyze.py` 做像素与计算样式断言——后台页面在登录态下才打得开，
> 公共截图脚本覆盖不到。

前置条件：后端在 `127.0.0.1:8000`、前端 dev server 在 `localhost:5173` 运行，
且 **`users` 表为空**（走首次初始化流程）。需要指定 Chrome 路径：

```bash
cd frontend
CHROME="/path/to/chrome" npm run test:e2e
```

> 无头 Chrome 没有屏幕可选，`getDisplayMedia` 会**永久挂起**（既 resolve 也不 reject），
> 因此脚本会显式把它替换为必然 reject 的函数，确定性地走「考生拒绝授权」降级分支。

前端实现约定（路由分发、API 客户端、依赖版本约束）见 `docs/dev-guide.md` 第十三节。

## 博客（P3）

### 公开接口

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/blog/posts` | 列表（分页；`category` / `tag` 传 slug；`keyword` 搜标题与摘要） |
| GET | `/api/blog/posts/{slug}` | 详情（草稿对外返回 404，不泄漏存在性） |
| GET | `/api/blog/categories` / `/api/blog/tags` | 分类 / 标签列表 |
| GET | `/api/blog/archive` | 按年份统计 |
| GET | `/api/blog/archive/{year}` | 某年份文章 |
| GET | `/sitemap.xml` | 站点地图（根路径，无 `/api` 前缀） |
| GET | `/robots.txt` | 爬虫规则 |
| GET | `/feed.xml` | RSS 2.0 |

### 后台接口（需登录）

统一前缀 `/api/blog/admin`：文章 `GET/POST /posts`、`GET/PATCH/DELETE /posts/{id}`、
`POST /posts/{id}/publish`（`{"status": 0|1}`），以及 `POST /categories`、`POST /tags`。

> 后台路径单独加 `/admin` 前缀的原因：公开详情按 `slug` 取、后台按 `id` 取，
> 若都写成 `/posts/{x}` 会产生路由歧义。

### 统一上传

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/upload` | `multipart/form-data`：`file` + `scene`，需登录 |

scene：`blog_cover`(jpg/png/webp, 5MB)、`blog_image`(jpg/png/webp/gif, 10MB)、
`share_image`(10MB)、`site_background`(jpg/png/webp, 12MB)、`beian_icon`(png/svg, 200KB)。

图片类统一转 WebP 并压缩（长边 1920、质量 80，可用 `IMAGE_MAX_EDGE` / `IMAGE_QUALITY` 调整），
生成 400px 缩略图；`beian_icon` 原样保存（官方标识不应被转换）；
`site_background` 单独一档（长边 2560、质量 82、**不生成缩略图**）——它要铺满整屏，
尺寸与文章配图不是一个量级，而缩略图对它没有意义。
动图 GIF 转动图 WebP，转换失败则回退原样保存以免丢帧。

**SVG 落盘前会清洗**：剥离 `<script>` / `<foreignObject>` / `on*` 事件属性 /
`javascript:` 链接（浏览器把 SVG 按文档解析，原样直服有存储型 XSS 风险）；
`/uploads` 静态响应另加 CSP（`sandbox`）兜底——应用侧中间件 + OpenResty 模板
`deploy/openresty/qingci-locations.conf` 各一层，生产部署请确认该头在响应里。

### 状态字段

文章 `status` 沿用规划书 5.3 的数值语义：**0 草稿 / 1 发布**。前端用常量映射，接口不做字符串转换。

### 文章 slug

未提供 `slug` 时按标题自动生成 ASCII slug；**纯中文标题生成不出 ASCII slug**，
会退化为 `post-YYYYMMDD-<随机>`。想用拼音 slug 需另接拼音方案（当前未引入）。
后台编辑器可手动填写 slug。

### Markdown 渲染与安全

详情页用 `markdown-it` 渲染，**双层防护**：`html: false` 使正文中的原始 HTML 被转义为文本，
渲染结果再过 `DOMPurify` 消毒，因此 `v-html` 注入是安全的。已用真实 `<script>` 载荷验证：
渲染后 0 个真实 script 元素，载荷以转义文本形式呈现。

## 生活分享（P4）

分享是「状态」，博客是「作品」——两张独立表、两套页面、两个发布入口（规划书 9.6）。

| 方法 | 路径 | 鉴权 |
|---|---|---|
| GET | `/api/share/shares` | 公开（时间线，分页） |
| GET | `/api/share/shares/{id}` | 公开 |
| POST | `/api/share/admin/shares` | 需登录（发动态） |
| PATCH / DELETE | `/api/share/admin/shares/{id}` | 需登录 |

- **没有草稿态**：分享发布即公开，因此不设后台专用列表，后台管理界面复用公开时间线。
- 正文按**纯文本**渲染（保留换行），不走 Markdown，也不使用 `v-html`。
- 图片走 `share_image` 上传场景，最多 9 张。

### 边界固化（规划书 9.5）

超过 **500 字**时，发动态编辑器会提示「这类内容更适合作为博客文章」并给出
**「改为博客」**按钮，一键把内容带到博客编辑器（通过 sessionStorage 交接）。
注意这只是**提示而非阻断**——后端不拒绝长内容，长文仍可作为动态发布。

### 与博客的桥接（规划书 9.7）

| 方向 | 入口 | 行为 |
|---|---|---|
| 分享 → 博客 | `POST /api/blog/admin/posts/from-share` | 补标题后生成**草稿**，正文与图片转成 Markdown；原动态保留 |
| 博客 → 分享 | `POST /api/blog/admin/posts/{id}/publish` 带 `auto_share: true` | 首次发布时自动发一条「我写了新文章：《标题》+ 链接」 |

「转为博客草稿」的端点放在**博客**模块：创建文章是博客模块的职责，
这样依赖方向保持单向 `blog → share`，不会形成循环导入。

## 工作台（P5）

全部端点需登录，前缀 `/api/ws`。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/ws/dashboard` | 仪表盘聚合（最近文章/动态、待办统计、笔记数） |
| GET/POST | `/ws/todos` | 待办列表（`status` / `due=today\|overdue` 过滤）、新建 |
| GET/PATCH/DELETE | `/ws/todos/{id}` | 待办详情 / 部分更新 / 删除 |
| PATCH | `/ws/todos/{id}/status` | 状态流转（0 待办 / 1 完成 / 2 归档） |
| GET/POST | `/ws/notes` | 笔记列表、新建 |
| GET/PATCH/DELETE | `/ws/notes/{id}` | 笔记详情 / 更新 / 删除 |
| GET | `/ws/ai/status` | AI 是否启用（前端据此隐藏入口） |
| POST | `/ws/ai/parse-todo` | 自然语言 → 待办字段 |
| POST | `/ws/ai/summarize` | 笔记摘要 / 改写 |

- 待办 `priority` 为 0–3（无/低/中/高）；`status` 为 0/1/2，与规划书 5.5 一致。
- 笔记的 `tags` **由正文 `#标签` 自动提取**；显式传 `tags` 时以传入为准。
- **「今日到期」按客户端本地日历日计算**：前端传 `tz_offset_minutes`
  （JS `getTimezoneOffset()` 语义），服务端据此换算 UTC 边界。
  不传则按 UTC 解释。

### AI（可选，默认关闭）

后端统一代理，**API key 只存在于服务端环境变量，前端永远不接触**。
`AI_ENABLED=false`（默认）时所有 AI 端点返回 `32003`，前端据此**隐藏全部 AI 入口**。

| 端点 | 说明 |
|---|---|
| `GET /api/ws/ai/status` | 是否启用（前端用它决定渲染与否） |
| `POST /api/ws/ai/parse-todo` | 自然语言 → 待办字段（标题 / 说明 / 截止时间 / 优先级） |
| `POST /api/ws/ai/summarize` | 笔记或正文的摘要 / 改写（`mode=summary\|rewrite`） |

界面上三处入口：

- **待办页**：一句话描述 → AI 解析 → **预填表单**，确认后再添加（不直接落库）；
- **笔记页**：对选中内容或全文做摘要 / 改写，摘要插到正文开头、改写替换选中或全文；
- **博客编辑器**：写作助手，摘要**填入 `summary` 字段**、改写替换选中或全文。

三处都是「先展示结果、再由用户决定应用」，AI 输出不会直接覆盖正文。

启用方式（任意兼容 OpenAI `/chat/completions` 协议的模型）：

```bash
AI_ENABLED=true
AI_API_KEY=sk-xxx
AI_BASE_URL=https://api.example.com/v1
AI_MODEL=your-model
```

## 考试与刷题（P6）

P6 分两步交付，均已完成：**P6a 题库与刷题**、**P6b 考试模式与判分**。
切屏检测、屏幕抓拍、环境采集与实时监控面板见下方「监控与分析（P7a）」；
统计分析与多格式导出属 P7b。

### 后台接口（需登录）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET/POST | `/api/exam/exams` | 列表（`group=default\|archived\|trash`）、创建 |
| GET/PATCH | `/api/exam/exams/{id}` | 详情 / 更新 |
| POST | `/api/exam/exams/{id}/archive` | 归档 / 取消归档（`{"archived": true}`） |
| POST | `/api/exam/exams/{id}/restore` | 从回收站还原 |
| DELETE | `/api/exam/exams/{id}` | 移入回收站（软删除，可还原）；`?confirm=true` 用于有待评判答卷时确认 |
| POST | `/api/exam/exams/{id}/import/questions` | 导入题目（JSON 请求体） |
| POST | `/api/exam/exams/{id}/import/questions/file` | 导入题目（`.json` / `.xlsx`） |
| GET | `/api/exam/exams/{id}/questions` | 题目列表（**含答案**） |
| DELETE | `/api/exam/exams/{id}/questions/{qid}` | 删除题目 |
| POST | `/api/exam/exams/{id}/import/participants` | 导入考生名单（`.csv` / `.xlsx`） |
| GET | `/api/exam/exams/{id}/participants` | 名单（含是否已作答） |
| DELETE | `/api/exam/exams/{id}/participants/{pid}` | 移除考生（已有答卷时拒绝） |
| GET | `/api/exam/exams/{id}/submissions` | 成绩列表 |
| GET | `/api/exam/exams/{id}/review` | 待评判答卷列表 |
| GET | `/api/exam/submissions/{sid}` | 答卷详情（含标准答案，仅后台） |
| POST | `/api/exam/answers/{aid}/score` | 人工评分（分数上限为该题满分） |
| GET | `/api/exam/exams/{id}/monitor` | **实时监控面板聚合数据**（10 秒轮询） |
| GET | `/api/exam/exams/{id}/stats` | **统计分析**（实时计算并刷新快照） |
| GET | `/api/exam/exams/{id}/report/{sid}` | **单考生成绩报告**（排名 / 百分位 / 雷达） |
| GET | `/api/exam/exams/{id}/export/xlsx` | **导出 Excel**（总成绩 / 题目分析 / 知识点分析 / 行为异常） |
| GET | `/api/exam/exams/{id}/export/csv` | **导出总成绩单 CSV**（带 UTF-8 BOM） |
| GET | `/api/exam/exams/{id}/export/json` | **导出完整原始数据 JSON**（含题库原文与逐题作答） |
| GET | `/api/exam/exams/{id}/report/{sid}/pdf` | **导出单人成绩报告 PDF**（含知识点雷达图） |
| GET | `/api/exam/exams/{id}/purge-preview` | **彻底删除前的数据量预览** |
| POST | `/api/exam/exams/{id}/purge` | **彻底删除**（不可逆，需输入考试标题确认） |
| GET | `/api/exam/submissions/{sid}/snapshots` | **某份答卷的抓拍列表** |
| GET | `/api/exam/proctor/snapshots/{id}/file` | **取抓拍图片（需登录）** |
| GET | `/api/search` | **聚合搜索**（公开，`q` + `type=post\|question\|share`，结果按类型分组） |
| GET | `/api/search/status` | 索引状态（需登录） |
| POST | `/api/search/rebuild` | 全量重建索引（需登录，供定时任务调用） |
| GET | `/api/exam/questions/template.json` / `.xlsx` | 题目模板下载 |
| GET | `/api/exam/participants/template.xlsx` | 名单模板下载 |

### 考生端接口（公开，凭 token）

**刷题模式**

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/exam/take/{token}` | 入口信息（标题、题数、满分） |
| GET | `/api/exam/take/{token}/questions` | 题目列表（**不含答案与解析**） |
| POST | `/api/exam/take/{token}/check` | 单题判题，返回对错、得分、标准答案与解析 |

**考试模式**

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/api/exam/take/{token}/start` | 名单校验 + 知情同意 → 创建答卷、下发答卷凭证 |
| POST | `/api/exam/take/{token}/save` | 保存单题作答（不判分） |
| POST | `/api/exam/take/{token}/submit` | 提交答卷并判分 |
| GET | `/api/exam/take/{token}/result` | 凭学号查询本人成绩与评语（**不含标准答案**） |
| POST | `/api/exam/take/{token}/client-info` | 上报考试环境信息（OS / 浏览器 / 屏幕 / 时区 / 指纹） |
| POST | `/api/exam/take/{token}/events` | 批量上报监考事件（切屏 / 失焦 / 心跳 / 共享降级） |
| POST | `/api/exam/take/{token}/snapshot` | 上传屏幕抓拍（640×360，JPEG，单人单场上限 30 张） |

> **答案不下发**：题目列表接口刻意不返回 `answer` / `analysis`；
> 成绩查询接口也只给分数与评语，不给标准答案。

### 题目导入格式

JSON（顶层为数组或 `{"questions": [...]}`）：

```json
[
  {
    "type": 1,
    "stem": "以下哪个是 Python 的包管理工具？",
    "options": [{"key": "A", "text": "pip"}, {"key": "B", "text": "npm"}],
    "answer": "A",
    "analysis": "pip 是 Python 的包管理工具。",
    "knowledge_tags": ["Python"],
    "score": 5
  }
]
```

Excel 表头（`type` 支持数字或中文标签，`knowledge_tags` 逗号分隔）：

```
type | stem | option_a | option_b | option_c | option_d | answer | analysis | knowledge_tags | score
```

名单表头：`姓名`/`学号`（也接受 `name`/`student_no`），支持 UTF-8 与 **GBK** 编码的 CSV。

题型：`1` 单选 / `2` 多选 / `3` 判断 / `4` 填空 / `5` 代码 / `6` 简答。
导入是**事务性**的：任一行校验失败则整体不落库，错误信息带行号。

### 判分规则（规划书 11.4）

| 题型 | 判定 |
|---|---|
| 单选 / 多选 / 判断 | 精确比对 → 对给满分、错给 0 |
| 填空 / 代码 | 完全一致给满分；**不一致转人工评判（不判 0）**，留出部分给分空间 |
| 简答 | 一律转人工评判 |

归一化处理：单选取首个字母、多选忽略顺序与分隔符、判断接受
`对/错`、`true/false`、`是/否`、`√/×` 等等价写法、填空忽略空白与大小写。

**空作答是例外**：不论题型一律自动记 0 且**不进人工队列**，
否则一场考试结束后所有没写的简答题都要人工点一遍。

### 考试模式的关键行为

- **答卷凭证**：`start` 后下发 HMAC 签名的 `submission_token`，保存与提交都需携带；
  只传 submission_id 会被枚举提交别人的卷子。
- **名单校验**：学号与姓名都要匹配，避免拿别人的学号进入。
- **超时自动提交**：无后台调度器，超时判定发生在下一次交互（保存/提交/查成绩）时；
  前端倒计时到点也会主动提交，两条路径都覆盖。
- **提交后锁定**：答卷状态一旦不是「进行中」就拒绝继续作答，重复进入会明确提示。
- **重复进入幂等**：未提交时重复 `start` 返回同一份答卷并回填已作答内容（支持断线重连）。

### 状态与保护规则

- 考试 `status`：`0` 未发布 / `1` 进行中 / `2` 已结束；`mode`：`1` 刷题 / `2` 考试。
- 答卷 `status`：`0` 进行中 / `1` 待评判 / `2` 已完成。
- **进行中的考试禁止归档与删除**（规划书 11.9），需先「结束」。
- 删除是**软删除**（进回收站），可还原。

## 监控与分析（P7a / P7b / P7c）

P7 分三步交付：**P7a 监控闭环**、**P7b 统计与分析**、**P7c 导出与彻底删除**（均已完成）。

### 考生端采集（仅考试模式启用，刷题模式不采集）

| 采集项 | 节奏 / 方式 |
|---|---|
| 环境信息 | 进入考试时上报一次；刷新页面会覆盖同一份答卷的记录 |
| 切屏 / 失焦 | `visibilitychange` / `blur` 触发即报，走 `navigator.sendBeacon` |
| 心跳 | 每 15 秒一次，携带当前题号、已抓拍数、屏幕共享状态 |
| 屏幕抓拍 | 首次 30 秒抓一张，之后按 60–180 秒随机间隔；切屏后 3 秒内补抓一张 |

**降级处理**（规划书 11.5）——任何一种都不阻断答题：

| 情况 | 事件 | 表现 |
|---|---|---|
| 考生拒绝授权 | `screen_share_denied` | 提示「监考将仅依赖切屏数据」，并提供重新授权入口 |
| 中途停止共享 | `screen_share_stopped` | 同上 |
| 浏览器不支持 | `screen_share_unsupported` | 降级为仅切屏检测 |

### 抓拍压缩

canvas 缩到 **640×360**、`toBlob('image/jpeg', 0.5)`；
服务端按质量阶梯 `(50, 40, 35)` 依次重编码为 WebP，取第一个 ≤ **30KB** 的结果。
真实屏幕（白底黑字）在首档即 ~2KB，远低于目标；
即使整条阶梯都超限（如不可压缩的噪点图），也**照常保存而不拒收**——监考证据不能丢。

单人单场最多 **30 张**，超出返回业务码 `33009`。

### 抓拍访问必须鉴权

抓拍是考生的屏幕内容，因此 `/uploads/proctor/**` **不可静态访问**：

1. 应用层在静态挂载之前注册拦截路由，直连一律返回 404；
2. 只能通过 `GET /api/exam/proctor/snapshots/{id}/file`（需登录）取图；
3. **生产 OpenResty 必须同步加一条规则**：

   ```nginx
   location ^~ /uploads/proctor/ { return 404; }
   ```

### 实时监控面板

后台 `/admin/exam/{id}/monitor`，每 10 秒轮询；标签页不可见时暂停轮询，回来立即补拉。
展示应考 / 已开始 / 进行中 / 已交卷 / 在线 / 离线 / 异常 / 抓拍八项汇总，
考生行显示在线状态、答题进度、当前题号、切屏与失焦次数、异常数、抓拍数与屏幕共享状态，
**按异常数降序排列**。展开某行可看完整环境信息（IP、系统、浏览器、屏幕、时区、指纹、UA）
与该考生的抓拍缩略图。

> 交卷后前端即停发心跳，因此面板中**答卷状态优先于在线状态**：
> 已交卷显示「已完成」，不会因为心跳停止而显示成「离线」。

### 环境信息

| 类别 | 字段 |
|---|---|
| 网络 | IP（`X-Real-IP` 优先，其次 `X-Forwarded-For` **最后一段**——XFF 是追加式头，最后一段才不可伪造） |
| 系统 | OS 名称、版本 |
| 浏览器 | 名称、版本（前端 `ua-parser-js` 解析后上报） |
| 设备 | 类型、屏幕分辨率、像素比 |
| 语言 | `navigator.language` |
| 时区 | `Intl.DateTimeFormat().resolvedOptions().timeZone` |
| 指纹 | canvas 渲染 + 字体探测（不写 Cookie / localStorage，仅用于同场识别同一设备） |

`ip_region` 字段已保留但恒定写入 `NULL`——需要外部 IP 地理库，当前未选供应商。

## 统计与分析（P7b）

### 单场统计（`/admin/exams/:id/stats`）

| 指标 | 说明 |
|---|---|
| 应考 / 已交卷 / 参考率 | 参考率的分母是**名单人数**（含没来的），否则恒为 100% |
| 平均分 / 中位数 / 标准差 | 标准差为**总体标准差**（除以 n）；只有 1 份答卷时显示「—」 |
| 最高分 / 最低分 / 及格率 | 及格线取 `exams.pass_score`，未设置时按**满分 60%** |
| 分数段分布 | 按**得分率**固定 5 档：＜60 / 60–69 / 70–79 / 80–89 / ≥90 |
| 各题正确率 / 平均得分率 | 正确率的分母是已交卷人数，**漏答算没答对** |
| 区分度 | 高分组得分率 − 低分组得分率，两组各取 27%（`ceil(n×27%)`，小班退化为各取一半） |
| 知识点掌握度 | 按题目 `knowledge_tags` 聚合；多标签题的满分在每个标签下完整计入 |

**统计口径**：只统计**已交卷**的答卷；**待评判**的答卷计入但主观题没分，
因此页面会显式提示「暂定值」。统计每次请求**实时计算**（结果带 60 秒进程内缓存，
答卷提交 / 人工评分 / 名单与考试信息变更会主动失效），重新评分后立刻反映。

### 单考生报告（`/admin/exams/:id/report/:sid`）

总分、名次（并列共享名次，1-2-2-4）、百分位（超过了百分之多少的同学）、
知识点雷达图（少于 3 个标签时改用条形列表）、逐题明细（含耗时、作答原文、参考答案、评语）、
监考数据（切屏 / 失焦 / 异常 / 抓拍张数与最近抓拍）。

### 行为异常标记

只标记、不判定，分两级：

- **共用出口 IP**：机房或同一网络下多人共用 IP 属正常现象，仅作记录；
- **同一 IP 且同一指纹**：意味着同一台设备换了学号登录，单独强调并建议核实。

一个出口 IP 下几十个学号完全正常，把它当异常只会产生噪声并掩盖真信号。

## 导出与彻底删除（P7c）

### 导出格式（`/admin/exams/:id/export`）

| 格式 | 内容 | 用途 |
|---|---|---|
| Excel `.xlsx` | 四张表：总成绩 / 题目分析 / 知识点分析 / 行为异常 | 归档、上报 |
| CSV `.csv` | 总成绩单（学号、姓名、总分、排名、百分位、切屏与抓拍次数、提交时间） | 快速处理 |
| JSON `.json` | 统计结果 + 题库原文 + 逐题作答明细与判分字段 | 二次分析、数据备份 |
| PDF `.pdf` | 单人成绩报告（知识点雷达图、逐题明细、监考数据） | 发给考生 |

- **CSV 带 UTF-8 BOM**：国内用户双击 CSV 默认用 Excel 打开，无 BOM 会整片乱码。
- **PDF 用 reportlab 内置的中文 CID 字体**，不需要随包附带几 MB 的字体文件。
- 「行为异常」表给出抓拍链接，但**需要管理员登录**才能在系统内查看，不提供匿名直链。
- 导出是**同步生成**的（班级规模下几十毫秒），没有引入后台任务与临时下载链接。

### 删除分两级

| 操作 | 行为 | 可逆 | 前置条件 |
|---|---|---|---|
| 删除 | 移入回收站 | ✅ 可还原 | 考试不能处于「进行中」；**有待评判答卷时需二次确认**（`?confirm=true`） |
| 彻底删除 | 物理删除全部关联数据 + 磁盘抓拍文件 | ❌ | **必须已在回收站**，且**逐字输入考试标题** |

彻底删除前会先给出「将删除什么」的预览（名单 / 答卷 / 作答 / 题目 / 监考事件 / 抓拍文件数），
确认框里逐项列出——只说「确定要删除吗」，没人知道会丢多少东西。

删除顺序是**先清磁盘再删库**：库删掉之后 `file_path` 就再也查不到了，文件会变成孤儿；
数据库侧由 `ON DELETE CASCADE` 连带清理。

> **回收站里的考试仍可导出**。「先软删 → 导出留底 → 确认无误再彻底删」正是两步删除的正常用法；
> 统计页与单人报告是实时工作视图，已删除的一律 404。

## 搜索（P8）

基于 **Meilisearch**，索引由写入侧异步维护：

| 索引 | 内容 | 检索字段 | 过滤字段 |
|---|---|---|---|
| `posts` | 博客文章（**只索引已发布**） | 标题 / 摘要 / 正文 / 标签 | status、category_id |
| `questions` | 考试题目（**按 exam_id 隔离**） | 题干 / 知识点 / 考试名 | exam_id、type |
| `shares` | 生活分享（默认不索引，`SEARCH_INDEX_SHARES=true` 开启） | 正文 | — |

### 接口

| 端点 | 可见性 | 说明 |
|---|---|---|
| `GET /api/search?q=&type=all\|post\|question\|share&exam_token=&limit=` | 公开 | 聚合搜索，结果按类型分组，空组不返回 |
| `GET /api/search/status` | 需登录 | 索引连通性与各索引文档数 |
| `POST /api/search/rebuild` | 需登录 | 全量重建（同步执行并返回文档数） |

**题目检索必须带 `exam_token`**：考题在开考前是保密的，若允许跨考试检索，
任何人都能把别人的卷子搜出来。后端会校验该考试处于开放状态（与考生入口同一套校验），
且索引文档里**不存答案与解析**。`type=all` 时题目是「给了 token 才搜」的附加项。

### 同步策略

- 写入 MySQL 后由 `BackgroundTasks` 异步推送，并轮询任务直到 `succeeded`；
- **索引失败不影响主流程**：博客照常能写，只是搜不到；检索失败返回 `34001` 而不是 500；
- 整场重推题目时先按 `exam_id` 清旧文档，避免 `replace` 导入留下僵尸题；
- 考试删除 / 进回收站时摘掉它的题目，还原时推回；
- 每日凌晨由 **1Panel 定时任务**调用 `POST /api/search/rebuild` 全量重建兜底
  （项目不引入调度组件）。

### 本地启用

```bash
# 1. 起一个 Meilisearch（数据目录随意）
./meilisearch --master-key devkey --db-path ./meili-data --no-analytics

# 2. 后端 .env 里打开
MEILI_ENABLED=true
MEILI_MASTER_KEY=devkey
```

未启用（`MEILI_ENABLED=false`）时搜索端点返回 `34001`、索引同步静默跳过，
**其余功能完全不受影响**。前端搜索页会把这种状态显示成可读提示，不会白屏。

## 部署（1Panel）

**部署方式：在开发机构建发布包 → 上传到服务器 → 服务器上解包部署。**
服务器上**不需要 Git，也不需要 Node**：代码以自包含压缩包的形式上去，
前端产物已经构建好。这样「发布即快照」，回滚也只是换目录。

- 完整步骤：[`docs/deploy-guide.md`](docs/deploy-guide.md)
- 上线自检：[`docs/launch-checklist.md`](docs/launch-checklist.md)
- 备份恢复：[`docs/backup-restore.md`](docs/backup-restore.md)

### 一次发版

```bash
# ---- 开发机 ----
./release.sh                     # 门禁 → 构建前端 → 打包 → 输出校验和
scp release/qingci-web-latest.tar.gz root@<服务器>:/tmp/

# ---- 服务器 ----
cd /opt
tar -xzf /tmp/qingci-web-latest.tar.gz
mv qingci-web-* qingci-web
cd qingci-web && chmod +x deploy.sh release.sh
./deploy.sh --first-run          # 首次：生成 .env 模板，提示填必填项
# 在 1Panel 建 Python 运行环境容器（见下）
docker restart qingci-web        # 容器启动命令自动：装依赖 → 迁移 → 起服务
```

之后每次发版：解包覆盖 → `./deploy.sh`（预检 + 备份）→ `docker restart qingci-web`。

`release.sh` 的产物：

| 文件 | 说明 |
|---|---|
| `release/qingci-web-<版本>-<时间>.tar.gz` | 发布包 |
| `release/...tar.gz.sha256` | 校验和，上传后核对 |
| `release/qingci-web-latest.tar.gz` | 固定名字的副本，脚本里好引用 |

包里**不含** `.venv` / `node_modules` / `.env` / `logs` / `uploads` / `.git`；
**含** 已构建的 `frontend/dist`。`BUILD-INFO.txt` 会说明这次包的内容。

`deploy.sh` 的开关：`--first-run` / `--no-backup` / `--check-only`。

它**不装依赖、不跑迁移、不启停服务**——那三件事都在容器的启动命令里（见下）。

### 服务器上要准备什么

1. 1Panel 里装 MySQL 8.0+、OpenResty
2. 建库 `qingci_web`（utf8mb4 / utf8mb4_unicode_ci）
3. 可选：Meilisearch（不装则 `MEILI_ENABLED=false`，其余功能不受影响）

**不需要**在宿主机上装 Python 或建虚拟环境。

### 后端跑在 1Panel 的 Python 运行环境容器里

1Panel「运行环境 → Python」不是装一个系统解释器，而是**创建一个容器**。
在创建表单里这样填：

| 字段 | 填什么 |
|---|---|
| 名称 | `qingci-web` |
| 项目目录 | `/opt/qingci-web/backend` |
| 应用 / 版本 | Python / 3.12（或 3.11+） |
| 容器名称 | `qingci-web` |
| 启动命令 | 见下方三步串联 |
| 端口 | `127.0.0.1:8000` → 容器 `8000` |
| 环境变量 / 挂载 | 留空（配置统一走 `.env`；项目目录已是宿主目录挂载） |

启动命令把三件事串起来，容器每次重建都会自动重跑：

```bash
pip install --no-cache-dir -i https://pypi.tuna.tsinghua.edu.cn/simple -r requirements.txt \
  && alembic upgrade head \
  && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
```

四个要点：

1. 用 `&&` 串联——装依赖失败就不该继续跑迁移和服务。
2. **`-i https://pypi.tuna.tsinghua.edu.cn/simple`** 走清华镜像源。默认从
   `pypi.org` 拉包在国内常常几分钟甚至超时，换源后一般十几秒装完。
3. uvicorn **必须 `--host 0.0.0.0`**：容器内绑 `127.0.0.1` 的话，宿主机的端口
   转发进不来。
4. `--workers 2`：Passkey 挑战走的是签名无状态存储，多 worker 也不会丢（见
   `StatelessChallengeStore`）。

> 端口**只绑 `127.0.0.1:8000`**，不要映射成 `0.0.0.0:8000`。后者会绕过 OpenResty 的
> `/uploads/proctor/` 拒绝规则，考生屏幕截图变成公网可直接下载。

> **`.env` 的 `DATABASE_URL` 主机位填 MySQL 容器的 IP**（形如 `172.18.0.2`，
> 在 1Panel「容器」列表的「IP 地址」列看）。1Panel 的 MySQL 也是容器，
> 所以 `127.0.0.1`（指向后端容器自身）和 `host.docker.internal`（Docker Desktop
> 专用）都不行。

### 反向代理

1Panel「网站」里为各子域名建站（反向代理 → `http://127.0.0.1:8000`），
把 `deploy/openresty/qingci-locations.conf` 的内容合并进站点配置
（完整示例见同目录的 `qingci-web.conf.example`）。

六个域名（`example.com` 301 → `www`，以及 `www` / `blog` / `share` / `admin` / `exam`）
服务**同一份**前端产物：前端按 `window.location.hostname` 决定挂哪组路由。

### 初始化与运维

部署完成后访问 `https://admin.<域名>` → 自动跳到 `/setup`，
创建账号（密码 + Passkey + TOTP，**恢复码只显示一次**）。

启停、开机自启、日志都交给 1Panel / Docker：

```bash
docker restart qingci-web     # 代码更新后重跑启动命令（装依赖 → 迁移 → uvicorn）
docker stop qingci-web
docker logs -f --tail 100 qingci-web    # 包含未捕获的崩溃栈
```

一个日志文件在挂载目录里：`logs/app.log`（应用日志，loguru 写，自动轮转保留 30 天）。
容器的 stdout（uvicorn 输出）归 `docker logs`；生产环境不再有 `logs/manager.log`
——那是 `manager.sh` 的 shell 重定向产物，容器方案下由 Docker 接管。
`manager.sh` 保留给本地开发使用。

### 三处最容易出错的地方

1. **`/uploads/proctor/` 的拒绝规则**（漏了考生屏幕截图就是公开可下载的）：

   ```nginx
   location ^~ /uploads/proctor/ { return 404; }
   ```

   注意顺序：必须排在 `/uploads` 静态目录**之前**。

2. **`/api` 转发要带 `X-Real-IP` 与 `X-Forwarded-For`**，否则监考记录的 IP 全是代理地址，
   同一 IP 多学号的异常检测直接失效。

3. **`RP_ID` / `RP_ORIGIN` 必须与实际访问的域名完全一致**，否则 Passkey 登录会抛
   `SecurityError`（本地开发同理：必须用 `localhost` 而不是 `127.0.0.1`）。

## 开发进度

| 阶段 | 内容 | 状态 |
|---|---|---|
| P0 | 骨架：分层、MySQL 连接、迁移、统一响应、分页、配置 | ✅ 已完成 |
| P1 | 认证：Passkey、TOTP、恢复码、会话 | ✅ 已完成 |
| P2 | 首页与站点设置 | ✅ 已完成 |
| P3 | 博客 | ✅ 已完成 |
| P4 | 分享 | ✅ 已完成 |
| P5 | 工作台 | ✅ 已完成 |
| P6 | 考试 | ✅ 已完成（P6a 题库与刷题 / P6b 考试模式与判分） |
| P7 | 监控与分析 | ✅ 已完成（P7a 监控闭环 / P7b 统计与分析 / P7c 导出与彻底删除） |
| P8 | 搜索 | ✅ 已完成（Meilisearch 集成、聚合搜索、索引同步与全量重建） |
| P9 | AI | ✅ 已完成（待办解析、笔记摘要/改写、博客写作助手） |
| P10 | 部署 | ✅ 已完成（release.sh 打包 / deploy.sh 预检、1Panel Python 容器、OpenResty 模板、备份恢复演练、上线清单） |
