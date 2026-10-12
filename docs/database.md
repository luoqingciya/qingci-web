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

P0 阶段仅有基础设施，**尚无任何业务表**；下表为各阶段的落地计划。

### 认证（P1）

| 表 | 说明 |
|---|---|
| `users` | 单账号：`username`、`display_name` |
| `passkey_credentials` | `credential_id`(VARBINARY UNIQUE)、`public_key`(BLOB)、`sign_count`、`transports`、设备别名 `name` |
| `totp_secrets` | `secret_encrypted`（Fernet 加密）、`confirmed` |
| `recovery_codes` | `code_hash`（bcrypt）、`used`、`used_at` |
| `sessions` | `token_hash`（SHA-256）、`expires_at` |

### 站点配置（P2）

| 表 | 说明 |
|---|---|
| `site_config` | 单行表：站点名、签名、首页大图数组、关于内容、页脚、社交链接、ICP / 公安备案字段 |

### 博客（P3）

| 表 | 说明 |
|---|---|
| `posts` | `slug` UNIQUE、`content` LONGTEXT(Markdown)、`status`(0草稿/1发布)、`published_at` |
| `categories` | `name`、`slug` |
| `tags` | `name`、`slug` |
| `post_tags` | 关联表 `post_id` / `tag_id` |

### 分享（P4）

| 表 | 说明 |
|---|---|
| `shares` | `content`、`images`(JSON)、`mood` |

### 工作台（P5）

| 表 | 说明 |
|---|---|
| `todos` | `due_at`、`priority`(0-3)、`status`(0待办/1完成/2归档) |
| `notes` | `content`(Markdown)、`tags`(JSON) |

### 考试（P6 / P7）

| 表 | 说明 |
|---|---|
| `exams` | `token` UNIQUE（默认随机 6 位）、`mode`(1刷题/2考试)、`duration_min`、`start_at`/`end_at`、`status`、`archived`、`deleted_at` |
| `exam_questions` | 题目主表（**不设独立题库**）：`order_no`、`type`(1单选…6简答)、`stem`、`options`(JSON)、`answer`、`analysis`、`knowledge_tags`(JSON)、`score` |
| `exam_participants` | 名单：`exam_id`、`name`、`student_no` |
| `exam_submissions` | `started_at`/`submitted_at`、`total_score`、`status`(0进行中/1待评判/2已完成) |
| `exam_answers` | `user_answer`、`score`、`auto_scored`、`needs_manual_review`、`reviewer_comment`、`time_spent_sec` |
| `exam_client_info` | IP、UA、OS、浏览器、设备、屏幕、像素比、语言、时区、指纹 |
| `proctor_events` | `event_type`（tab_hidden / window_blur / heartbeat / snapshot / screen_share_*）、`payload`、`occurred_at`(前端) / `server_at`(服务端) |
| `proctor_snapshots` | `file_path`、`file_size`、`captured_at`、`ip` |
| `exam_stats` | 单场统计快照：参考数、平均/中位/标准差、最高最低、及格率、分数段分布 |
| `question_stats` | 单场题目统计：作答数、正确数、平均得分率、区分度 |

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
- 首次部署初始化顺序见 `docs/plan.md` 14.6
