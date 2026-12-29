## v1.3.21 · 文章留言、浏览统计与安全修复

- **文章留言**　访客填写昵称和邮箱后可在公开文章下留言。邮箱加密保存，公开列表只显示审核通过的留言。后台「门户与内容 → 留言审核」支持通过、拒绝、撤下、删除和设置过滤词。内置链接过滤、重复提交去重与按 IP 限频。
- **浏览统计**　后台「概览 → 浏览统计」可查看近 7 天或 30 天的浏览量、每日独立 IP、页面分布及热门文章。按北京时间汇总，统计表不保存原始 IP、网址或搜索词，升级后开始累计。
- **站点设置**　备案信息和图标上传复用表单，隐藏已停用的配置并保留原值。首页显示模块依赖提示，恢复原值的字段自动退出待保存列表。
- **安全修复**　升级前端构建、网络请求、内容清理及 Rust 数据库、表格、压缩归档和 SSH 等依赖，增加分页边界检查。

## 升级注意

- 从 v1.3.20 升级时，默认启动迁移将数据库从 `b92688773307` 升至 `qc_20261228_01`，新增留言和浏览统计表。手动关闭迁移的部署需先执行 `qingci-gateway migrate`。分容器部署需同步升级 Web 和 API。
- 升级前请备份数据库、配置、密钥和持久化文件，保留原部署目录、项目名与数据卷。容器重建期间会短暂中断访问。**迁移完成后若回退至 v1.3.20，还需恢复升级前的数据库，单独回退镜像无法启动旧版。**
- 留言和邮箱密文随 WebDAV 数据库备份保存。请保管原 `FERNET_KEY`，并在空库恢复不含留言表的旧备份。每日浏览统计仅保存在本地，详见[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.21/docs/backup-restore.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
