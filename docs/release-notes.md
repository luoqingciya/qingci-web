## v1.3.10 · Rust 后端、文件浏览和答题体验

- 一体化和分容器部署均由 Rust 服务接管 API、WebSocket、运维命令和定时任务，移除 Python 服务及相关运行依赖。
- 备份和恢复按二进制保留 Passkey 的设备标识。升级前的 MySQL 快照也会以十六进制导出二进制字段。
- 后台「基础设施 → 文件浏览」支持只读查看上传文件和托管站点。可按需挂载一个宿主机共享目录，默认不开放。
- 优化刷题、考试入口、答题卡、监考提示、成绩和错题本。支持标记、快速切题、刷题搜索、草稿恢复与保存失败重试。手机端提供底部操作栏和抽屉式答题卡。

## 升级注意

- 先备份数据库、配置、密钥及持久化文件。v1.3.9 的数据库基线 `b92688773307` 保持不变。更早的数据库请先使用 v1.3.9 完成迁移并核验。
- 下载本版工具包，在原部署目录保留环境文件、Compose 项目名、Passkey 配置和数据卷。分容器部署需同步更新 Web、API 和反向代理配置。重建容器会短暂中断访问和终端连接，请避开正在进行的考试。
- 自建服务需切换到 `qingci-gateway`，详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.10/docs/deploy-guide.md)和[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.10/docs/database.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
