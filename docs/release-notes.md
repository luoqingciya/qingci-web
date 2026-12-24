## v1.3.7 · 优化前后台交互，工作台迁至 Rust

- 首页轮播离开视口或切到其他标签页时自动暂停。文章页可切换卡片和紧凑列表，记住上次选择，快速筛选时取消过期请求。
- 后台切页保留侧栏位置。仪表盘默认优先展示到期任务，完成待办时只刷新工作台数据。手机待办页收拢行内操作，笔记支持键盘浏览，并修复了保存后笔记不再符合筛选条件时编辑区消失的问题。
- 仪表盘、待办和笔记的 12 个接口迁至 Rust 网关。网关也接管初始化状态、当前用户、退出登录、首页配置写入、动态增删改、文章历史版本、分享卡片、搜索查询和索引状态。Meilisearch 不可用时，文章搜索回退到 MySQL。
- 后端测试可在隔离的数据库和搜索索引上并行运行。打包离线镜像前，发布流程会暂停测试容器中的 Python 服务，经 Nginx 验证已迁移的接口。

## 升级注意

从 v1.3.6 升级无需修改数据库结构，迁移版本仍为 `b92688773307`。升级前备份数据库、密钥、配置和持久化文件，保留原部署目录、Compose 项目名和数据卷。重建一体化容器会短暂中断访问及终端连接。

**分容器部署请同时更新同版本的 Web 和 API 镜像。** 官方容器中 FastAPI 不再注册已迁移的接口，旧代理可能返回 404。自建 Nginx 或 OpenResty 直接代理后端时，请同步[本版路由规则](https://github.com/luoqingciya/qingci-web/blob/v1.3.7/deploy/openresty/qingci-locations.conf)，保留原始 Host、端口和协议。仅转发至内置 Nginx 的外层代理可沿用原入口。

Rust 网关和 FastAPI 都需要运行。密码登录、Passkey、TOTP、文章编辑、索引重建、AI 和数据库维护仍由 Python 处理。升级后可在后台域名下匿名请求 `/api/ws/dashboard`，预期返回 401 且包含响应头 `X-Qingci-Runtime: rust`，再登录检查工作台。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
