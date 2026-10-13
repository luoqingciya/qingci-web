# 备份与恢复

对应 `docs/plan.md` 3.7 节。备份全部由 1Panel 计划任务承担，不在应用内实现。
部署方式见 [`docs/deploy-guide.md`](deploy-guide.md)（发布包上传，非 git 拉取）。

## 一、备份策略

| 对象 | 频率 | 保留份数 | 存放位置 |
|---|---|---|---|
| MySQL（`qingci_web`） | 每日 03:00 | 14 份 | `/www/backup/mysql/` |
| 上传文件 `backend/uploads/` | 每周一次 | 4 份 | 本地备份目录 |
| 站点配置（OpenResty 站点 / 反代配置） | 随 MySQL 备份 | 14 份 | 同上 |
| Meilisearch 索引 | **不备份** | — | 可从 MySQL 全量重建 |
| `backend/.env` | **单独离线保管** | — | 不随常规备份流转（含密钥） |

备份失败会导致数据不可恢复，务必确认 1Panel 计划任务执行记录为成功。

> `uploads/` **不在发布包里**（发布包刻意排除用户数据）。每次升级都要把
> 旧目录的 `backend/uploads/` 迁到新目录，否则用户上传的图片会全部 404。
> 见 `docs/deploy-guide.md` 5.4。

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
# 1. 停容器，避免写入
docker stop qingci-web

# 2. 恢复
mysql -h 127.0.0.1 -u root -p -e "DROP DATABASE IF EXISTS qingci_web;
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
mysql -h 127.0.0.1 -u root -p qingci_web < /www/backup/mysql/qingci_web_YYYYMMDD_HHMMSS.sql

# 3. 校验迁移版本与应用期望一致
docker exec qingci-web alembic current

# 4. 启动
docker start qingci-web
```

若备份来自更早的版本，先把容器起起来，再执行
`docker exec qingci-web alembic upgrade head` 补齐结构变更。

### 4.2 恢复上传文件

```bash
docker stop qingci-web
tar -xzf /www/backup/uploads/uploads_YYYYMMDD.tar.gz -C /www/wwwroot/qingci-web/backend
docker start qingci-web
```

### 4.3 重建搜索索引

Meilisearch 不备份，恢复数据库后全量重建（P8 已实现）：

```bash
curl -X POST -H "Cookie: qingci_session=<管理员会话>"   https://admin.example.com/api/search/rebuild
```

接口同步执行并返回各索引的文档数，能直接看出这次到底成功没有。
也可以等每日凌晨的兜底全量重建任务。

### 4.4 恢复演练的实测结论

本项目的恢复流程已在本机真实演练过一遍（`mysqldump` → 恢复到临时库 → 逐表比对 → 删库），
有两条经验值得记住：

- **不要用 `information_schema.table_rows` 校验恢复结果**。它是 InnoDB 的**估算值**，
  刚恢复完的表会显示 0（统计信息还没更新），看起来像「数据丢了」。
  本次演练中 `sessions` / `site_config` / `users` 三张表就出现了这种假差异，
  而 `SELECT COUNT(*)` 逐表比对**完全一致**。
- **校验备份文件本身是否完整**。`mysqldump` 失败时也会留下半截文件，
  只看「文件存在」会误判。可靠判据是文件里有没有 `Dump completed` 标记
  （`deploy.sh` 的自动备份就是这么校验的）。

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

## 七、整目录回滚（发版出问题时）

本项目采用「发布包 = 一个目录」的不可变部署，因此**代码回滚是换目录**，
比 `git checkout` 更快也更彻底：

```bash
cd /www/wwwroot
docker stop qingci-web
mv qingci-web qingci-web-broken
mv qingci-web-prev qingci-web          # 上一版目录原样留着
docker start qingci-web                # 容器启动命令会自动装依赖 / 迁移 / 起服务
```

容器挂载的项目目录是宿主路径 `/www/wwwroot/qingci-web/backend`，换目录后
同一个容器就能跑新代码，**不需要重建容器**。

只有本次涉及数据库结构变更时，才需要额外做 `docker exec qingci-web alembic
downgrade -1` 或恢复备份。详见 `docs/deploy-guide.md` 第八节。
