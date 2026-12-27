## v1.3.19 · 性能优化与安全加固

- **首页与后台**　首页轮播只预取下一张图片，开启减少动态效果时仅加载当前图片。服务器监控和通知栏合并同时发起的采样请求。切到其他浏览器标签页时，监控和实时日志暂停轮询。搜索日志时复用已解析的记录。
- **登录与会话**　密码登录在数据库事务外校验密码，发放凭据前复核账号、密码和封禁状态。每个网关进程最多同时执行 4 个密码计算任务，繁忙时返回 HTTP 429，不累计为密码错误。退出登录后立即清空监控和通知缓存，防止旧请求回填数据。网站 API 默认禁止缓存响应。
- **流量与日志**　热门路径按路由模板统计。内置 Nginx 访问日志不再记录查询串、来源页、用户名或原始转发头，并遮盖考试、快传、粘贴和短链标识。日志预览按需从文件末尾分块读取，拒绝符号链接和多硬链接文件。
- **文件与 Git 备份**　文件下载限制在打开时核验的长度内。Git 归档在打包时同步计算上传摘要，省去一次完整预读。接收推送时若连续 120 秒没有新数据，网关将中止接收并清理临时文件。详见[Git 备份指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.19/docs/git-backup.md)。

## 升级注意

- 从 v1.3.18 升级无需变更数据库结构，继续使用基线 `b92688773307`。升级前备份数据库、配置、密钥及持久化文件，包括 Git 暂存目录。保留原部署目录、环境文件、Compose 项目名和数据卷。分容器部署需同步升级 Web 和 API。容器重建会短暂中断访问和终端连接，请避开正在进行的考试、推送和文件上传。
- **外层反向代理需单独配置日志脱敏**。自建 OpenResty 可使用部署包中的 [qingci-access-log.conf](https://github.com/luoqingciya/qingci-web/blob/v1.3.19/deploy/openresty/qingci-access-log.conf)。历史文件不会被重写，错误日志和下载原件仍可能包含敏感信息。详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.19/docs/deploy-guide.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
