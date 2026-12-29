# 备份与恢复

站点支持后台 WebDAV 备份和独立数据库快照。部署与日常运维流程见 [`deploy-guide.md`](deploy-guide.md)。

## 后台 WebDAV 恢复

[增量备份与恢复检查](incremental-backup.md)说明了无变更跳过上传、断链时重建基线和密钥可读性检查。默认保留最近 14 个恢复点及其依赖。

**换机时先保存旧站的密钥灾备包。** 在旧后台「备份」导出 `qingci-recovery-keys-*.json` 并离线保存。WebDAV 归档里只有 TOTP 等凭据的密文，不含 `FERNET_KEY`。全新实例应在首次启动、配置 WebDAV 和导入证书前准备好原密钥。一体化使用卷内 `/data/secrets.env`，分容器使用 `.env`。已有业务的实例请先独立备份新旧两套密钥，直接替换可能导致当前证书、WebDAV 密码等无法解密。

1. 先暂停业务写入，保留一份当前数据库和上传目录的独立副本。若迁移到新服务器，先保存 WebDAV 配置并同步远端记录。
2. 在备份历史里选择目标节点，核对恢复链、业务表数量和预计增删的文件数。预览读取本地清单和当前上传目录，点击「校验」或正式恢复时会下载远端归档并校验。
3. 选择恢复范围。只包含数据库的节点不能恢复文件。包含空文件快照的节点若勾选上传目录，会移除该目录中的普通文件。数据库恢复保留 WebDAV 配置、备份历史、迁移版本和目标清单中没有的新增表。旧版本已移除的表会跳过。
4. 确认后，服务端核对远端清单和所选数据的 SHA-256，再写入数据库和文件。请预留归档及解压临时空间。数据库事务和文件同步独立执行，若文件写入失败，数据库可能已经提交。此时保持暂停写入，核对日志与文件权限后单独重试文件恢复。
5. 核对账号、业务数据和附件，按需重建搜索索引后再恢复业务写入。

若提示「发现上次未清理的恢复目录」，请暂停上传和自动备份，完整保存数据库和上传目录（包括 `.qc-restore-*`），核对上次恢复记录与文件清单。暂存目录可能仍含旧文件或待恢复文件，请勿直接删除。确认副本完整后，将暂存目录移至上传根目录之外的私有位置，再从已校验的同一恢复点恢复数据库和文件，验证后再恢复写入。

### 留言与浏览统计

WebDAV 数据库备份包含留言、审核状态和邮箱密文。请妥善保管备份、原 `FERNET_KEY` 和 `SECRET_KEY`。缺少旧密钥时，原留言邮箱无法显示。选择保留本站凭据时，过滤词也沿用本站设置。旧备份如果包含文章却没有留言表，请在无留言的隔离库恢复，避免同一文章 ID 对应不同内容。已有留言的站点会拒绝这种覆盖。

`page_visits` 只在本地滚动保留近 30 天，不随 WebDAV 迁移。整库 MySQL 快照仍包含此表。

### 丢失旧密钥时恢复业务数据

从 v1.3.2 起，可在恢复预览中勾选「保留本站账号与凭据」。仅用于同一站点、源和目标唯一管理员 ID 相同的情况。先在目标站完成管理员初始化、绑定安全登录方式并确认能正常登录。核对预览中实际覆盖的表数与保留清单，再确认恢复。

- 保留本站账号、密码、Passkey、TOTP、恢复码、会话和验证记录。证书、DNS、ACME、SSH 主机、告警配置和运行设置也保留本站数据，跳过证书重新落盘。
- 文章等其余业务表按备份覆盖。上传目录仍由单独的勾选项控制。此选项不会解密旧凭据，也不会修复已经损坏的绑定。旧站专有的凭据需要自己重新配置。
- 若账号 ID 不同或备份中没有唯一账号，系统停止此次保留式恢复。仅恢复上传文件无需校验账号。

### 恢复后出现「TOTP 密钥无法解密」

旧版本可能在密钥不匹配时覆盖验证器绑定。本版默认在写入前检查全量或增量恢复链最终选中的 TOTP、SSH、证书、DNS、ACME、告警及运行设置中的加密凭据。校验失败时，数据库和上传文件都不会被覆盖。可选择保留本站账号与凭据或单独恢复上传文件。

- **有旧站密钥**时，先保留原绑定。请在隔离环境验证旧密钥是否匹配，已有新旧两组凭据时只迁移旧密钥加密的记录。不要将密钥发到聊天或工单。
- **无法取得旧密钥**时，使用已注册的 Passkey 登录，或通过密码后选择「使用恢复码」，输入备份对应的未用恢复码。在「账号安全 → 两步验证」选择「解绑 TOTP」，使用当前密码复核，再立即扫码绑定并保存新恢复码。解绑会作废原恢复码。保留当前会话，在另一浏览器验证新动态码可登录后再退出。
- 重新绑定只修复 TOTP。若 SSH、DNS 等凭据也由旧密钥加密，需分别核对并重新配置。完成后导出新密钥灾备包并执行一次全量备份。

## 一、先明确备份范围

| 内容 | 一体化 | 分容器 |
| --- | --- | --- |
| 数据库 | `/data/mysql` 中的内置 MySQL，使用逻辑快照或停机整卷备份 | `mysql_data` 或外部数据库的备份 |
| 账号与加密密钥 | `.env.allinone` 和卷内 `/data/secrets.env`，包括 FERNET_KEY、数据库凭证与内嵌搜索密钥 | `.env`、外部网络配置与额外密钥 |
| 业务文件 | `/data/uploads`、`/data/sites`、`/data/drops`、`/data/certs` | `uploads_data`、`certs_data`、`sites_data`、`drops_data` 和自定义挂载的业务目录 |
| [Git 暂存仓库、授权和上传计划](git-backup.md) | `/data/git-backups` | `git_backups_data` 卷，挂载至 `/app/git-backups` |
| 搜索 | `/data/meili` | `meili_data` 或外部实例。可从 MySQL 重建 |

Git 备份的私有目录独立于站点 WebDAV 和数据库快照。迁移时先暂停写入，停机复制整个目录，保留目录权限及原 `FERNET_KEY`。恢复旧卷后重新生成各仓库推送凭据。只恢复代码时直接从存储桶下载对应的 [Git bundle](git-backup.md#从单个文件恢复)。

文件浏览功能额外挂载的宿主机目录不在 WebDAV 备份或站点快照范围内。请在对应宿主机单独备份。

密钥、备份与快照均应限制权限并保存在独立介质。缺失加密密钥会影响 TOTP 等加密数据。镜像、Release 附件与 WebDAV 备份的覆盖范围不同，不能用镜像替代业务备份。

### 升级快照

[一键升级](deploy-guide.md#五升级和回退)将快照写入宿主机部署目录的 `.backups/allinone/` 或 `.backups/compose/`。每份快照独占一个含实际版本的目录，手动备份和恢复前安全快照使用 `manual-` 前缀，执行 `./qingci.sh verify` 核验全部本机快照。`./qingci.sh list` 可查快照 ID，使用 `./qingci.sh drill <快照ID>` 进行[隔离演练](deploy-guide.md#五升级和回退)。快照含密钥，请限制访问，并将需要长期保存的副本转移到独立介质。

| 文件 | 内容 |
| --- | --- |
| `version`、`volume`、`images` | 运行版本、业务卷标识和应用镜像 ID |
| `config.tar.gz` | 快照时的环境文件和 Compose 文件。解开新版工具包可能已覆盖旧编排，请另存旧版工具包和自定义配置 |
| `mysql.sql.gz` | 一体化或分容器内置 MySQL 的逻辑备份。外部数据库按服务商的备份方案恢复 |
| `volume-files.tar.gz` | 上传文件、证书、静态站点、中转文件、Git 目录等，一体化还包含 `secrets.env`。解压路径相对于一体化的 `/data` 或分容器 API 的 `/app` |

文件归档和数据库导出分步完成。需要严格一致的恢复点时先暂停写入。自动轮换仅适用于升级快照和可核实归属的旧升级备份，不影响手动备份和 WebDAV 归档。

## 二、一体化备份

在原部署目录执行。手动 `backup` 命令将 MySQL 一致性快照写到 `/data/pre-upgrade-backups`，检查 gzip 后保留最近 5 份。该快照与数据同卷，另行复制到独立目录。示例假定使用默认配置文件名。

```bash
set -eu
umask 077
bash allinone-manage.sh backup
cid=$(docker compose --env-file .env.allinone -f docker-compose.allinone.yml ps -q qingci)
target="backup-$(date +%Y%m%d-%H%M%S)"
mkdir "$target"
cp .env.allinone "$target/"
docker cp "$cid:/data/secrets.env" "$target/secrets.env"
docker cp "$cid:/data/pre-upgrade-backups" "$target/mysql"
gzip -t "$target"/mysql/*.sql.gz
```

另行暂停写入并备份上传、托管、文件中转和证书目录。若要求整卷恢复，应停止容器后保存完整卷快照，避免直接打包运行中的 MySQL 数据文件。恢复时先在隔离环境挂载卷副本和匹配的应用版本，核对原密钥和卷权限。

## 三、分容器备份与恢复

仅启用内嵌 `db` profile 时使用以下示例。外部数据库沿用数据库服务的快照与恢复工具。

```bash
set -eu
umask 077
docker compose exec -T mysql sh -ec 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysqldump -uroot --single-transaction --routines --triggers --no-tablespaces "$MYSQL_DATABASE"' > database.sql
grep -q "Dump completed" database.sql
docker compose exec -T api tar -C /app -czf - uploads certs sites drops > site-files.tar.gz
tar -tzf site-files.tar.gz >/dev/null
```

恢复前先暂停写入，保留当前副本，确认目标为隔离的恢复库。将 SQL 导入空库后，以原权限恢复对应文件，核对 `.env` 中的数据库连接和密钥。使用原版本启动。早期数据库须先通过 v1.3.9 升级至 `b92688773307`，再由 Rust 网关接管，详见[数据库说明](database.md)。恢复不兼容的数据时，应用、配置、数据库和文件要整体回退。

## 四、恢复核验

1. 等待容器健康，检查 `/api/v1/health/db`。分容器使用 `docker compose exec -T api qingci-gateway check-db`，一体化可核对启动迁移日志和数据库 `alembic_version` 表。
2. 核对关键表 `COUNT(*)`、后台登录、文章及历史版本、动态图片、考试与证书。InnoDB 估算行数不适合验收。
3. 启用了搜索时，在后台重建索引，或一体化使用 `bash allinone-manage.sh reindex`，分容器使用 `docker compose exec -T api qingci-gateway rebuild-search`。用一篇已发布文章的标题确认命中，用草稿确认不会公开。
4. 确认业务无误后再切换流量。升级与回退流程见[部署指南第五节](deploy-guide.md)。
