# 备份与恢复

对应 `docs/plan.md` 3.7 节。备份全部由 1Panel 计划任务承担，不在应用内实现。

## 一、备份策略

| 对象 | 频率 | 保留份数 | 存放位置 |
|---|---|---|---|
| MySQL（`qingci_web`） | 每日 03:00 | 14 份 | `/www/backup/mysql/` |
| 上传文件 `backend/uploads/` | 每周一次 | 4 份 | 本地备份目录 |
| 站点配置（OpenResty 站点 / 反代配置） | 随 MySQL 备份 | 14 份 | 同上 |
| Meilisearch 索引 | **不备份** | — | 可从 MySQL 全量重建 |

备份失败会导致数据不可恢复，务必确认 1Panel 计划任务执行记录为成功。

## 二、MySQL 备份

1Panel「计划任务」→ 新建「备份数据库」任务：

- 数据库：`qingci_web`
- 执行周期：每天 03:00
- 保留份数：14

或手工执行：

```bash
mysqldump -h 127.0.0.1 -u root -p \
  --single-transaction --routines --triggers --default-character-set=utf8mb4 \
  qingci_web > /www/backup/mysql/qingci_web_$(date +%Y%m%d_%H%M%S).sql
```

`--single-transaction` 保证 InnoDB 表一致性快照，不锁表。

## 三、上传文件备份

```bash
tar -czf /www/backup/uploads/uploads_$(date +%Y%m%d).tar.gz \
  -C /www/wwwroot/qingci-web/backend uploads
```

保留 4 份。注意 `uploads/` 含考试抓拍图片，按规划书 3.4 节抓拍本身保留 30 天，
备份中可能包含已过期的抓拍，属预期行为。

## 四、恢复流程

### 4.1 恢复数据库

```bash
# 1. 停后端，避免写入
cd /www/wwwroot/qingci-web/backend && ./manager.sh stop

# 2. 恢复
mysql -h 127.0.0.1 -u root -p -e "DROP DATABASE IF EXISTS qingci_web;
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
mysql -h 127.0.0.1 -u root -p qingci_web < /www/backup/mysql/qingci_web_YYYYMMDD_HHMMSS.sql

# 3. 校验迁移版本与应用期望一致
.venv/Scripts/python.exe -m alembic current

# 4. 启动
./manager.sh start
```

若备份来自更早的版本，先执行 `alembic upgrade head` 补齐结构变更。

### 4.2 恢复上传文件

```bash
cd /www/wwwroot/qingci-web/backend
./manager.sh stop
tar -xzf /www/backup/uploads/uploads_YYYYMMDD.tar.gz -C /www/wwwroot/qingci-web/backend
./manager.sh start
```

### 4.3 重建搜索索引

Meilisearch 不备份，恢复数据库后全量重建：

```bash
# P8 阶段提供：POST /api/search/rebuild（需登录）
curl -X POST -H "Cookie: qingci_session=<...>" https://admin.example.com/api/search/rebuild
```

或等待每日凌晨的兜底全量重建任务。

## 五、恢复后自检

| 检查项 | 方式 |
|---|---|
| 服务存活 | `GET /api/health` 返回 `code: 0` |
| 数据库连通 | `GET /api/health/db` 返回 `database: up` |
| 迁移版本 | `alembic current` 与代码期望一致 |
| 后台可登录 | 访问 `admin.example.com`，用 Passkey 登录 |
| 图片可访问 | 抽查一条博客文章的封面图 URL |
| 考试分享链接 | 抽查一场考试的 `/exam/{token}` 页面可打开 |

## 六、未纳入备份的数据

- `logs/`：应用日志，仅排障用，不备份
- Meilisearch 索引：可重建，不备份
- `.env`：含密钥，**单独离线保管**，不随常规备份流转
