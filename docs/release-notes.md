## v1.3.2 · HTTPS、Passkey、WebDAV 恢复与后台布局

- 一体化向导可导入 ZIP 或 PEM 证书。已安装的站点可在原目录使用新版工具包中的 `bash allinone-manage.sh https /root/certs/admin.zip`。导入后验证实际 HTTPS 响应。安装摘要不显示引导口令，请在服务器的环境文件中查看 `SETUP_TOKEN`。
- 修复保存 Nginx 配置后 Passkey 登录、添加设备返回 500 的问题。保留原后台 RP ID 和来源主机，无需清空设备。
- WebDAV 覆盖前会验证 TOTP 等加密凭据。缺少旧密钥时，同一站点且管理员 ID 一致可选择「保留本站账号与凭据」，恢复其余业务表。已经损坏的 TOTP 不会被自动重置，请使用 Passkey 或恢复码登录后重新绑定。
- 证书列表和详情完整显示所有域名，支持按任一域名搜索。常用操作和次要设置分组展示，调整仪表盘、导航与备份页在桌面和手机上的间距。
- 无新增数据库迁移。升级前独立备份配置、密钥与数据卷，使用同一部署目录和 Compose 项目名。操作步骤见包内 `docs/deploy-guide.md` 和 `docs/backup-restore.md`。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

在专用部署目录校验下载文件，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级使用原部署目录，把 `init` 替换为 `upgrade`。详细操作见包内 `docs/deploy-guide.md`。
