## v1.3.18 · Git 定时备份去重与网站 API 版本化

- **Git 备份**　按仓库比较分支、标签与上次成功备份的状态。重复推送、周期内变更后又恢复原状都会跳过打包和上传。有变更时，每个周期上传一个最新的 `.bundle`。失败后保留待备份状态，上传期间的新推送会进入下一轮。首次备份和切换存储目标会建立一份快照，手动「立即备份」仍可强制上传。详见[备份与恢复指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.18/docs/git-backup.md)。
- **网站 API**　统一使用 `/api/v1/`，覆盖登录、文件上传下载、考试监考、导出、终端 WebSocket 及后台管理。旧接口和未知版本返回 404。Git 子域的推送及 Actions 地址、公开文件、短链接和托管站点地址保持不变。

## 升级注意

- **先更新部署模板和代理规则**。使用同版本部署包中的 Compose 文件，让健康检查继承镜像内置命令。分容器需同步升级 Web 和 API。自建反代、脚本和监控请更新接口前缀，重点核对 `/api/v1/health/db`、`/api/v1/gateway/auth/verify` 和 `/api/v1/shell/ws`，详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.18/docs/deploy-guide.md)。升级后刷新已打开的网页。
- 从 v1.3.17 升级无需变更数据库结构，继续使用基线 `b92688773307`。升级前备份数据库、配置、密钥及持久化文件，包括 Git 暂存目录。保留原部署目录、环境文件、Compose 项目名和数据卷。容器重建会短暂中断访问和终端连接，请避开正在进行的考试、推送和文件上传。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
