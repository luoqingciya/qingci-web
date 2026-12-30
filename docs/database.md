# 数据库设计说明

当前建表基线见 [`schema.sql`](../backend/gateway/src/schema.sql)，版本判定和初始化逻辑见 [`schema.rs`](../backend/gateway/src/schema.rs)。Rust 网关使用 SQLx 连接 MySQL 8.4。

## 一、基本约定与命名规范

| 项目 | 约定 |
| --- | --- |
| 字符集 / 排序规则 | `utf8mb4` / `utf8mb4_0900_ai_ci` |
| 时间字段 | `DATETIME`，统一存 **UTC** |
| 主键 / 外键 | `BIGINT` 自增主键；考试模块级联外键统一声明 `ON DELETE CASCADE` |
| 软删除 / 数值 / JSON | `deleted_at DATETIME NULL`（仅 `exams`）；分数用 `DECIMAL`；结构化扩展用原生 `JSON` |

沿用历史表的约束命名习惯。

```text
ix_<列标签>                    uq_<表名>_<列名>
ck_<表名>_<约束名>              fk_<表名>_<列名>_<被引用表>
pk_<表名>
```

---

## 二、版本与迁移记录

以下列出旧版升级记录。当前服务直接使用基线建库，不再逐条执行历史迁移。

| 序号 | Revision | 说明 |
| --- | --- | --- |
| 1 | `30fb9f540a47` | 认证基础表：`users`、`passkey_credentials`、`totp_secrets`、`recovery_codes`、`sessions` |
| 2 | `8fe14597d0f1` | `site_config` 单行表与默认记录（`id=1`） |
| 3 | `ad9e4d9eae00` | 博客：`posts`、`categories`、`tags`、`post_tags` |
| 4 | `2d22113748ca` | 生活分享：`shares` |
| 5 | `e40a0195a0fc` | 工作台：`todos`、`notes` |
| 6 | `60fbb64a6173` | 题库：`exams`、`exam_questions` |
| 7 | `0da43d54a25a` | 答卷：`exam_participants`、`exam_submissions`、`exam_answers` |
| 8 | `05e210eb39fb` | 监考与统计：`exam_client_info`、`proctor_events`、`proctor_snapshots`、`exam_stats`、`question_stats` |
| 9 | `3edc2334e983` | `exams.pass_score`（可空及格线） |
| 10 | `ba7d168f6ae6` | `site_config.theme`（JSON 外观配置） |
| 11 | `8e534232f009` | `users` 密码认证列（`password_hash`、`failed_login_count`、`locked_until`、`password_changed_at`） |
| 12 | `0b966bfb0cea` | `site_config.favicon_url` |
| 13 | `e41d6201aeb1` | `sessions` 设备列（`user_agent`、`ip_address`、`last_seen_at`） |
| 14 | `a7c3f19d52b4` | 热路径索引：`ix_posts_status_published_at`、`ix_proctor_events_submission_event` |
| 15 | `c4d8e21a97b3` | 错题本：`wrong_questions` |
| 16 | `d6e3f8a92b17` | `posts.views`（`BIGINT NOT NULL DEFAULT 0`） |
| 17 | `9b41c7e05f3a` | `totp_secrets.last_used_timestep`；索引 `ix_sessions_expires_at`、`ix_proctor_snapshots_captured_at` |
| 18 | `4c8d2a1e7b90` | `passkey_challenges`（WebAuthn 跨进程一次性消费） |
| 19 | `7f2b9c3d81ae` | `users.singleton`（恒为 1 的唯一约束，库级单账号保证） |
| 20 | `c9e4a1b27d03` | `pending_2fa_tokens`（二步验证一次性消费 + 尝试上限）；`exam_submissions.session_nonce` |
| 21 | `a26012190001` | `exam_answers.revision` 并发修订号 |
| 22 | `d8f3a2c41e90` | WebSSH 主机书签表 `ssh_hosts` |
| 23 | `e9a4c3d12f01` | `ssh_hosts.jump_host_id` 跳板机支持 |
| 24 | `f1b2c3d4e506` | WebDAV 灾备表 `webdav_configs`、`backup_records` |
| 25 | `b37012230001` | 域名 SSL 与 DNS/ACME 账户表（`dns_accounts`、`acme_accounts`、`ssl_certificates`） |
| 26 | `c48123340002` | 运维中心与终端片段表（`ops_alert_configs`、`ops_audit_logs`、`ops_kv_state`、`shell_snippets`） |
| 27 | `d59234450003` | 精细化运维（告警免打扰/历史、`ops_proxy_rules`、备份错峰时段、SSH 主机分组） |
| 28 | `e60345560004` | 个人 Web 服务平台 8 张新表（`platform_*`）及 `ops_proxy_rules` SSO/健康探针列 |
| 29 | `f71456671105` | 文章历史快照表 `post_revisions`，随文章删除级联清理 |
| 30 | `a81577662206` | 新增 `login_ip_windows`，保存临时失败次数与到期时间。随会话维护清理，不进入 WebDAV 备份 |
| 31 | `b92688773307` | `login_ip_windows` 增加封禁开始时间和原因，保留旧版有效封禁。新增 `login_rate_buckets` 保存临时限流状态，按 `next_ms` 清理，不进入 WebDAV 备份 |

---

从 `b92688773307` 到 `qc_20261228_01` 由 Rust 网关增量创建 `post_comments` 和 `page_visits`，核对原有表后更新版本记录。迁移中断后可重新执行。

## 三、模块表结构与关键约束

### 1. 认证（`auth`）

| 表 | 核心列与约束 |
| --- | --- |
| `users` | `username` UNIQUE、`singleton` TINYINT NOT NULL DEFAULT 1 UNIQUE、`display_name`、`password_hash` NULL、`failed_login_count`、`locked_until`、`password_changed_at` |
| `passkey_credentials` | `credential_id` **VARBINARY(255) UNIQUE**、`public_key` BLOB、`sign_count`、`transports`、`name`、`aaguid`、`backup_eligible`、`backup_state`、`is_discoverable`、`attestation_fmt`、`last_used_at` |
| `totp_secrets` | `secret_encrypted` VARBINARY(255)（Fernet）、`confirmed`、`last_used_timestep` BIGINT NULL（防 90s 时间片重放） |
| `recovery_codes` | `code_hash`（bcrypt）、`used`、`used_at` |
| `passkey_challenges` | `challenge_hash` VARCHAR(64) UNIQUE、`expires_at`（索引）、`used`（签发时顺带清理过期行） |
| `pending_2fa_tokens` | `user_id` FK CASCADE（索引）、`token_hash` VARCHAR(64) UNIQUE、`attempts` INT、`used` BOOL、`expires_at`（索引） |
| `sessions` | `token_hash` UNIQUE、`expires_at`（索引）、`user_agent`、`ip_address`、`last_seen_at` |

- **必须遵守的细节**：
  - `credential_id` 必须用 `VARBINARY(255)` 而非 `BLOB`（MySQL 不支持对无前缀长度的 `BLOB` 建唯一索引）。
  - `users.singleton` 通过物理 `UNIQUE` 约束防止并发 `/auth/setup` 建出双账号（空表下 `FOR UPDATE` gap lock 易并发死锁 `1213`）。
  - 给非空表增加 `NOT NULL` 列时应先安排存量数据回填，确保新写入与旧数据均满足约束。

### 2. 站点配置（`home`）

| 表 | 核心列与约束 |
| --- | --- |
| `site_config` | 单行表（默认主键 `id=1` 由迁移写入）：站点名、签名、`hero_images` JSON、`about_content`、`footer`、`social_links` JSON、ICP/公安备案字段、`favicon_url`、`theme` JSON |

- `theme` JSON 含 `background_image`、`blur`、`dim`（仅在有背景图时生效）、`fixed`、`accent`、`accent_secondary`；`PUT /api/v1/home/config` 对 `theme` 做字段合并，读接口缺失行时回退内存默认值。
- `about_content` 不随 `/api/v1/home/config` 下发，由 `/api/v1/home/about` 单独返回。

### 3. 博客与分享（`blog` / `share`）

| 表 | 核心列与约束 |
| --- | --- |
| `post_aliases` | 唯一旧网址、文章外键和创建时间。文章删除时级联删除。已发文章改址时与文章更新在同一事务内写入，重用自己的历史网址会解除该条映射。 |
| `link_stats` | 按 UTC 日期、短链 ID、结果和来源分类聚合最近 30 天的请求。短链删除时级联删除，不记录来源完整网址、IP 或客户端标识。 |
| `post_comments` | 文章外键级联删除。状态 0 待审、1 通过、2 拒绝。邮箱以 `FERNET_KEY` 加密，按文章与带密钥的留言指纹去重。按状态、文章和 ID 分页。过滤词保存在 `ops_kv_state` 表的 `comment_filter` 键中。 |
| `page_visits` | 按北京时间日期、公开页面类型、文章 ID 和每日访客标识累计浏览次数。标识为使用 `SECRET_KEY` 对日期与客户端 IP 计算的 16 字节截断 HMAC。此表不存原始 IP、搜索词、完整网址或登录账号。每天跨页面去重，定期分批清理 30 天窗口之前的数据。 |
| `posts` | `slug` UNIQUE、`content` LONGTEXT、`status`（0 草稿 / 1 发布）、`published_at`、`views`、`category_id`（`ON DELETE SET NULL`）；复合索引 `ix_posts_status_published_at(status, published_at)` |
| `categories` / `tags` | `name`、`slug` UNIQUE |
| `post_tags` | 纯关联表：`post_id` / `tag_id` 复合主键（`ON DELETE CASCADE`） |
| `post_revisions` | `post_id` 引用 `posts.id`，保存标题、LONGTEXT 快照与创建时间。按 `(post_id, id)` 读取，写入后每篇最多保留 30 条 |
| `shares` | `content` TEXT、`images` JSON、`mood` VARCHAR(32)、`created_at`（无 `updated_at`，保持按发布时间排序） |

- `ix_posts_status_published_at` 覆盖公开列表、归档、相邻文章、sitemap 与 RSS 查询形态。
- 因 MySQL `DATETIME` 不保留微秒，`shares` 与 `posts` 列表查询均追加 `id` 作为次级排序键。

### 4. 工作台（`workspace`）

| 表 | 核心列与约束 |
| --- | --- |
| `todos` | `title`、`description`、`due_at`（索引）、`priority`（0–3）、`status`（0 待办 / 1 完成 / 2 归档，索引）、`created_at`、`updated_at` |
| `notes` | `content` TEXT、`tags` JSON、`created_at`、`updated_at`（未显式传 `tags` 时由服务端从 `#标签` 自动提取） |

### 5. 考试、监考、统计与错题本（`exam`）

| 表 | 核心列与约束 |
| --- | --- |
| `exams` | `title`、`token` UNIQUE（默认 20 位，自定义 8–32 位）、`mode`（1 刷题 / 2 考试）、`duration_min`、`start_at`、`end_at`、`status`（0 未发布 / 1 进行中 / 2 已结束）、`pass_score` DECIMAL(6,2) NULL、`archived`、`archived_at`、`deleted_at`、`created_at` |
| `exam_questions` | `exam_id` FK CASCADE（索引）、`order_no`、`type`（1–6）、`stem`、`options` JSON、`answer`、`analysis`、`knowledge_tags` JSON、`score` DECIMAL(5,2) |
| `exam_participants` | `exam_id` FK CASCADE、`name`、`student_no`；**UNIQUE(exam_id, student_no)** |
| `exam_submissions` | `exam_id` FK CASCADE、`participant_id` FK CASCADE、`session_nonce` VARCHAR(64) NULL、`started_at`、`submitted_at`、`total_score` DECIMAL(6,2)、`status`（0 进行中 / 1 待评判 / 2 已完成）；**UNIQUE(exam_id, participant_id)** |
| `exam_answers` | `submission_id` FK CASCADE、`question_id` FK CASCADE、`user_answer`、`score` DECIMAL(5,2)、`auto_scored`、`needs_manual_review`（索引）、`reviewer_comment`、`time_spent_sec`；**UNIQUE(submission_id, question_id)** |
| `exam_client_info` | `submission_id` FK CASCADE **UNIQUE**、IP、UA、OS/浏览器、设备类型、分辨率、语言、时区、`fingerprint`（按答卷覆盖更新） |
| `proctor_events` | `submission_id` FK CASCADE（索引）、`event_type` VARCHAR(32)（索引）、`payload` JSON、`occurred_at`、`server_at`；**复合索引 `ix_proctor_events_submission_event(submission_id, event_type)`** |
| `proctor_snapshots` | `submission_id` FK CASCADE（索引）、`file_path` VARCHAR(255)、`file_size`、`captured_at`（索引）、`ip` |
| `exam_stats` | `exam_id` FK CASCADE **UNIQUE**、参考/提交人数、平均/中位/标准差/最高/最低分、及格率、`score_distribution` JSON、`computed_at` |
| `question_stats` | `exam_id` FK CASCADE、`question_id` FK CASCADE、答题数、正确数、平均得分率、区分度；**UNIQUE(exam_id, question_id)** |
| `wrong_questions` | `question_id` FK CASCADE、`learner_key` VARCHAR(64)（匿名设备 UUID）、`wrong_count`、`stage`、`next_review_at`（空=已掌握）、`last_wrong_at`、`last_correct_at`；**UNIQUE(question_id, learner_key)**、索引 `ix_wrong_questions_learner` |

- **抓拍访问**：落盘路径 `uploads/proctor/{exam_id}/{submission_id}/{uuid}.webp`，该前缀不可静态直服，见 [`docs/dev-guide.md`](dev-guide.md) 的「抓拍访问」一节。
- **统计与错题说明**：`exam_stats` 与 `question_stats` 由 `stats_service` 实时计算后幂等 upsert（知识点掌握度不落库）；`wrong_questions` 仅记录刷题模式错题，按 1/2/4/7/15 天艾宾浩斯间隔调度复习。
- **彻底删除级联顺序**：先删除磁盘目录 `uploads/proctor/{exam_id}/`，再删除 `exams` 行，其余表由 `ON DELETE CASCADE` 自动清理；新增任何考试关联表都必须显式声明 `ON DELETE CASCADE`。

### 6. 个人 Web 服务平台（`platform` + `ops_proxy_rules`）

以下表用于日常读写和后台巡检。

| 表 | 核心列与约束 |
| --- | --- |
| `ops_proxy_rules`（扩展） | 新增 `require_auth`（SSO `auth_request` 保护）、`health_check_path`、`health_status`、`health_latency_ms`、`last_checked_at` |
| `platform_static_sites` | `slug` UNIQUE、`domain` NULL UNIQUE、`mount_mode`（`domain`/`subpath`/`both`）、`spa_fallback`、`autoindex`、`require_auth`、`index_file`、`cache_assets`、`file_count`、`total_bytes` |
| `platform_redirects` | `domain`、`source_path`、`target_url`、`status_code`（301/302）、`enabled`、`hits` |
| `platform_portal_items` | `name`、`url`、`category`、`visibility`（`public`/`admin`）、`health_check_url`、`health_status`、`health_latency_ms`、`sort_order`、`enabled` |
| `platform_short_links` | `code` UNIQUE、`target_url`、`clicks`、`max_clicks`、`expires_at`（索引）、`enabled` |
| `platform_pastes` | `slug` UNIQUE、`language`、`content_encrypted`（AES-256-GCM 密文）、`password_hash`、`burn_after_read`、`max_views`、`views`、`expires_at`（索引） |
| `platform_file_drops` | `token` UNIQUE、`filename`、`storage_relpath`、`content_type`、`size_bytes`、`sha256`、`password_hash`、`max_downloads`、`downloads`、`expires_at`（索引） |
| `platform_cron_jobs` | `schedule_type`（`interval`/`daily`）、`interval_minutes`、`daily_hour`/`daily_minute`、`method`、`url`、`headers_json`、`body`（TEXT 无 `server_default`）、`timeout_secs`、`expected_status`、`last_status` |
| `platform_cron_logs` | `job_id` FK `platform_cron_jobs.id`（`ON DELETE CASCADE`，索引）、`trigger`、`success`、`http_code`、`duration_ms`、`response_snippet`、`error_message`、`created_at`（索引） |

- 平台模块开关（`home_mode`、`enable_blog`、`enable_share`、`enable_exam`、`enable_portal`、`enable_tools`、`enable_sites`）复用 `ops_kv_state`（键名 `platform_modules`）。

---

## 四、迁移操作流程

新安装使用独立空库，在 `backend/gateway` 目录确认 `DATABASE_URL` 后运行下列命令。分容器默认在启动时自动迁移，检查时可执行 `docker compose exec -T api qingci-gateway check-db`。

```bash
cargo run --locked -- check-db
cargo run --locked -- migrate
cargo run --locked -- check-db
```

`migrate` 取得数据库迁移锁后检查现有表。空库将创建业务表和站点初始记录，已在基线版本的数据库可以重复执行。升级与备份兼容使用原有 `alembic_version.version_num`，当前值为 `qc_20261228_01`。网关在此基线上幂等补建 `post_aliases` 和 `link_stats`，无需改变已有表列。旧版快照不含这两张表时，恢复对应父表会在同一事务清空旧映射或统计，避免相同 ID 关联到不同对象。分享默认设置保存在 `ops_kv_state` 的 `links.sharing` 键中。版本记录只标识迁移进度，不能替代业务表和关键数据核验。

- 升级前保存 MySQL 一致性备份、上传文件和原站密钥。早于 `b92688773307` 的数据库先使用 v1.3.9 及其配套工具完成迁移并核验，再启动 Rust 版本。
- 若发现未知版本、版本记录缺失或非空的无关数据库，先核对连接和备份。禁止手工改版本号跳过结构升级。
- 对旧备份保留兼容字段。表结构变化应同时更新基线、旧版本到新版本的迁移代码及测试，并在隔离环境验证空库安装、带数据升级和二次执行。
- Meilisearch 索引由网关维护。恢复后按[恢复手册](backup-restore.md)从 MySQL 重建索引。
