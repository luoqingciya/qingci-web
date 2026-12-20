# 备份与恢复

站点支持后台 WebDAV 备份、1Panel 计划任务与 `deploy.sh` 自动备份。部署与日常运维流程见 [`deploy-guide.md`](deploy-guide.md)。

## 后台 WebDAV 恢复

1. 先暂停业务写入，保留一份当前数据库和上传目录的独立副本。若迁移到新服务器，先保存 WebDAV 配置并同步远端记录。
2. 在备份历史里选择目标节点，核对恢复链、业务表数量和预计增删的文件数。预览读取本地清单和当前上传目录，远端归档在正式恢复时下载校验。
3. 选择恢复范围。只包含数据库的节点不能恢复文件。包含空文件快照的节点若勾选上传目录，会移除该目录中的普通文件。数据库恢复保留 WebDAV 配置、备份历史、迁移版本和目标清单中没有的新增表。旧版本已移除的表会跳过。
4. 确认后，服务端核对远端清单和所选数据的 SHA-256，再写入数据库和文件。请预留归档及解压临时空间。数据库事务和文件同步独立执行，若文件写入失败，数据库可能已经提交。此时保持暂停写入，核对日志与文件权限后单独重试文件恢复。
5. 核对账号、业务数据和附件，按需重建搜索索引后再恢复业务写入。

## 一、备份策略

| 对象 | 频率 | 保留份数 | 存放位置 |
| --- | --- | --- | --- |
| MySQL（`qingci_web`） | 每日 03:00 + 每次 `deploy.sh` | 14 份 | `/www/backup/mysql/` 与 `/opt/qingci-web/.backups/` |
| 上传文件 `backend/uploads/` | 每周一次 | 4 份 | `/www/backup/uploads/`（或 1Panel 本地备份目录） |
| 站点与反代配置 | 随 MySQL 备份 | 14 份 | 同上 |
| Meilisearch 索引 | 不备份 | — | 可从 MySQL 全量重建 |
| `backend/.env` | **单独离线保管** | — | 含核心密钥，不随常规备份流转 |

> `uploads/` 与 `.env` 不属于发布包，每次全量升级须先迁移到新目录（见 [`deploy-guide.md`](deploy-guide.md) 第 15 步）。`deploy.sh` 在每次全量升级时会自动导出 `.sql` 到 `.backups/`（目录权限 `700`、文件 `600`，自动保留最近 14 份，并通过 `MYSQL_PWD` 传密与校验 `Dump completed` 标记）；若 `.env` 配有 `BACKUP_REMOTE`（rclone 远端），还会同步推送异地。

## 二、手工备份命令

```bash
# MySQL 一致性快照（不锁表）
mysqldump -h 127.0.0.1 -u root -p \
  --single-transaction --routines --triggers --default-character-set=utf8mb4 \
  qingci_web > /www/backup/mysql/qingci_web_$(date +%Y%m%d_%H%M%S).sql

# 上传目录（含 30 天保留期内的考试抓拍属预期行为）
tar -czf /www/backup/uploads/uploads_$(date +%Y%m%d).tar.gz \
  -C /opt/qingci-web/backend uploads
```

## 三、恢复流程

### 1. 恢复数据库

```bash
docker stop qingci-web
mysql -h 127.0.0.1 -u root -p -e "
  DROP DATABASE IF EXISTS qingci_web;
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
mysql -h 127.0.0.1 -u root -p qingci_web < /www/backup/mysql/qingci_web_YYYYMMDD_HHMMSS.sql
docker start qingci-web
docker exec qingci-web alembic current        # 若备份来自旧版本，按需补跑 alembic upgrade head
```

### 2. 恢复上传文件

```bash
docker stop qingci-web
tar -xzf /www/backup/uploads/uploads_YYYYMMDD.tar.gz -C /opt/qingci-web/backend
docker start qingci-web
```

### 3. 重建搜索索引（若启用 Meilisearch）

```bash
docker exec qingci-web python -m app.cli rebuild-search
```

## 四、恢复验证口径与实测经验

- **禁用 `information_schema.table_rows` 验收**：InnoDB 统计估算值在刚导入后可能显示 `0`，须使用 `SELECT COUNT(*)` 逐表比对。
- **校验备份文件完整性**：`mysqldump` 失败也可能留下残缺文件，须确认文件末尾包含 `Dump completed` 标记（`deploy.sh` 已内置此校验）。

## 五、恢复后自检

| 检查项 | 方式 |
| --- | --- |
| 服务与库连通 | `GET /api/health` 返回 `code: 0`；`GET /api/health/db` 返回 `database: up` |
| 迁移版本 | `docker exec qingci-web alembic current` 与代码 `head` 一致 |
| 后台与内容 | `admin.<域名>` Passkey/密码可登录；抽查文章封面图及 `/exam/{token}` 可打开 |

## 六、整目录回滚

版本升级失败需回退代码或迁移时，直接按 [`deploy-guide.md`](deploy-guide.md) 第 16 步切换 `/opt/qingci-web-prev` 目录并重启容器。
