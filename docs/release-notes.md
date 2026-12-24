## v1.3.6 · 降低服务常驻内存与备份峰值

- 新装一体化的 MySQL 缓冲池默认 128M。内置 MySQL 缩小日志缓冲区、表缓存和性能统计历史，保留监控。API 保留双进程，中文链接词典和考试 PDF 组件改为按需加载。
- 本地导出和 WebDAV 备份分批读取数据库，在私有临时目录压缩各表。恢复时逐行解析，按行数和数据量分批写入。旧版归档格式、表摘要和增量链保持兼容。
- 现有部署沿用显式配置。小型站点可在一体化的 `.env.allinone` 中将 `MYSQL_BUFFER_POOL_SIZE` 改为 `128M` 后升级。分容器的内置 MySQL 使用 `.env`，外部数据库不受影响。备份前为临时表压缩文件和最终归档预留磁盘空间。

从 v1.3.5 升级无需修改数据库结构，迁移版本仍为 `b92688773307`。请使用成套镜像或同步重编 Rust 扩展，升级前备份数据库、密钥、配置和持久化文件。重建一体化容器会短暂中断访问及终端连接。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

在专用部署目录校验下载文件，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级使用原部署目录，把 `init` 替换为 `upgrade`。详细操作见包内 `docs/deploy-guide.md`。
