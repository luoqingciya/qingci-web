# 数据库设计说明

表结构定义以 `docs/plan.md` 第五章为基线，本文件补充工程约定与落地进度。

## 一、基本约定

| 项目 | 约定 |
|---|---|
| 字符集 / 排序规则 | `utf8mb4` / `utf8mb4_unicode_ci` |
| 时间字段 | `DATETIME`，统一存 **UTC** |
| 主键 | `BIGINT` 自增 |
| 软删除 | `deleted_at DATETIME NULL`（仅考试表使用） |
| 金额 / 分数 | `DECIMAL`，不用浮点 |
| JSON 字段 | MySQL 原生 `JSON` 类型 |
| 外键 | 考试模块用 `ON DELETE CASCADE` |

## 二、约束命名约定

在 `app/core/database.py` 的 `Base.metadata` 中已声明，保证 Alembic autogenerate 稳定：

```
ix_<列标签>                             索引
uq_<表名>_<列名>                        唯一约束
ck_<表名>_<约束名>                      检查约束
fk_<表名>_<列名>_<被引用表>             外键
pk_<表名>                               主键
```

## 三、表清单与落地进度

### 认证（P1）✅ 已落地

迁移：`alembic/versions/30fb9f540a47_create_auth_tables.py`

| 表 | 说明 |
|---|---|
| `users` | 单账号：`username` UNIQUE、`display_name`；密码认证相关字段见下 |
| `passkey_credentials` | `credential_id` **VARBINARY(255) UNIQUE**、`public_key` BLOB、`sign_count`、`transports`、设备别名 `name`；另含 `aaguid`、`backup_eligible`、`backup_state`、`is_discoverable`、`attestation_fmt`、`last_used_at` |
| `totp_secrets` | `secret_encrypted`（Fernet 加密，VARBINARY(255)）、`confirmed` |
| `recovery_codes` | `code_hash`（bcrypt）、`used`、`used_at` |
| `sessions` | `token_hash`（SHA-256）UNIQUE、`expires_at`；另有设备信息 `user_agent`、`ip_address`、`last_seen_at`（迁移 `e41d6201aeb1`，见附录 A D53） |

**`users` 的密码相关字段**（迁移 `8e534232f009`，见附录 A D50）

| 字段 | 说明 |
|---|---|
| `password_hash` | bcrypt 哈希，`VARCHAR(255)`。**可空**：新初始化的账号必填，但本次改动之前的账号可能没有；为空时密码登录被拒并提示改用 Passkey |
| `failed_login_count` | 连续失败次数，`INT NOT NULL DEFAULT 0`。**存库而非进程内存**——`manager.sh` 用 `--workers 2`，进程内计数等于把爆破次数翻倍 |
| `locked_until` | 锁定截止时间，可空。指数退避：5 次起 30s，翻倍封顶 15 分钟，**自愈**不需人工解锁 |
| `password_changed_at` | 最近改密时间，可空 |

**两处必须遵守的细节**

1. `credential_id` 用 `VARBINARY(255)` 而非 `BLOB`：MySQL 对 BLOB/TEXT 列建索引要求前缀长度，
   直接加 UNIQUE 约束会失败。`public_key` 不建索引，用 `BLOB` 即可。
2. `passkey_credentials` 的表结构是规划书 5.1 的**超集**：额外保存 WebAuthn 校验产生的
   `aaguid` / `backup_*` / `is_discoverable` / `attestation_fmt` / `last_used_at`，
   否则注册校验结果无法回写、克隆检测与设备同步状态也判断不了。
3. 给已有数据的表加 `NOT NULL` 列**必须带 `server_default`**，否则迁移在非空表上直接失败。
   模型侧也要声明同样的 `server_default`，否则 `alembic check` 会报模型与库有差异。

### 站点配置（P2）✅ 已落地

迁移：`alembic/versions/8fe14597d0f1_create_site_config.py`

| 表 | 说明 |
|---|---|
| `site_config` | 单行表：站点名、签名、首页大图数组（JSON）、关于内容、页脚、社交链接（JSON）、ICP / 公安备案字段、**外观设置（`theme` JSON）** |
**关于 `theme`**（迁移 `ba7d168f6ae6_add_site_theme.py`）

存 JSON 而不是拆成一堆列，因为这组参数是「一起改」的：背景图、背景模糊、遮罩深度、
是否固定、主色、副色。拆开会让「加一个外观项就要写一次迁移」。
读接口把它并进默认值后公开下发；`PUT` 对它是**合并**而非替换（后台只提交脏字段）。

| 字段 | 含义 |
|---|---|
| `background_image` | 背景图 URL（走 `site_background` 上传场景），空表示用内置夜空渐变 |
| `blur` | 背景图模糊半径（px） |
| `dim` | 背景图遮罩深度（0–1）。**只在有背景图时生效** |
| `fixed` | 背景是否随滚动固定 |
| `accent` / `accent_secondary` | 主色 / 副色，`#rrggbb`，用于重算渐变 |

**单行表的处理方式**

- 默认行由**迁移**插入（对应规划书 14.6「写入默认 site_config」），主键固定为 1；
- 应用侧 `get_public_config` 在行缺失时回退到内置默认值（不写库），因此接口不会 404，
  即使有人误删了该行；
- `PUT /api/home/config` 在行缺失时会补建，属兜底路径。

**关于 `about_content`**：字段随表存在，但**不**出现在 `GET /api/home/config` 的响应里，
由 `GET /api/home/about` 单独提供，避免首页壳子接口携带大字段。

### 博客（P3）✅ 已落地

迁移：`alembic/versions/ad9e4d9eae00_create_blog_tables.py`

| 表 | 说明 |
|---|---|
| `posts` | `slug` UNIQUE、`content` LONGTEXT(Markdown)、`status`(0草稿/1发布)、`published_at`、`category_id`；**索引 `ix_posts_status_published_at(status, published_at)`**（迁移 `a7c3f19d52b4`） |
| `categories` | `name`、`slug` UNIQUE |
| `tags` | `name`、`slug` UNIQUE |
| `post_tags` | 关联表 `post_id` / `tag_id`（复合主键，`ON DELETE CASCADE`） |

**`(status, published_at)` 复合索引的用途**：公开侧查询全部是
「`status=已发布` + `published_at` 条件/排序」的组合（列表、归档、相邻文章、
sitemap、RSS），单列索引覆盖不了这个形状。

**对规划书 5.3 的补全：`posts.category_id`**

规划书 5.3 定义了 `categories` 表，§8.2/§8.3 也把「分类」列为组织维度，
但没有给出 posts 与 categories 的关联字段。实现按常见博客语义采用
**一篇文章属于一个分类**（`category_id` 可空，未分类为 NULL，
`ON DELETE SET NULL` 使删除分类不牵连文章）。已记入 `docs/plan.md` 附录 A。

**`post_tags` 是纯关联表**，用 SQLAlchemy `Table` 而非模型类；不使用 ORM relationship
（全异步下隐式懒加载会抛 `MissingGreenlet`），关联数据由
`repository.load_taxonomy()` **批量**加载，避免列表页 N+1。

### 分享（P4）✅ 已落地

迁移：`alembic/versions/2d22113748ca_create_shares_table.py`

| 表 | 说明 |
|---|---|
| `shares` | `content` TEXT、`images` JSON、`mood` VARCHAR(32)、`created_at` |

**该表只有 `created_at`，没有 `updated_at`**（与规划书 5.4 一致）：时间线的排序依据是
**发布时刻**，编辑旧动态不应让它跳到顶部。

**MySQL `DATETIME` 的精度陷阱**：`DATETIME` 默认 0 位小数（不保留微秒），
因此同一秒内创建的多条记录 `created_at` 完全相同，只按它排序结果**不确定**。
所有列表查询都追加了 `id` 作为次级排序键（`created_at DESC, id DESC`），
`shares` 与 `posts` 均已处理。

### 工作台（P5）✅ 已落地

迁移：`alembic/versions/e40a0195a0fc_create_workspace_tables.py`

| 表 | 说明 |
|---|---|
| `todos` | `title`、`description`、`due_at`（索引）、`priority`(0–3)、`status`(0待办/1完成/2归档，索引)、`created_at`、`updated_at` |
| `notes` | `content` TEXT(Markdown)、`tags` JSON、`created_at`、`updated_at` |

`notes.tags` 由服务端从正文的 ``#标签`` 自动提取后写入；显式传入时以传入为准。
`due_at` 与 `status` 建了索引，因为列表页会按「今日到期 / 已逾期 / 按状态」过滤。

### 考试（P6）✅ 已落地

迁移：`alembic/versions/60fbb64a6173_create_exam_tables.py`（题库）+
`0da43d54a25a_create_exam_submission_tables.py`（答卷）

| 表 | 说明 |
|---|---|
| `exams` | `title`、`token` UNIQUE（默认随机 **20** 位，自定义需 8–32 位）、`mode`(1刷题/2考试)、`duration_min`、`start_at`/`end_at`、`status`(0未发布/1进行中/2已结束)、`pass_score` DECIMAL(6,2) NULL（及格线，空则按满分 60%）、`archived`、`archived_at`、`deleted_at`（软删除）、`created_at` |
| `exam_questions` | `exam_id` FK CASCADE（索引）、`order_no`、`type`(1-6)、`stem`、`options` JSON、`answer`、`analysis`、`knowledge_tags` JSON、`score` DECIMAL(5,2)、`created_at` |
| `exam_participants` | `exam_id` FK、`name`、`student_no`、`created_at`；**UNIQUE(exam_id, student_no)** |
| `exam_submissions` | `exam_id` FK、`participant_id` FK、`started_at`、`submitted_at`、`total_score` DECIMAL(6,2)、`status`(0进行中/1待评判/2已完成)；**UNIQUE(exam_id, participant_id)** |
| `exam_answers` | `submission_id` FK、`question_id` FK、`user_answer`、`score` DECIMAL(5,2)、`auto_scored`、`needs_manual_review`（索引）、`reviewer_comment`、`time_spent_sec`；**UNIQUE(submission_id, question_id)** |

**题目直接属于某场考试，不设独立题库**（规划书 11.2），不同考试的同名题目相互独立。

三个唯一约束各有明确目的：

- `exam_participants(exam_id, student_no)`：防重复名单；
- `exam_submissions(exam_id, participant_id)`：实现规划书 11.10「单 token 单次提交，提交后锁定」；
- `exam_answers(submission_id, question_id)`：防重复作答记录（保存作答走 upsert）。

`needs_manual_review` 建了索引，因为后台的「待评判」队列按它筛选。

### 监控与统计（P7a）✅ 已落地

迁移：`alembic/versions/05e210eb39fb_create_proctor_tables.py`

| 表 | 说明 |
|---|---|
| `exam_client_info` | `submission_id` FK CASCADE；**UNIQUE(submission_id)**；IP、UA、OS / 浏览器名与版本、`device_type`、`screen`、`pixel_ratio` DECIMAL(3,2)、`language`、`timezone`、`fingerprint`、`created_at` |
| `proctor_events` | `submission_id` FK CASCADE（索引）、`event_type` VARCHAR(32)（索引）、`payload` JSON、`occurred_at`（前端时间）、`server_at`（服务端时间）；**复合索引 `ix_proctor_events_submission_event(submission_id, event_type)`**（迁移 `a7c3f19d52b4`） |
| `proctor_snapshots` | `submission_id` FK CASCADE（索引）、`file_path` VARCHAR(255)、`file_size`、`captured_at`、`ip` |
| `exam_stats` | `exam_id` FK CASCADE；**UNIQUE(exam_id)**；参考 / 提交人数、平均 / 中位 / 标准差 / 最高 / 最低分、及格率、`score_distribution` JSON、`computed_at` |
| `question_stats` | `exam_id` FK、`question_id` FK、答题数、正确数、平均得分率、区分度；**UNIQUE(exam_id, question_id)** |

**`proctor_events` 是全库增长最快的表**（心跳 15 秒一条，2 小时 × 50 人 ≈ 24 万行），
监控面板的「取每人最新心跳 payload」「事件计数」「在线判定」都按
「答卷 × 事件类型」切——复合索引让 `GROUP BY submission_id + MAX(id)` 走索引内扫描，
而不是把整场考试的事件行拉出来排序。两列上的单列索引保留（外键与其余查询仍会用到）。

**`exam_client_info` 按答卷覆盖而非追加**：考生刷新页面会重新上报，一份答卷只保留
最后一次采集到的环境，否则监控面板会出现重复行。

**`proctor_events` 同时记前端时间与服务端时间**：`occurred_at` 用于还原现场顺序，
`server_at` 用于防篡改（在线判定只认后者）。`event_type` 建索引是因为面板要按类型聚合。

**`exam_stats` / `question_stats` 本阶段只建表**，计算与展示属 P7b；表结构一次到位是为了
避免 P7b 再动 schema，而迁移链越长越容易在 MySQL 上出问题。

> **P7b 更新**：两表已由 `stats_service` 实际写入——每次查询统计都实时计算并
> **幂等 upsert**（一场考试恒为一行）。`exams.pass_score` 也由 P7b 新增
> （迁移 `3edc2334e983`），缺省按满分 60% 解析为及格线。
> 知识点掌握度**不落库**（表里无对应列），随每次计算返回。

**抓拍落盘路径**：`uploads/proctor/{exam_id}/{submission_id}/{uuid}.webp`。
该前缀**不可静态访问**，见 `docs/dev-guide.md` 的「抓拍访问」一节。

### 错题本（扩展功能）✅ 已落地

迁移：`alembic/versions/c4d8e21a97b3_create_wrong_questions.py`

| 表 | 说明 |
|---|---|
| `wrong_questions` | `question_id` FK CASCADE（考试删除时条目连带清理）、`learner_key` VARCHAR(64)、`wrong_count`、`stage`、`next_review_at`（**空 = 已掌握**）、`last_wrong_at`、`last_correct_at`；**UNIQUE(question_id, learner_key)**、索引 `ix_wrong_questions_learner` |

**归属是 `learner_key` 而不是考生**：刷题模式匿名（无名单无登录），错题按浏览器
本地随机 UUID（设备身份）归属——清缓存/换设备错题不可找回，已在错题本页面
说明；换来的是不收集任何个人信息，也绕开了「学号可伪造」的问题。

**艾宾浩斯调度**：间隔 1/2/4/7/15 天，`stage` 是表序号——刷题答错进本（stage=0，
next=明天），复习答对推进（next 依次拉长，走完 5 档 next 置空判「已掌握」），
复习答错打回 stage=0。**仅刷题模式登记**（考试模式错题归属答卷与人工评判）；
错题列表不下发答案，复习作答提交后才随判卷结果返回（客观题服务端判卷，
主观题由学习者对照解析自评）。

### 彻底删除的连带清理（P7c）✅ 已落地

规划书 11.9 要求「彻底删除时物理删除全部关联数据与磁盘文件」。实现方式：

1. **先清磁盘**：删掉 `uploads/proctor/{exam_id}/`。库删掉之后 `file_path` 就再也查不到了，
   文件会变成孤儿，所以顺序不能反。
2. **再删 `exams` 行**：其余关联表全部由 `ON DELETE CASCADE` 连带清理，
   沿 `exams → exam_questions / exam_participants → exam_submissions → exam_answers`、
   以及 `exam_submissions → exam_client_info / proctor_events / proctor_snapshots`、
   `exams → exam_stats / question_stats` 这几条外键链走，无需手写删除顺序。

因此**每一张考试相关表的外键都必须是 `ON DELETE CASCADE`**——漏一个就会留下脏数据。
新增考试相关表时务必照此声明。

## 四、迁移流程

```bash
cd backend

# 1. 修改 / 新增 models 后，先在 alembic/env.py 中 import 对应 models 模块
# 2. 生成迁移脚本（需数据库可连）
.venv/Scripts/python.exe -m alembic revision --autogenerate -m "add users tables"

# 3. 人工复核 alembic/versions/ 下生成的脚本（autogenerate 不保证 100% 正确）
# 4. 应用
.venv/Scripts/python.exe -m alembic upgrade head
```

注意：

- `alembic.ini` 中 `sqlalchemy.url` 留空，实际地址由 `env.py` 从 `.env` 读取
- 迁移环境为**异步**（`async_engine_from_config`），与应用的 asyncmy 驱动一致
- **必须实测 `alembic downgrade base`**：autogenerate 生成的 `downgrade()` 会先删索引再删表，
  而 MySQL 的外键依赖该索引，会报 `1553 Cannot drop index`。降级只写 `op.drop_table()`，
  顺序按外键依赖倒序
- 首次部署初始化顺序见 `docs/plan.md` 14.6
