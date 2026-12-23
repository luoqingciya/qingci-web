## 全文搜索与离线部署

- All-in-One 内置 Meilisearch 1.12.8。首次启用时自动初始化索引，后台「站点设置 → 备案与维护」支持查看状态和重建。可切换到外部服务或关闭搜索引擎，文章仍可使用 SQL 搜索。
- 修复一键安装默认版本、初始化地址、备份失败识别及离线环境拉取镜像的问题。
- 项目代码采用 AGPL-3.0-only。第三方组件保留各自许可。
- 数据库迁移版本沿用 v1.3.0 的 `f71456671105`。升级请保留原配置、密钥和数据卷，先独立备份。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

在专用部署目录校验下载文件，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级使用原部署目录，把 `init` 替换为 `upgrade`。详细操作见包内 `docs/deploy-guide.md`。
