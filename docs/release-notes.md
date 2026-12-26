## v1.3.11 · 预约发布、文件下载与后台操作修复

本版修复了逐页测试中发现的 15 个问题。

- **文章发布**　预约文章到期后再同步动态和搜索索引，服务重启后能补发。取消预约后可以立即发布。修复部分中文标题生成的地址无法再次保存的问题，并为搜索和归档保留站内路径。
- **文件与任务**　中文文件名可以正常下载，响应构建失败不再消耗下载次数。修复定时任务日志写入和读取失败，支持在弹窗内重试读取。
- **搜索与归档**　后台支持按文章正文、动态心情搜索，归档页选中年份与实际定位保持一致。
- **静态托管与运维**　仅独立域名模式要求填写有效域名。修复站点标识校验、弹窗遮挡错误提示和切换标签丢失登录保护草稿的问题。
- **手机布局**　监考、统计、成绩报告和站点长文件名适应窄屏，无需横向滚动查看完整内容。

## 升级注意

- 从 v1.3.10 升级无需变更数据库结构，继续使用基线 `b92688773307`。更早且尚未达到该基线的数据库请先通过 v1.3.9 完成迁移。升级前备份数据库、配置、密钥和持久化文件。
- 保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试。
- 本次修复不会删除旧版已生成的动态或改写已有文章链接。已有站点若使用仅独立域名模式且缺少域名，请先补全域名再部署。
- 详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.11/docs/deploy-guide.md)和[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.11/docs/database.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
