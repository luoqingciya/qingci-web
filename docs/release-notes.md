## v1.3.9 · 域名与路径重定向、首页挂件

- 在「服务托管 → 重定向」管理整域名和指定路径的 301、302 跳转。精确路径优先，暂停后回到整域名规则。目标地址按填写内容跳转，不自动附加来源路径和查询参数。
- 拦截重复启用、循环跳转和覆盖后台核心入口的规则。一体化部署会检查配置并热重载 Nginx，应用失败时回滚。建议先用 302 验证目标，再决定是否改为 301。
- 首页新增时钟、每日一言和随机文章。在「站点设置 → 首页与页脚」可分别开关，旧站升级后默认开启。访客可以收起挂件，浏览器会记住选择。没有公开文章或文章模块关闭时，自动隐藏随机文章。

## 升级注意

从 v1.3.8 升级无需修改数据库结构，迁移版本仍为 `b92688773307`。升级前备份数据库、密钥、配置和持久化文件，保留原部署目录、Compose 项目名和数据卷。重建一体化容器会短暂中断访问及终端连接。

来源域名需要解析到当前服务器，使用 HTTPS 时还需要有效证书。分容器部署请同步更新 Web 和 API 镜像。分容器或自建反向代理需自行接入规则文件和重载命令，详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.9/docs/deploy-guide.md#redirect-rules)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
