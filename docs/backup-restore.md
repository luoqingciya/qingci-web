# 备份与恢复

站点支持后台 WebDAV 备份、1Panel 计划任务与 `deploy.sh` 自动备份。部署与日常运维流程见 [`deploy-guide.md`](deploy-guide.md)。

## 后台 WebDAV 恢复

1. 先暂停业务写入，保留一份当前数据库和上传目录的独立副本。若迁移到新服务器，先保存 WebDAV 配置并同步远端记录。
2. 在备份历史里选择目标节点，核对恢复链、业务表数量和预计增删的文件数。预览读取本地清单和当前上传目录，远端归档在正式恢复时下载校验。
3. 选择恢复范围。只包含数据库的节点不能恢复文件。包含空文件快照的节点若勾选上传目录，会移除该目录中的普通文件。数据库恢复保留 WebDAV 配置、备份历史、迁移版本和目标清单中没有的新增表。旧版本已移除的表会跳过。
4. 确认后，服务端核对远端清单和所选数据的 SHA-256，再写入数据库和文件。请预留归档及解压临时空间。数据库事务和文件同步独立执行，若文件写入失败，数据库可能已经提交。此时保持暂停写入，核对日志与文件权限后单独重试文件恢复。
5. 核对账号、业务数据和附件，按需重建搜索索引后再恢复业务写入。

## 一、先明确备份范围

| 内容 | 一体化 | 分容器 |
| --- | --- | --- |
| 数据库 | `/data/mysql` 中的内置 MySQL，使用逻辑快照或停机整卷备份 | `mysql_data` 或外部数据库的备份 |
| 账号与加密密钥 | `.env.allinone` 和卷内 `/data/secrets.env`，包括 FERNET_KEY、数据库凭证与内嵌搜索密钥 | `.env`、外部网络配置与额外密钥 |
| 业务文件 | `/data/uploads`、`/data/sites`、`/data/drops`、`/data/certs` | `uploads_data`、`certs_data` 和自定义挂载的业务目录 |
| 搜索 | `/data/meili` | `meili_data` 或外部实例。可从 MySQL 重建 |

密钥、备份与快照均应限制权限并保存在独立介质。缺失加密密钥会影响 TOTP 等加密数据。镜像、Release 附件与 WebDAV 备份的覆盖范围不同，不能用镜像替代业务备份。

## 二、一体化备份

在原部署目录执行。管理脚本将 MySQL 一致性快照写到 `/data/pre-upgrade-backups`，检查 gzip 后保留最近 5 份。该快照与数据同卷，另行复制到独立目录。示例假定使用默认配置文件名。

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
docker compose exec -T api tar -C /app -czf - uploads certs > uploads-certs.tar.gz
tar -tzf uploads-certs.tar.gz >/dev/null
```

恢复前先暂停写入，保留当前副本，确认目标为隔离的恢复库。将 SQL 导入空库后，以原权限恢复对应文件，核对 `.env` 中的数据库连接和密钥。使用原版本启动，再沿迁移链升级。恢复不兼容的数据时，应用、配置、数据库和文件要整体回退。

## 四、恢复核验

1. 等待容器健康，检查 `/api/health/db`。分容器使用 `docker compose exec api alembic current`，一体化可核对启动迁移日志和数据库 `alembic_version` 表。
2. 核对关键表 `COUNT(*)`、后台登录、文章及历史版本、动态图片、考试与证书。InnoDB 估算行数不适合验收。
3. 启用了搜索时，在后台重建索引，或一体化使用 `bash allinone-manage.sh reindex`，分容器使用 `docker compose exec -T api python -m app.cli rebuild-search`。用一篇已发布文章的标题确认命中，用草稿确认不会公开。
4. 确认业务无误后再切换流量。升级与回退流程见[部署指南第五节](deploy-guide.md)。
