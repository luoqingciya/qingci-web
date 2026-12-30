# qingci-web

qingci-web 是单账号个人网站，包含博客、动态、服务导航、静态托管、短链、待办与笔记、考试和服务器管理。支持文章留言与审核、浏览统计、文章版本恢复、阅读偏好、全站搜索、后台自定义快捷操作和夜景主题。

[下载正式版本](https://github.com/luoqingciya/qingci-web/releases/latest) · [部署与升级](docs/deploy-guide.md) · [备份恢复](docs/backup-restore.md) · [AGPLv3](LICENSE)

## 快速安装

Linux amd64 服务器先安装 Docker 和 Compose 插件。从正式版部署包解压目录或对应标签的源码根目录运行。新安装推荐一体化镜像，默认启用内置搜索。已有实例请先看[升级和回退](docs/deploy-guide.md)。

```bash
bash allinone-manage.sh init
```

一体化首次部署可直接导入后台域名的证书 ZIP 或 PEM 文件。已启动但打不开 HTTPS 时，参照[首次配置 HTTPS](docs/deploy-guide.md#首次配置-https) 补装证书，无需重新初始化。

分容器安装使用 `bash docker-setup.sh --up`。仅生成配置可省略 `--up`。生产环境在 `https://admin.example.com/setup` 初始化。请将示例域名换成实际域名，先配置解析与 HTTPS。

**离线安装**需要同一版本的 `SHA256SUMS`、`-deploy.tar.gz` 工具包及 `-allinone.tar.gz` 或 `-compose.tar.gz` 镜像包。按[部署指南第三节](docs/deploy-guide.md)校验，解开工具包后运行 `bash install-offline.sh allinone init`，分容器将 `allinone` 换成 `compose`。安装脚本不联网拉取镜像。

**统一运维**在原部署目录运行 `./qingci.sh help`。使用 `./qingci.sh check` 预检，`./qingci.sh upgrade --bundle <新版部署包>` 离线升级，`./qingci.sh cleanup --dry-run` 查看清理计划。升级验证通过后自动保留当前版和升级前实际运行版本。请先阅读[升级、演练和回滚](docs/deploy-guide.md#五升级和回退)，特别是跨数据库版本恢复的说明。

[后台运维中心](docs/ops-center.md) · [WebDAV 增量备份](docs/incremental-backup.md) · [静态资源与日志管理](docs/performance-logs.md)

**WebDAV 迁移**前请在后台导出密钥灾备包。缺少旧密钥时可选择[保留本站账号与凭据](docs/backup-restore.md#丢失旧密钥时恢复业务数据)，恢复文章等业务数据。

**搜索**可在“系统管理 → 系统维护 → 全文搜索”查看引擎状态与重建索引。默认只索引公开文章和按考试隔离的题目。生活动态由 `SEARCH_INDEX_SHARES` 单独控制。关闭引擎后文章仍可用数据库检索。

## 技术栈

| 层面 | 选型 | 说明 |
| --- | --- | --- |
| 后端 | Rust、Axum、SQLx、Tokio | `qingci-gateway` 统一提供所有 HTTP 接口、WebSocket、运维 CLI 和定时任务 |
| 计算库 | Rust 库 `qingci_accel` | 随后端编译，负责图片处理、搜索摘要、考试判分与统计、证书、备份和主机监控 |
| 数据 | MySQL 8.4，可选 Meilisearch 1.12.8 | 业务数据以 MySQL 为准，搜索索引可以重建 |
| 前端 | Vue 3、Vite、TypeScript | 同一份 `dist` 通过域名分发全部板块，支持经典首页、平台导航门户与模块开关 |
| 外部服务 | OpenAI 兼容 API、Gemini、Claude、SMTP、WebDAV、S3 兼容对象存储 | 按需配置 |
| 部署 | 一体化镜像或 Docker Compose | 一体化镜像内置 Nginx、Rust 后端、MySQL 和 Meilisearch，数据持久化至 `/data` |

## 核心模块与访问入口

| 板块 | 生产域名 / 路由 | 本地路径 | 说明 |
| --- | --- | --- | --- |
| 首页与服务门户 | `www.<域名>`（`/portal`） | `/`、`/portal` | 经典或门户布局，支持首页挂件、服务导航及实时健康状态 |
| 博客与动态 | `blog.<域名>`、`share.<域名>` | `/blog`、`/share` | 文章/归档/搜索/XSS 防护、多图动态、图片排序、心情选择、排版预览、受模块开关控制 |
| 托管静态站点 | 独立域名或 `/s/<slug>/` | `/s/:slug/` | 列表与卡片视图、访问入口预览、Rust 解压与防越界校验，支持 SPA 回退、自动匹配 SSL、目录浏览与 SSO 保护 |
| 个人工具公开入口 | `/go/{code}`、`/p/{slug}`、`/d/{token}` | 同左 | 短链 302 与访问分析、AES-256-GCM 加密剪贴板（阅后即焚）、带提取码文件中转 |
| 三阶魔方复原 | `www.<域名>/cube` | `/cube` | 拍照识别、六面填色、多方案求解与立体分步动画 |
| [AI 网关](docs/ai-gateway.md) | `admin.<域名>/ai-gateway`、`www.<域名>/chat` | `/admin/ai-gateway`、`/chat` | 多上游模型路由、独立密钥与限流、多模态对话、Rust 命令行客户端 |
| 后台 & 运维平台 | `admin.<域名>` | `/admin` | 分为「概览 / 门户与内容 / 个人工具 / 服务托管 / 基础设施 / 系统管理」六组 |
| [Git 仓库备份](docs/git-backup.md) | `git.<域名>` 接收推送 | `/admin/git-backup` 管理 | 全站选择 GitHub Actions 或本机推送，定时仅将有变更的仓库打包到 S3，每仓库一个文件 |
| 考试 & 刷题 | `exam.<域名>/{token}` | `/exam/:token` | 刷题、错题本、正式考试、切屏与截屏监考、统计与多格式导出 |

### 网址与分享

- 新文章留空「文章网址」时，首次保存会按标题生成最多 48 个字符的短地址，重名时自动加序号。也可手填最多 255 个英文字母、数字、短横线或下划线。修改标题或清空输入框会保留已保存的网址。已发布文章更换网址后，旧链接以 301 直接跳转到最新版，未公开的草稿不会对外跳转。
- 公开页底部有「分享此页」，阅读时也可点「分享文章」。可复制网址、Markdown 或标题和网址，也能调用系统分享，在浏览器内生成并下载二维码与海报。文章目录每一节都有分享按钮。点击动态时间可以单独打开这条动态。文章分享直接使用文章网址，旧版 `/social-card/{slug}` 链接仍可打开。
- 后台文章、考试、工具箱、托管站点和导航门户提供完整地址复制。工具链接指向主站，考试链接指向考试子域。请仅向指定接收人发送包含访问令牌的地址。

### 文章留言与浏览统计

- 访客在公开文章底部填写昵称、邮箱和纯文本留言。昵称最多 32 个字符，正文最多 1000 个字符。邮箱只做格式校验，使用站点密钥加密保存，仅管理员可查看。请勿在正文留下个人信息。
- 在「门户与内容 → 留言审核」通过、拒绝、撤下或删除留言。只有已通过且文章仍公开的留言对访客可见。删除留言会移除邮箱，彻底删除文章时也会清除所属留言。
- 展开「留言过滤」可按行配置最多 100 个过滤词，每个词最多 32 个字符。规则匹配昵称与正文，忽略大小写与空白，仅对新提交生效。内置规则拦截常见链接、标签和隐藏字符。每个 IP 可连续尝试 3 次，每 20 秒恢复一次。重复提交相同留言只保留一条，通过过滤后仍需人工审核。
- 「概览 → 浏览统计」提供近 7 天或 30 天趋势、每日浏览量与独立 IP、页面分布和热门文章。按北京时间划分日期。只记录首页、关于、导航、魔方、博客和动态等公开页面。文章按成功读取详情的次数统计，其他页面按前台路由访问上报。共享网络和自动请求会影响计数。网关流量统计仍单独统计请求。

### 后台系统管理

- **站点设置**分为基础与品牌、外观与主题、首页布局、关于页、页脚与备案、平台模块。站点与备案图标共用上传、预览和清除操作。备案关闭时保留配置，首页布局会提示依赖的模块。切换分栏会保留草稿，恢复原值后自动移除改动，可按 Ctrl / ⌘ + S 统一核对并保存。旧的 `?tab=compliance` 链接会打开页脚与备案。
- **账号安全**管理密码、动态码、Passkey 和登录设备。
- **系统维护**提供全文搜索索引状态、重建操作和数据库规整。也可以在后台全局搜索中输入“索引”或“数据库”直接进入。

### 首页挂件

在「后台 → 系统管理 → 站点设置 → 首页布局」分别开关时钟、每日一言和随机文章，点击保存并确认。旧站点默认显示三个挂件，全部关闭后首页不保留挂件栏。时钟和短句按访客本地时间更新，访客可手动换一句或收起挂件。收起偏好保存在当前浏览器。随机文章只从公开文章中选择，关闭文章模块或没有公开文章时会隐藏。

### 三阶魔方复原

在前台「导航」的「实用工具」分类中打开「三阶魔方复原」，也可通过全站搜索或原地址 `/cube` 进入。该页面随「个人工具箱」模块开关显示或隐藏。首次打开可直接用示例生成步骤，也可随机打乱或输入打乱公式。

复原实物时，先确认白色中心在上、绿色在前、红色在右。正对四个侧面时白色中心朝上，拍顶面时蓝色中心朝上，拍底面时绿色中心朝上。换面时转动整个魔方，保持各层相对位置不变。

- 使用**图像识别**时，可逐面选择照片，或在 HTTPS 主站点击「打开相机」授权后拍摄。将整面对齐九宫格，可拖动、缩放、旋转照片。取色容易受反光和色温影响，尤其要核对红橙两色和带问号的格子。选色后点格子校正。中心与所选面不符时，切换到正确的面，或确认实物朝向后点中心校正。每次确认填入一面，可撤销。图片只在本机处理。部署时请检查[相机权限](docs/deploy-guide.md#魔方工具的相机权限)。
- 要**手动录入**，点击「录入实物」，按提示填好 48 个非中心格。选好颜色后，用鼠标或手指在九宫格、展开图上拖动即可连续填色。立体视图需先开启「拖动填色」，拖动空白处仍可旋转。每次拖动可整笔撤销，单点同色格可擦除。

点击「生成复原步骤」，浏览器会在 Web Worker 中搜索并重放校验，最多给出三套不同方案。可按步数、起手和半圈次数选择。半圈计一步，推荐方案取候选中步数最少的解，不保证全局最短。简单状态可能只有一套方案。

按白顶绿前握好魔方，正对要转的面判断方向。例如 `R` 表示右面顺时针转 90°，`R'` 为逆时针，`R2` 为半圈。可单步前进、后退、调速播放或复制公式。切换方案会从原始状态开始，跟转实物时请先退回起点。颜色、方案和进度只保存在当前浏览器，刷新后可接着操作。

### 链接中心

在「后台 → 服务托管 → 链接中心」管理短链、重定向和历史网址，也可以自定义分享卡片。旧版工具箱和证书页的相关链接会自动进入对应栏目。

- 创建短链可设置访问次数上限和到期时间。HEAD、已识别的预览服务与预取请求不会扣减次数。访问分析展示最近 30 天的有效点击、来源分类、预览和失效原因。删除短链会同时删除其统计。
- 「链接检查」手动核对已发布文章中的站内链接、短链、上传图片和封面，并列出最近探测失败的导航服务。外部地址和无法核实的路径计入跳过数。可随时停止检查。
- 「分享卡片」可设置标题模板、默认摘要与封面。例如 `{title} · {site}`。文章和动态优先使用自身内容，跨域图片无法用于画布时，海报会改用内置封面。

### 域名与路径跳转

在「后台 → 服务托管 → 链接中心 → 重定向」管理整域名和精确路径的 301、302 跳转。建议先用 302 测试，确认后再切换为 301。详见[匹配优先级与部署条件](docs/deploy-guide.md#redirect-rules)。

### 反爬与高频请求限制

在「后台 → 基础设施 → 运维 → 访问防护」配置采集器拦截和每 IP 访问频率，查看临时限制原因、剩余时间并手动解除。详见[访问防护配置](docs/deploy-guide.md#request-protection)。

### 文件浏览

在「后台 → 基础设施 → 文件浏览」只读浏览上传文件和静态站点。通过[只读挂载宿主机目录](docs/deploy-guide.md#host-files)可增加一个共享目录。其他机器可使用「终端」的 SFTP 面板。

## 目录结构

```text
qingci-web/
├── backend/
│   ├── Cargo.toml / Cargo.lock          # Rust 工作区与共享依赖锁
│   ├── gateway/                         # Rust 应用、CLI、SQL 基线与集成测试
│   ├── rust/                            # qingci_accel 计算库及单元测试
│   ├── .env.example                     # 本地配置模板
│   ├── Dockerfile                       # API 镜像
│   └── docker-entrypoint.sh             # 分容器启动入口
├── frontend/
│   ├── Dockerfile                       # 多阶段构建前端dist并打包为 Nginx 运行时镜像
│   ├── src/                             # api / components / composables / router / stores / styles / utils / views
│   └── tests/e2e/smoke.mjs              # 无头 Chrome + CDP 虚拟认证器端到端冒烟
├── deploy/
│   ├── docker/                          # Docker Web 容器内置 Nginx 主配置、路由与安全头
│   └── openresty/                       # 历史 1Panel OpenResty 宿主机模板参考
├── scripts/                             # 本地与 CI 共用的检查和版本同步脚本
├── .github/workflows/                   # GitHub Actions CI 门禁与 GHCR 镜像发布工作流
├── docker-compose.yml                   # 生产 Docker 编排（api + web，可选 db / search profile）
├── qingci.sh                            # 统一部署、检查、回滚与恢复演练入口
├── allinone-manage.sh                   # 一体化安装、快照、升级与索引重建
├── install-offline.sh                   # 与 Release 部署包中的 VERSION 和 IMAGES.sha256 配合
├── docker-setup.sh                      # 交互式部署配置向导（生成 .env 与外部 Docker 网络配置）
├── .env.example                         # Docker 生产环境唯一配置模板（复制为根目录 .env）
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

安装 Git、Rust 稳定版、C/C++ 编译工具、CMake、pkg-config 和 OpenSSL 开发库。修改 `backend/.env`，使用本地数据库、开发域名和独立密钥，详见[开发指南](docs/dev-guide.md)。从旧部署升级时请先核对[数据库基线](docs/database.md)，保留原密钥。

```bash
cd backend
test -e .env || cp .env.example .env
chmod 600 .env
# 先编辑 .env，再执行下列命令
cd gateway
cargo run --locked -- migrate
cargo run --locked -- serve
```

后端只需启动一次。通过 `http://127.0.0.1:8001/api/v1/health` 和 `/api/v1/health/db` 核对进程及数据库。开发时通过下方 Vite 入口访问前后台。

### 3. 启动前端

```bash
cd frontend
npm ci                                   # 推荐 Node 22.12 以上的 22.x 或 Node 24
npm run dev                              # 监听 127.0.0.1:5173 并代理 /api/v1/ 与 /uploads
```

> Passkey 的来源与域名必须匹配。使用 `RP_ID=localhost` 和 `RP_ORIGIN=http://localhost:5173` 时，浏览器也请访问 `http://localhost:5173`。

首次访问 `http://localhost:5173/admin/setup` 创建单账号，按提示注册 Passkey 并按需启用 TOTP。之后可用 Passkey 直接登录，或密码 + TOTP（若已绑定）登录。

## 常用命令速查

| 场景 | 命令 |
| --- | --- |
| 一体化镜像联调 | `bash deploy/allinone/test-rust-routes.sh qingci-web-allinone:local` |
| 提交前完整检查 | 在仓库根目录执行 `npm --prefix frontend ci`，再运行 `bash scripts/check.sh`，详见[检查环境](docs/dev-guide.md#backend-tests) |
| 版本、Shell 与 Compose 检查 | `bash scripts/check.sh repo` |
| 计算库测试与检查 | `cd backend/rust && cargo fmt --check && cargo test --locked && cargo clippy --all-targets -- -D warnings` |
| 后端测试与检查 | `bash scripts/check.sh backend`（含 Git 备份集成测试） |
| 前端静态检查、类型、单测与构建 | `bash scripts/check.sh frontend` |
| 浏览器 E2E 冒烟 | `bash scripts/check.sh e2e`（需 Chrome 或 Chromium，自动创建并清理测试库） |
| 运维命令 | 在 `backend/gateway` 运行 `cargo run -- status`，容器内使用 `qingci-gateway status`。[完整命令](docs/dev-guide.md#cli) |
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
| [`docs/git-backup.md`](docs/git-backup.md) | 接收推送、签发凭据、定时上传与恢复 | 接入 GitHub Actions、本机 Git 或 S3 时 |
| [`docs/backup-restore.md`](docs/backup-restore.md) | 数据库与上传目录备份、恢复演练与验证口径 | 配置计划任务、灾备恢复 |
| [`docs/launch-checklist.md`](docs/launch-checklist.md) | 上线与版本升级逐项核对清单 | 每次正式发布前后 |

### 历史归档

- [`docs/plan.md`](docs/plan.md)：项目初始技术规划基线（历史背景参考）。
- [`docs/review-2026-11.md`](docs/review-2026-11.md)：2026-11 全项目审阅与整改台账快照。

## 开源许可

本项目代码使用 [GNU Affero General Public License v3.0](LICENSE)（`AGPL-3.0-only`）。前台页脚“源代码”指向相应版本。发布自己的修改版时，请将 `frontend/src/components/SiteFooter.vue` 中的链接更新到实际部署的对应源码。依赖及打包组件见[第三方说明](docs/third-party.md)。
