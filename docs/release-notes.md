## v1.3.17 · Git 仓库备份与证书签发修复

- **Git 仓库备份**　在「后台 → 基础设施 → Git 备份」为各仓库生成独立凭据和接入说明。全站可选 GitHub Actions 或本机 Git 推送，默认使用 Actions 并校验 GitHub OIDC 身份。切换来源会立即作废全部推送凭据，请为各仓库重新生成。
- **单文件归档**　服务器暂存仓库，按计划把每个有改动的仓库打包成一个 `.bundle` 文件，上传到 S3 兼容对象存储。支持手动备份、失败重试和恢复指引。定时上传默认关闭。单次推送上限为 512 MiB，Git LFS 文件和子模块仓库需另行备份。详见[接入与恢复指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.17/docs/git-backup.md)。
- **ACME 证书签发**　修复证书请求中多余的默认通用名导致申请域名与订单不一致的问题。后台现在会记录脱敏的签发阶段和排查建议。已有有效证书可继续使用，无需重新签发。

## 升级注意

- **升级前检查 `git.<根域>`**　此子域由 Git 备份独占。若已用于静态站点、反向代理或重定向，请先迁移原服务。启用推送时配置 DNS 和覆盖该子域的证书，按[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.17/docs/deploy-guide.md#git-host)验证 HTTPS 和 `/healthz`。
- Git 暂存仓库、凭据摘要及上传计划存放在一体化卷的 `/data/git-backups` 或分容器的 `git_backups_data` 卷，需独立于站点 WebDAV 备份保存。迁机时保留原 `FERNET_KEY`。裸机部署使用此功能需安装 Git。
- 从 v1.3.16 升级无需改动数据库结构，继续使用基线 `b92688773307`。尚未达到该基线的旧数据库请先通过 v1.3.9 完成迁移，详见[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.17/docs/database.md)。
- 升级前备份数据库、配置、密钥和持久化文件。保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试和文件上传。升级后刷新已打开的网页。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
