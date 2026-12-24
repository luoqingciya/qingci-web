## v1.3.3 · 托管域名、终端与登录保护

- 一体化 Nginx 将托管和反代域名交给各自的 HTTPS 站点。多域名证书的其他名称继续可用，同名配置不再重复生成。
- 终端改为直连，保留书签、标签、SFTP 和主机指纹校验。旧中转书签需核对地址后更新。偏好设置和书签选项按需展开。
- 运维页分组显示告警规则、阈值、通知通道和记录。同步调整安全、服务器状态和静态托管页面。
- 登录设备区分登录 IP 与当前 IP。内置 Nginx 默认忽略未经信任的来源头。使用外部反代的站点请配置 `TRUSTED_PROXY_CIDRS`。双栈直连可启用 `QINGCI_IPV6=true`，已有网络请按部署手册重建。
- 新增按 IP 临时限制密码登录。同一 IP 在 10 分钟内累计输错密码、动态码或恢复码 5 次，暂停 15 分钟。仍可使用 Passkey。此限制与手动黑名单、账号锁定和入口限流独立。
- 升级会自动执行 Alembic 迁移 `a81577662206`，仅增加临时计数表。升级前备份数据卷、配置、密钥与数据库。沿用原部署目录和项目名。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

在专用部署目录校验下载文件，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级使用原部署目录，把 `init` 替换为 `upgrade`。详细操作见包内 `docs/deploy-guide.md`。
