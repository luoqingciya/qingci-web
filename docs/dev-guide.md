# 开发约定

代码入口为 [`backend/gateway`](../backend/gateway)，业务服务与运维命令均由同一个 Rust 二进制 `qingci-gateway` 执行。[`backend/rust`](../backend/rust) 是直接链接的 Rust 库 `qingci_accel`。前端在 `frontend`。表结构和旧数据库的升级条件见[数据库说明](database.md)，镜像部署和反向代理见[部署指南](deploy-guide.md)。

## 一、开发环境和后端约定

### 1. 本地启动

安装 Git、Rust 稳定版、C/C++ 构建工具、CMake、pkg-config、OpenSSL 开发库和 MySQL 8.4。先创建独立的开发数据库，设置能在该库建表和读写的账号。每条命令都在仓库根目录开始执行。

```bash
cd backend
test -e .env || cp .env.example .env
chmod 600 .env
```

编辑 `backend/.env`。配置加载见 `gateway/src/config.rs`。网关从进程环境和 `.env` 读取配置，支持在 `backend/gateway` 运行时加载上一级的 `backend/.env`。不要将本地配置文件加入版本控制。

| 配置项 | 本地示例或生成方式 |
| --- | --- |
| `APP_ENV`、`GATEWAY_BIND` | `development`、`127.0.0.1:8001` |
| `DATABASE_URL` | `mysql://用户名:密码@127.0.0.1:3306/qingci_web`，对账号与密码中的特殊字符进行 URL 编码 |
| `SITE_DOMAIN`、`SITE_URL` | `localhost:5173`、`http://localhost:5173` |
| `RP_ID`、`RP_ORIGIN` | `localhost`、`http://localhost:5173`。浏览器也使用此地址，以匹配 Passkey 来源 |
| `SECRET_KEY` | 新环境用 `openssl rand -hex 48`。升级保留原值 |
| `FERNET_KEY` | 新环境生成 32 字节随机值并做 URL 安全 Base64 编码，保留末尾填充。升级保留原值 |
| `MEILI_ENABLED` | 无搜索服务时设为 `false` |
| `UPLOAD_DIR`、`SITES_DIR` | 本地使用独立目录。若沿用开发数据，确认绝对路径正确 |

```bash
# 仅新建环境时生成 FERNET_KEY，妥善保存
openssl rand -base64 32 | tr '+/' '-_'

cd backend/gateway
cargo run --locked -- migrate
cargo run --locked -- serve
```

另开终端运行 `curl -fsS http://127.0.0.1:8001/api/v1/health/db`。随后按 [README](../README.md) 启动 Vite，在 `http://localhost:5173/admin/setup` 初始化账号。

<a id="rust-routes"></a>
### 2. 请求如何分配

网站对外只有一套后端服务。Nginx 或 Vite 将 API 和 WebSocket 统一代理至 8001。`src/main.rs` 创建连接池，`src/lib.rs` 的 `AppState::new` 统一构造 HTTP 客户端、终端会话和流量跟踪器，集成测试也使用这个入口。`build_router` 合并各模块并安装中间件。新增请求应明确是否要求管理员会话，核对生产反代和本地代理均能到达同一处理函数。

网站接口统一挂在 `/api/v1/`。Rust 模块注册相对路径，由 `build_router` 用 `API_V1` 挂载一次。新增接口时同步更新 `backend/gateway/tests/contracts.json`。前端通过 `src/api/client.ts` 发起相对请求，下载、预览和离开页面时的上报等直接访问使用 `API_BASE`。构建参数 `VITE_API_BASE` 可填写网关地址，已有的 `/api` 后缀会自动补齐版本。

终端 WebSocket 使用 `/api/v1/shell/ws`。公开资源、SEO、短链接、静态托管和独立 Git 接收端保留各自的 URL，分别注册在版本路由之外。

| 路径或功能 | `backend/gateway/src` 下的入口 |
| --- | --- |
| 首页、文章、动态、SEO、工作台、搜索查询 | `routes/` |
| 初始化、登录、Passkey、TOTP、会话管理 | `identity.rs`、`identity/`、`auth.rs` |
| 考试、阅卷、统计、抓拍与导出 | `exams/` |
| 上传与只读文件浏览 | `files.rs` |
| 工作台扩展、提醒与规整 | `workspace_extra.rs`、`workspace_extra/` |
| 备份、恢复与 WebDAV | `backup/plan.rs` 负责计划与执行结果，`backup/archive.rs` 管理恢复和文件切换 |
| Git 接收、暂存、定时归档与 S3 上传 | `git_backup/` |
| 网关发布与驱动 | `edge.rs`、`edge/nginx.rs`，站点入口与代理配置由 `operations/gateway.rs` 管理 |
| 证书、运维和通知 | `operations/`，证书查询、签发、材料校验和初次导入位于 `operations/certificates/` |
| 定时调度及运行记录 | `background.rs`、`operations/jobs.rs`、`operations/jobs/` |
| SSH 和 SFTP | `shell.rs`、`webssh.rs`、`sftp.rs` |
| 个人服务平台 | `modules/` |
| 搜索重建与同步 | `indexer.rs` |

网关监听成功后才启动 `background.rs` 中的定时任务。各任务独立计时，指标采样会跳过错过的时刻，其他任务从本次完成起计算下一次间隔。新增内置任务时在 `operations/jobs.rs` 注册 `Job`，让自动调度和手动入口共用任务标识与互斥逻辑。无到期工作时返回 `None`，避免用空记录覆盖上一次执行结果。

需要在客户端断开后继续提交的写操作通过 `background::spawn_write` 启动，正常请求仍等待结果。收到 SIGTERM 或 SIGINT 后，网关停止接收新请求和新一轮调度，给在途请求、定时任务和独立写操作合计最多 10 秒收尾。长时间操作可能被中断，写入流程仍需设计回滚或重试路径。

站点托管、代理、重定向、运行参数和证书通过 `edge::Driver` 使用同一个 Nginx 适配器。业务层负责校验和构造规则，驱动负责文件名、规则格式、证书片段、调用重载命令和读取网关指标。更新配置时在读取当前规则前取得 `edge::LOCK`，使用 `edge::publish` 或事务封装 `apply_checked` 完成文件替换、验证和回退。一体化中的特权渲染和配置检查仍由 `deploy/allinone/reload-nginx.sh` 执行。切换驱动需要修改代码并重新构建。

### 3. 接口与数据边界

- 普通成功响应使用 `response::ok` 的 `{code, message, data}` 格式，失败返回 `ApiError`，文件下载单独设置类型、缓存策略和下载头。管理接口用 `AuthUser`。更新接口需区分未传字段与显式 `null`。
- `/api/v1` 路由的响应默认使用 `Cache-Control: private, no-store`，已有显式策略会保留。若需允许缓存，应先确认响应不包含会话、凭据或个人数据。公开文件、托管站点和 Git 协议各自管理缓存。
- SQLx 查询绑定所有外部值，动态排序列必须来自固定白名单。业务时间以 UTC 入库，向浏览器返回带时区的时间。列表至少有一个稳定的次排序键。
- 多表变更显式提交事务，在提交成功后安排搜索刷新和通知。跨请求并发修改使用条件更新、唯一约束或行锁保证一致性。图片编码、表格解析等耗时计算避免阻塞 Tokio 运行时。
- 扩展环境配置时同步更新本地和生产模板、编排与部署说明。日志不要输出 Cookie、认证凭据、私钥或完整的数据库连接字符串。

<a id="backend-tests"></a>
### 4. 检查与测试

依赖审计在仓库根目录运行 `npm --prefix frontend audit` 和 `cargo audit --file backend/Cargo.lock`（需安装 cargo-audit）。同时检查停止维护的依赖提示。升级 SQLx 后仅允许在可信静态模板和白名单标识符上使用 `AssertSqlSafe`，外部值一律使用绑定参数。

浏览器测试在临时库发布文章，核对昵称和邮箱输入、过滤词与去重、审核与撤下、匿名访问权限、统计周期切换以及小屏布局。WebDAV 测试单独核对留言密文恢复和本地统计排除。

本地和 CI 共用仓库根目录下的检查脚本。完整检查需要 Linux、Bash、带 rustfmt 和 Clippy 的 Rust 稳定版、Git、Docker 与 Compose v2、OpenSSL、Node.js（推荐 22.12 及以上的 22.x 或 24.x）、npm、curl、jq 和 timeout。依赖初次安装或前端锁文件变动后执行 `npm --prefix frontend ci`。

```bash
bash scripts/check.sh           # 顺序执行下面三组检查
bash scripts/check.sh repo      # 版本、升级保留策略、脚本语法和四组 Compose 配置
bash scripts/check.sh backend   # 格式、Clippy、Rust 测试和 Git 备份集成测试
bash scripts/check.sh frontend  # Oxlint、vue-tsc、Vitest 和生产构建
```

Compose 检查在临时目录读取配置模板。发布流水线在追加离线包之前，以前一正式版为基线对两种部署执行真实升级、隔离还原及回滚。本机已导入两版镜像后可运行 `bash scripts/test-upgrade.sh v1.3.20 v1.3.21 allinone`，分容器将末项换为 `compose` 并准备 `mysql:8.4`。脚本使用隔离项目、随机端口与一次性卷，实际镜像清理关闭。浏览器冒烟在常规检查之外单独运行，环境准备见[浏览器测试](#browser-tests)。网关和计算库共用 `backend/Cargo.toml` 和 `backend/Cargo.lock`，默认编译目录为 `backend/target`。指定其他目录时建议将 `CARGO_TARGET_DIR` 设为绝对路径。

单独运行 Rust 测试可使用以下脚本。脚本创建仅监听本机随机端口的临时 MySQL 8.4.11 容器，使用临时密钥和独立数据目录。迁移后分别运行两个 Rust 项目的测试，退出时清理测试实例。首次使用请确保 Docker 能拉取 `mysql:8.4.11`，或预先导入镜像。

```bash
bash backend/test-parallel.sh
# 只筛选网关的考试测试，库测试仍会执行
bash backend/test-parallel.sh --test exams
```

验证 [Git 仓库备份](git-backup.md) 时，先执行上述全量测试以构建网关，再运行 `bash deploy/allinone/test-git-backup.sh`。另需 Node.js、curl、jq 和 timeout。脚本用临时 MySQL、独立 `GIT_BACKUP_DIR` 和本机模拟 S3 验证分块推送、凭据隔离、失败重试、并发写入和实际克隆恢复。开发环境可直连 `http://git.localhost:8001/healthz` 检查网关的 Git 入口。

若需手动运行，注意集成测试会清空部分业务表。测试套件按 SQLx 解析后的库名检查 `_test` 后缀。请准备单独的、可随时销毁的 MySQL 8.4 实例，创建数据库 `qingci_web_test` 和仅有该库权限的用户。将 `TEST_DATABASE_URL` 指向这个测试库，并为测试进程显式设置相同的 `DATABASE_URL`。不要指向开发库、生产库或业务搜索实例。

```bash
# 仓库根目录，已配置独立测试库、测试密钥及 TEST_DATABASE_URL
set -eu
: "${TEST_DATABASE_URL:?请设置测试库连接}"
export DATABASE_URL="$TEST_DATABASE_URL" MEILI_ENABLED=false
cd backend
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo run --locked -p qingci-gateway -- migrate
cargo test --workspace --locked -- --test-threads=1
```

在 `backend/gateway` 中快速定位可执行 `cargo test --locked --lib` 或只运行 `cargo test --locked --test exams`。数据库用例需要真实的测试库，缺少测试连接时部分用例会跳过。前端端到端测试另用独立的空库和本机浏览器。

## 二、认证、安全与运维命令

首次创建管理员后按页面提示绑定 Passkey，可继续绑定 TOTP 并离线保存恢复码。密码登录启用第二因子时需完成后续挑战，Passkey 登录通过 WebAuthn 用户验证。更换域名、恢复备份和更新反代前核对 RP ID、Origin、转发协议、原密钥与 HTTPS 证书。会话保存在 HttpOnly Cookie 中，数据库只保存会话令牌摘要。

<a id="cli"></a>
### 运维 CLI

在 `backend/gateway` 运行 `cargo run --locked -- --help`。将 `--help` 换成下表中的子命令即可使用。分容器在原部署目录执行 `docker compose exec -T api qingci-gateway status`。交互式重置密码时去掉 `-T`，切勿将密码直接放进命令行。涉及写入和清理时先备份并确认目标库。

| 命令 | 功能 |
| --- | --- |
| `serve` | 启动网关，省略子命令时默认执行 |
| `check-db`、`migrate` | 查看数据库版本，或初始化并检查数据库 |
| `dump` | 调用本地 `mysqldump`，将数据库快照写入标准输出 |
| `status` | 查看初始化、密码锁定、TOTP 和设备绑定状态 |
| `reset-password` | 在终端输入新密码，重置后撤销原会话。自动化支持用 `--password-stdin` 从标准输入读取一行 |
| `unlock` | 解除后台账号锁定。账号恢复命令可用 `--username` 核对目标 |
| `purge-sessions` | 清理失效会话和已消费或过期的登录挑战 |
| `purge-snapshots --days 30` | 清理超过保留天数的监考抓拍 |
| `purge-orphans`、`maintain` | 预览孤立文件清理或数据规整，确认后加 `--apply` 执行 |
| `notify-todo-due --tz-offset-minutes -480` | 按东八区本地日期检查到期待办 |
| `rebuild-search` | 重建搜索索引。`--if-missing` 用于缺失时初始化 |
| `bootstrap-tls` | 供一体化部署脚本导入 HTTPS 证书，详见[首次配置 HTTPS](deploy-guide.md#首次配置-https) |

## 三、内容、上传与工作台

### 1. 博客与动态

访客只应看到已发布文章，管理端按 ID 修改草稿，公开详情按 slug 读取。公开列表优先选择展示字段，正文、分类和标签按需查询。生活分享使用独立的 `shares` 表，按文本渲染，时间线支持按心情筛选。内容发布、撤回、标签变化或删除后需要更新搜索结果。

### 2. 上传与文件浏览

`POST /api/v1/upload` 按用途校验上传文件，位图转换、SVG 处理由 `qingci_accel` 完成。`/uploads/` 只提供允许公开的资源，监考抓拍必须通过专用鉴权接口访问。

管理员通过 `GET /api/v1/platform/files` 列出目录，`GET /api/v1/platform/files/content` 读取预览或下载。路径按所选根目录逐段校验，拒绝隐藏路径、上级目录、符号链接和特殊文件。宿主机目录通过可选只读挂载提供，详见[部署说明](deploy-guide.md#host-files)。其他服务器使用「终端」内的 SFTP。

### 3. 工作台与 AI

- 后台导航由 `App.vue` 在登录后的工作区统一挂载，新增管理页直接使用 `ContentPage area="admin"`。按 `/` 聚焦当前列表搜索，按 `Ctrl/⌘ + /` 打开全局搜索。笔记列表可用上下方向键选中、回车打开，编辑时按 `Ctrl/⌘ + S` 保存。
- 仪表盘、待办和笔记都要求登录。Rust 网关的 `src/routes/dashboard.rs` 在同一事务中用 5 次查询读取最近文章、动态、待办和笔记统计、草稿总数（`drafts_count`）、到期任务及待评卷分组。文章预览先取最近 5 篇，再关联分类与标签，避免标签多的文章挤占名额。
- 「今日到期」按客户端本地日历日判定。前端传入 `Date.getTimezoneOffset()` 对应的 `tz_offset_minutes`（范围 `[-840, 840]`，东八区为 `-480`）。仪表盘与待办列表共用 Rust 的 `workspace/todos.rs` 中的 `day_bounds()`，提醒邮件也按 UTC 换算本地零点到次日零点的左闭右开区间。已完成的待办不算逾期。
- 笔记正文变更且未显式传 `tags` 时，自动从正文 `#标签` 重新提取并覆盖 `notes.tags`。
- 前端 `useAI` 模块级缓存 + 并发去重，未启用或不可用时隐藏全部 AI 入口；待办解析只预填表单不自动创建；摘要/改写支持 `AbortController` 中途取消并先预览再应用（笔记插入正文开头引用块，博客填入 `summary`）。

## 四、考试、监考与搜索

### 1. 考试和练习

- `src/exams/mod.rs` 注册 `/api/v1/exam` 路由，`admin.rs` 管理考试和名单，`questions.rs` 处理题目和批量导入。练习模式允许题库浏览、答案核对和错题本。正式考试在服务端检查开放状态、名单和答题期限，不能通过练习接口或公开搜索读取题库。
- `submission.rs` 处理开考、续答、保存、交卷和人工阅卷。签名答卷令牌与考试和答卷绑定，设备限制使用会话随机值。服务端以数据库状态和截止时间为准，并发交卷以答卷行锁和唯一约束防止重复写入。若启用 `NOTIFY_EXAM_SUBMIT`，提交后异步通知。
- 题库导入、客观题判分、统计和表格导出调用 `backend/rust/src/` 中的 `importers.rs`、`grading.rs`、`stats.rs` 和 `exporter.rs`。`report.rs` 组织统计、个人报告和导出，`pdf.rs` 生成 PDF。CSV 和 Excel 处理公式前缀，前端按下载响应头区分附件和 JSON 报错。

### 2. 监考

`proctor.rs` 负责事件、心跳、抓拍和监控面板。抓拍压缩为 WebP 后保存至 `uploads/proctor/`，管理员使用 `/api/v1/exam/proctor/snapshots/{id}/file` 访问。反代需阻止通过静态上传路径直接访问抓拍目录。登录设备及监考的来源 IP 依赖入口代理正确重写来源头，部署时应防止外部绕过反代直连网关。可选 `IP2REGION_XDB` 指定本地 IPv4 区域数据文件。

### 3. 搜索

内置 Meilisearch 的入口脚本按需要初始化索引。外部实例需在「系统管理 → 系统维护 → 全文搜索」手动重建，或调用 `rebuild-search`。重建会改写项目索引，务必使用专用实例。只有公开内容可进入公开搜索，动态由 `SEARCH_INDEX_SHARES` 控制，题库查询校验考试令牌和开放状态。关闭搜索引擎或引擎不可用时，文章查询降级至 SQL。

---

## 五、前端约定

### 1. 目录、客户端与路由

- 接口类型按业务放在 `src/api/types/`，API 模块直接引用所属文件。已有页面可继续从 `src/api/types.ts` 导入公开类型。新增类型时同步维护具名导出，避免类型文件反向引用汇总入口。
- 后台轮询使用 `src/composables/useVisiblePolling.ts`，把收到的 `AbortSignal` 传给请求。页面隐藏或组件停用时停止刷新，恢复后只补查一次。共享请求无法直接取消时，在写回组件前检查信号。
- 终端页的连接、标签、常用主机和 SFTP 目录状态分别由 `src/components/shell/` 下的模块管理。证书表单、PEM 校验、账户和证书列表位于 `src/components/certs/`，页面只负责组合与切换。
- **分层**：`src/api/` 封装请求（组件不直接调用 axios）；`api/client.ts` 统一解包 `{code, message, data}`、导出 `toParams()` 过滤空查询参数并将非 0 或网络错误转为 `ApiError`，开启 `withCredentials` 携带 HttpOnly Cookie；视图与 store 只处理 `ApiError`。
- 公开页面在 `src/router/routes.ts` 注册。开发时按路径前缀分发，生产按子域名加载同一份定义。同域页面使用 `RouterLink`，跨板块地址使用 `utils/nav.ts` 的 `areaUrl()` 或 `homeUrl()`。
- 在路由 `meta` 中声明页面策略。允许收录的页面设置 `indexable`，由模块开关控制的页面指定 `platformModule`。令牌链接、搜索结果和后台页面保持默认禁止收录。需要恢复滚动位置的列表设置 `restoreList`，并在 `ContentPage` 上绑定 `:data-list-ready`，等待列表渲染后再恢复位置。
- 后台业务页通过 `src/router/admin.ts` 的 `adminPage()` 注册。登录及初始化入口单独声明，守卫与登录回跳逻辑位于 `src/router/access.ts`。所有后台请求仍由网关校验权限。新增页面时运行 `src/router/routes.test.ts` 覆盖的路径和权限测试。
- 站点外观与开关由 `stores/site.ts` 管理。公开页面读取模块使用 `loadModules()`，失败时保留已有开关。管理表单使用 `refreshModules()` 确认原值，失败时提供重试，避免以默认开关覆盖线上设置。

### 2. 依赖、性能与构建约束

- **TypeScript 锁定 `~5.9.x`**：`vue-tsc` 依赖 `typescript/lib/tsc` 内部路径，升级至 TS 7 会触发 `ERR_PACKAGE_PATH_NOT_EXPORTED`。
- **`vite.config.ts`**：显式配置 `server.host = '127.0.0.1'`；`manualChunks` 保持**函数形式**将 `vendor-vue`、`vendor-markdown`、`vendor-echarts`、`vendor-http` 拆块。
- **按需引入与懒加载**：`HomeView` 走动态 import；代码高亮仅引入 `highlight.js/lib/common`；`composables/useEcharts.ts` 按需注册柱状图与雷达图，用 `watch(container)` 处理 `v-if` 延迟挂载与重新计算重载（知识点少于 3 维不画雷达图；统计页柱状图按条数动态算高并启用 `containLabel: true`）；hero 轮播仅挂载当前与相邻张图片 URL。
- **静态资源**：`public/favicon.svg` + `index.html` 静态 meta；**禁止在 `public/` 放 `robots.txt`**（会遮蔽后端 `src/routes/seo.rs` 按 Host 动态生成规则）。下载逻辑统一走 `utils/download.ts`。

### 3. 视觉主题与样式规范

- **四层结构与设计系统规范**：`src/styles/global.css` `:root` 语义变量（8pt/4pt 间距 `--space-1`~`--space-12`、12 列响应式栅格 `.grid-12`/`.col-span-*` 与 `--grid-gutter`、5 级深度阴影 `--shadow-inset`/`--shadow-canvas`/`--shadow-card`/`--shadow-popover`/`--shadow-modal` + 顶部内高光 `--color-hairline`、同心圆角尺度 `--radius-xs(6px)`/`--radius-sm(8px)`/`--radius-md(12px)`/`--radius-lg(16px)`/`--radius-xl(20px)`/`--radius-pill`、`--z-nav: 30` 到 `--z-toast: 90` 单调递增层级、`--color-input` 输入框凹槽底色）→ `.app-bg` 背景层 → `global.css` 基础组件层（含 `.card--interactive`、`.button--sm/md/lg`、`.mono`、`@media print`）→ 各 `.vue` `<style scoped>` 仅写布局不覆写 `.link`/输入底色，`.item` 刻意保留组件语义不全局抽离。
- **阅读与交互增强**：博客详情页在桌面端展示右侧吸顶目录、正文图片接入 `ImageLightbox`、分类与标签可点击筛选跳转；非后台内容页右下角提供遵循系统动效偏好的 `BackToTop`；`DialogHost` 统一支持 `optional`、`requireAnyField` 与纯化确认状态判断；后台评卷支持已评题目「修改评分」与 `?filter=pending` 入 URL。
- **运行时主题**（`utils/theme.ts` `buildThemeVars`）：写入前先清空全部 `MANAGED_THEME_VARS`；三段渐变仅限默认金配色；主色上文字颜色按相对亮度（阈值 `0.179`）自动计算 `--color-on-accent`；后端 `PUT /api/v1/home/config` 对 `theme` 做字段合并而非整对象覆盖；`useEcharts.ts` 提供 `readChartTheme()` 运行时读取 `:root` CSS 变量，使 ECharts 随自定义主色联动（同时保留 `CHART_THEME` 兜底与导出）。

### 4. 安全渲染、UA 解析与前端测试

- **Markdown 渲染**（`composables/useMarkdown.ts`）：`markdown-it({ html: false })` + `DOMPurify.sanitize()` 双层 XSS 防护。
- **设备 UA 解析**（`utils/device.ts`）：不引入百 KB 级三方库；按「品牌标识（含 PC/iOS 变体）→ 应用内浏览器 → `; wv)` WebView → `ArkWeb`/`HarmonyOS` → `Chrome`/`Safari` 内核」5 档顺序识别，`HarmonyOS` 判在 `Android` 之前；悬停 `title` 展示原始 UA。
- 在 `frontend` 目录运行 `npm test`，用 Vitest 检查路由、状态管理、接口和工具函数。涉及真实页面、会话与 DOM 的场景使用下方浏览器测试。

<a id="browser-tests"></a>
### 5. 浏览器测试

在仓库根目录运行 `bash scripts/check.sh e2e`。需先安装前端依赖、后端构建工具、Docker、Chrome 或 Chromium 和 `ss`。可设置 `CHROME` 指定浏览器可执行文件的绝对路径。请预留本机 5173、8001 端口，端口已占用时脚本会退出。

脚本启动一次性 MySQL、网关和 Vite，浏览器使用独立配置目录和虚拟认证器。测试覆盖初始化、Passkey、TOTP、设置加载与分组保存失败、全局背景、考试和监考等流程。退出时清理临时服务、浏览器配置和测试数据库。后台截图默认写入 `_smoke/visual/`，可通过 `E2E_SHOT_DIR` 指定独立目录。

直接运行 `npm run test:e2e` 会连接已经启动的服务并写入数据，仅限手工准备的一次性空库环境。

### 6. 公开地址与分享预览

前台通过快捷键 Ctrl/⌘ + K 或 / 打开搜索。页脚链接指向当前版本的源代码，发布修改版时应让链接指向实际运行版本。

- 地址生成集中在 `frontend/src/utils/nav.ts`。同板块路由用 `areaPath` 或 `postPath`，跨板块跳转用 `areaUrl` 或 `homeUrl`。复制时用 `publicUrl`、`postUrl`、`examUrl` 生成包含协议和端口的完整地址。文章标识和令牌传原值，路径段只编码一次。后台复用 `ShareLink.vue` 与 `useCopyLink`。
- 公开页用 `setPageMeta` 设置标题、摘要和封面，分享弹窗与页面元数据共用同一份内容。文章分享地址使用数据库返回的标识。列表只保留有效筛选和非首页页码。令牌页、搜索页和管理页不生成公开预览。
- 在 `backend/gateway/src/preview-agents.txt` 维护明确的抓取标识。运行 `node scripts/sync-previews.mjs` 更新 Vite 和三套 Nginx 模板，仓库检查会验证生成结果。不要把普通内置浏览器标识列为抓取代理。
- 新增可分享页面时，一起更新 `routes/seo.rs` 的公开路由、Vite 的开发路径与同步脚本的生产路径，保持浏览器和抓取服务看到的规范地址一致。内部分流会覆盖 `X-Qingci-Page`，由 Rust 按已配置主机和模块开关读取公开元数据。文章预览不增加阅读数。旧版 `/social-card/{slug}` 保留跳转，当前文章地址的预览不跳转。站点、内容与模板共同决定服务端预览缓存键。每次都重新核实可见性，每实例最多保留 128 条，5 分钟过期。
- 生产页面的元数据和文章纯文本预览在 `routes/seo.rs` 生成。正文只读取前 131072 个字符，最多 512 段。必须对正文做 HTML 转义，对 JSON-LD 转义尖括号，SSI 只保留构建入口这一条指令。Vite 构建在 `dist/qc-entry.html` 写入资源标签，开发服务器仍直接运行 Vue。Vue 切换路由时同步更新结构化数据并清除上一页内容。
- 使用 `bash scripts/check.sh e2e` 验证抓取响应、分享弹窗和复制失败回退。构建一体化镜像后，`bash deploy/allinone/test-rust-routes.sh <镜像名>` 验证 Nginx 和网关之间的实际分流。

---

## 六、构建、CI/CD 与运维脚本分工

一体化镜像入口为 `deploy/allinone/entrypoint.sh`。控制脚本是 `allinone-manage.sh`，分容器向导是 `docker-setup.sh`。维护者通过 `deploy/package-offline.sh` 生成部署包、两种镜像包和校验清单，用户通过 `install-offline.sh` 在本地加载。构建和部署详见[部署指南](deploy-guide.md)。

正式发布前将下列命令中的 `vX.Y.Z` 换成目标版本。同步脚本更新工作区版本、前端版本、锁文件、安装脚本及部署示例。手动编写 `docs/release-notes.md`，首行以 `## vX.Y.Z` 开头。检查通过后再提交并打标签。

```bash
node scripts/version.mjs --set vX.Y.Z
# 写好发版说明后
bash scripts/check.sh repo vX.Y.Z
bash scripts/check.sh
```

| 产物 / 脚本 | 运行位置 | 职责 | 详情 |
| --- | --- | --- | --- |
| `.github/workflows/ci.yml` | GitHub Actions | 并行运行 repo、backend、frontend 三组检查 | [`deploy-guide.md`](deploy-guide.md) |
| `.github/workflows/docker-publish.yml` | GitHub Actions | 检查版本和部署配置，推送 api、web、allinone 到 GHCR，正式发布时核对镜像提交号后打包离线镜像并上传到 GitHub Release | [`deploy-guide.md`](deploy-guide.md) |
| `docker-compose.yml` | 生产宿主 | 编排 `api`（Rust 网关）与 `web`（Nginx + `dist`），可选 `db` / `search` profile | [`deploy-guide.md`](deploy-guide.md) |
| `backend/docker-entrypoint.sh` | `api` 容器内 | 按 `RUN_MIGRATIONS` 自动执行 `qingci-gateway migrate`，按配置初始化搜索并启动网关 | [`deploy-guide.md`](deploy-guide.md) |
---

## 七、Rust 统一网关与个人 Web 服务平台（`backend/gateway`）

`qingci-gateway`（Axum + SQLx + Tokio）直接处理公开内容、全部后台读写、WebSSH/SFTP 和个人 Web 服务平台请求。

- **共享基础设施**：
  - `src/auth.rs`：`AuthUser` / `OptionalAuthUser` 提取器直接校验 `qingci_session` Cookie 的 SHA-256 摘要（查询 `sessions` / `users` 表）；`GET /api/v1/gateway/auth/verify` 供 Nginx `auth_request` 子请求完成全站统一 SSO 鉴权并返回 `X-Qingci-User`。
  - `src/crypto.rs`：基于 `SECRET_KEY` 的用途隔离密钥派生（HMAC-SHA256）、AES-256-GCM 文本加解密（加密剪贴板）及加盐 SHA-256 提取码哈希。
- **模块化子系统（`src/modules/`）**：
  - `sites.rs` 注册静态站点路由，`sites/` 分别管理归档解压、路径、文件、发布、Nginx 映射及 `/s/{slug}/` 子路径访问。同一站点的写操作串行执行。`.zip` 和 `.tar.gz` 在临时目录校验并解压，拒绝路径穿越和符号链接，限 5000 文件与 200 MB 解压总量，支持 `strip_root` 与 `replace`/`merge`。发布及失败回退的集成用例见 `tests/cases/sites.rs`。
  - `gateway_rules.rs`：自定义 301/302 重定向规则（同步 `.redirects.tsv`）与服务健康探针（60s 巡检反代与门户卡片，状态跃迁写入 `ops_audit_logs`）。
  - `portal.rs`：个人服务导航门户（公开访客仅见 `public`，管理员登录态可见 `admin` 与实时状态）、一键同步静态站/反代，以及模块开关与首页模式（`ops_kv_state.platform_modules`）。
  - `shortlinks.rs`：短链 CRUD 与 `/go/{code}` 跳转。可用短链对 HEAD、识别出的预取和预览请求返回 204，不下发目标地址。普通访问在计数与统计事务提交后返回 302。`/api/v1/links/admin/` 下的统计、历史网址、检查及模板均要求登录。
  - `pastes.rs`：AES-256-GCM 加密剪贴板（`GET /api/v1/platform/pastes/s/{slug}` 对密码/阅后即焚仅返回元数据防预抓取误销毁，`POST .../unlock` 校验并消费）。
  - `fileshare.rs`：文件中转站（流式下载、SHA-256、提取码、过期清理与原子最大下载次数）。
  - `cron.rs` 管理 HTTP 任务，`cron/dispatch.rs` 在短事务中领取任务，释放数据库连接后发起请求，最后用同一个事务写入结果和日志。每轮最多同时发送 4 个不同任务。执行状态和恢复规则见[运维中心](ops-center.md#定时任务)。
  - `traffic.rs` 统计总请求、状态码分布、平均延迟和最近 24 个 UTC 小时的流量。热门路径按 Axum 路由模板聚合，未匹配的请求统一记为 `[unmatched]`。避免把实际请求路径、令牌或查询串作为统计键。
