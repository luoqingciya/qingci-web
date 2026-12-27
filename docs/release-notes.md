## v1.3.16 · 降低常驻内存和大文件处理峰值

- **内置 MySQL**　降低空闲时的内存占用，缩小 MyISAM 键缓存和临时表内存预算。后台连接数、慢查询和缓冲池命中率等指标仍可查看。
- **文件中转与静态站点**　上传时分块写入数据卷，中转文件同步计算校验值。站点归档从磁盘解包，静态文件分块返回。中转文件和部署包上限仍为 200 MiB，站点单文件上限仍为 50 MiB。请为上传和解压预留磁盘空间，每个上传文本字段限 64 KiB。
- **网关与运维**　精简系统资源采样，减少图片缩放时的像素复制。定时任务仅读取响应摘要，搜索服务繁忙时合并排队的文章索引更新。
- **魔方取景**　连续换图时复用画布、释放已解码的位图，跳过过期的照片选择。照片继续仅在浏览器本地处理。

## 升级注意

- 内置 MySQL 默认采用 `MYSQL_PERFORMANCE_SCHEMA=OFF`，升级时未显式设置的实例也会生效。外部监控依赖 `performance_schema` 或 `sys` 诊断视图时，请在升级前将该项设为 `ON`。详见[内存与备份空间](https://github.com/luoqingciya/qingci-web/blob/v1.3.16/docs/deploy-guide.md#内存与备份空间)。外部 MySQL 的配置不受影响。
- 从 v1.3.15 升级无需改动数据库结构，继续使用基线 `b92688773307`。尚未达到该基线的旧数据库请先通过 v1.3.9 完成迁移，详见[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.16/docs/database.md)。
- 升级前备份数据库、配置、密钥和持久化文件。保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试和文件上传。升级后刷新已打开的网页。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
