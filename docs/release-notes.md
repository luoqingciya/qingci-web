## v1.3.20 · 访问防护与导航整理

- **访问防护**　在「基础设施 → 运维 → 访问防护」调整采集器拦截、公开内容、搜索和常规接口的请求频率。可按 IP 查看临时限制原因、剩余时间并手动解除。网关超限响应提供 HTTP 429 和 `Retry-After`。
- **后台设置**　侧栏新增「系统管理」，集中管理站点设置、账号安全和系统维护。站点设置拆成六个分栏，支持跨栏保留草稿和全局搜索直达。全文搜索与数据库规整移到「系统维护」。移除「最近访问」，保留收藏和折叠偏好。
- **前台导航**　桌面和手机统一从「导航 → 实用工具」进入三阶魔方复原。保留全站搜索和 `/cube` 直达地址。
- **工程维护**　Rust 网关和运算库共用 Cargo 工作区与锁文件。统一版本同步、前端检查、后端测试和打包流程。

## 升级注意

- 从 v1.3.19 升级无需变更数据库结构，继续使用基线 `b92688773307`。升级前备份数据库、配置、密钥及持久化文件，包括 Git 暂存目录。保留原部署目录、环境文件、Compose 项目名和数据卷。分容器部署需同步升级 Web 和 API。重建容器会短暂中断访问和终端连接，请避开正在进行的考试、推送和文件上传。
- 访问防护默认开启。使用外部代理或 CDN 时请核对客户端 IP 识别，避免多个访客共享代理地址的限额。具体阈值及适用范围见[访问防护配置](https://github.com/luoqingciya/qingci-web/blob/v1.3.20/docs/deploy-guide.md#request-protection)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
