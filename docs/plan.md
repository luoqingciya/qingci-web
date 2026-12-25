# qingci-web 项目规划书

> 本文为历史归档，保留当时的技术选型和命令。现行操作请查阅[开发指南](dev-guide.md)、[部署指南](deploy-guide.md)和[恢复手册](backup-restore.md)。

> **历史归档声明**：本文档为项目初始规划基线（含附录 A `D` 编号决策背景），仅作历史参考；现行实现、配置与运维约束请以活跃文档（[`docs/README.md`](README.md)）和源码为准。

> 本文档为项目需求与设计基线（spec of record）。后续实现与本文档冲突时，以本文档为准；
> 如需变更，请先修改本文档再改代码。

## 一、项目概述

**项目名**：qingci-web

**定位**：单账号个人网站，集博客、生活分享、个人工作台、考试与练习于一体。

**核心特征**：

- 单账号体系，Passkey 为主 + TOTP 为备的双因素认证
- 前后端彻底分离，后端模块化解耦
- 部分功能仅后台可见，考试通过分享链接对外开放
- 部署于 1Panel 运行环境，复用其 MySQL，反向代理走 1Panel 的 OpenResty，不额外 Docker 化
- 本地开发统一使用 `localhost`

**生产域名结构**：

| 域名 | 用途 | 前台可见 |
|---|---|---|
| `example.com` | 301 跳转至 www | — |
| `www.example.com` | 首页（全屏大图 + 导航入口） | ✅ |
| `blog.example.com` | 博客 | ✅ |
| `share.example.com` | 生活分享 | ✅ |
| `admin.example.com` | 后台（工作台、考试管理） | ❌ |
| `exam.example.com/{token}` | 考试/刷题入口 | 仅链接 |

**本地开发路径**：

| 路径 | 用途 |
|---|---|
| `localhost:5173/` | 首页 |
| `localhost:5173/blog` | 博客 |
| `localhost:5173/share` | 生活分享 |
| `localhost:5173/admin` | 后台 |
| `localhost:5173/exam/:token` | 考试入口 |

**博客与生活分享的定位差异**：两者不重复，但边界必须人为划清。**博客是"作品"，生活分享是"状态"**。博客面向输出、沉淀、被检索；生活分享面向记录、表达、当下情绪。

## 二、技术选型

| 层面 | 选型 | 说明 |
|---|---|---|
| 后端框架 | FastAPI | 异步、自动 OpenAPI 文档 |
| ORM | SQLAlchemy 2.0 (async) | 全异步，配合 asyncmy |
| 数据库 | MySQL 8.0 | 复用 1Panel 实例 |
| 数据库驱动 | asyncmy | 异步，性能优于 aiomysql |
| 搜索 | Meilisearch | 轻量、中文可用、比 ES 简单 |
| 认证 | fastapi-passkeys + two-fast-auth | 分离 Passkey 与 TOTP 两层 |
| 前端 | Vue 3 + TypeScript + Vite | Composition API |
| 状态管理 | Pinia | 官方推荐 |
| 路由 | Vue Router 4 | 按子域名 / 路径分发 |
| HTTP | Axios | 统一拦截器 |
| UI 组件 | Element Plus 或 Naive UI | 后台偏 Element，前台可自定义 |
| 图表 | ECharts | 考试统计 |
| Markdown | markdown-it + highlight.js | 博客渲染 |
| 图片处理 | Pillow | 格式转换与压缩 |
| Excel | openpyxl | 导出与导入 |
| PDF | reportlab | 成绩报告 |
| UA 解析 | user-agents（后端）/ ua-parser-js（前端） | |
| 部署 | 1Panel 运行环境 + supervisor | 不额外 Docker |
| 反向代理 | 1Panel OpenResty | 面板配置，不手写配置 |

## 三、技术规范

### 3.1 统一响应格式

**成功**：

```json
{ "code": 0, "message": "ok", "data": { } }
```

**失败**：

```json
{ "code": 40001, "message": "参数校验失败", "detail": { "field": "reason" } }
```

- `code` 为 0 表示成功，非 0 为业务错误码
- `data` 成功时返回，失败时为 `null`
- `detail` 可选，生产环境可关闭
- HTTP 状态码与业务码同时使用

**HTTP 状态码约定**：

| 状态码 | 语义 |
|---|---|
| 200 | 成功 |
| 201 | 创建成功 |
| 400 | 请求参数错误 |
| 401 | 未认证 |
| 403 | 无权限 |
| 404 | 资源不存在 |
| 409 | 冲突 |
| 429 | 频率限制 |
| 500 | 服务端错误 |

**业务错误码分段**：

| 段位 | 范围 | 用途 |
|---|---|---|
| 通用 | 10000–10999 | 参数、通用错误 |
| 认证 | 20000–20999 | Passkey、TOTP、会话 |
| 博客 | 30000–30999 | |
| 分享 | 31000–31999 | |
| 工作台 | 32000–32999 | |
| 考试 | 33000–33999 | |
| 搜索 | 34000–34999 | |

示例：10001 参数校验失败、20001 Passkey 验证失败、20002 TOTP 验证失败、33001 考试不存在或已结束、33002 考生不在名单。

**实现**：后端定义 `BizError` 异常类和全局异常处理器，service 层抛 `BizError(code, message)`，中间件统一转换。路由层不写 try/except。

### 3.2 分页、排序、过滤

**请求参数**：

| 参数 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `page` | int | 1 | 从 1 开始 |
| `page_size` | int | 20 | 最大 100 |
| `sort_by` | string | 各接口定义 | 白名单校验 |
| `order` | string | `desc` | `asc` / `desc` |
| `keyword` | string | 空 | 模糊搜索，可选 |

**响应**：

```json
{ "code": 0, "data": { "items": [], "total": 128, "page": 1, "page_size": 20 } }
```

**约束**：`page_size` 超 100 截断；`sort_by` 非白名单回退默认；`order` 只接受 `asc` / `desc`；总数为 0 返回空数组。

**实现**：定义 `PageParams` 依赖和 `PageResult` 泛型，各模块复用。

### 3.3 时间与时区

- 数据库统一存 **UTC**，字段类型 `DATETIME`
- 应用层使用 `datetime.now(timezone.utc)`，禁止 `datetime.now()`
- API 传输统一 **ISO 8601**，带时区标识，如 `2026-10-12T14:30:00Z`
- 前端按浏览器本地时区渲染
- 考试时长用分钟数存储，有效期用 `start_at` / `end_at` 存 UTC

### 3.4 文件上传规范

**统一接口**：`POST /api/upload`，`multipart/form-data`，参数 `file` + `scene`。

**scene 取值**：

| scene | 用途 | 允许格式 | 大小上限 |
|---|---|---|---|
| `blog_cover` | 博客封面 | jpg/png/webp | 5MB |
| `blog_image` | 博客内嵌图 | jpg/png/webp/gif | 10MB |
| `share_image` | 分享图片 | jpg/png/webp | 10MB |
| `beian_icon` | 公安备案图标 | png/svg | 200KB |
| `exam_import` | 考试导入文件 | xlsx/csv/json | 10MB |
| `proctor_snapshot` | 屏幕抓拍 | jpg | 200KB |

**统一处理流程**：

```
接收 → 校验 scene/格式/大小
  → 图片类：统一转 WebP 并压缩
     - 长边最大 1920px（抓拍固定 640×360）
     - 质量 80（抓拍质量 0.5，必要时降至 0.4/0.35）
     - 生成缩略图（长边 400px）
  → 生成 UUID 文件名
  → 存本地磁盘
  → 返回 URL
```

**存储路径**：

```
uploads/
├── blog/2026/10/{uuid}.webp
├── blog/2026/10/{uuid}_thumb.webp
├── share/2026/10/{uuid}.webp
├── beian/police.png
├── exam/{exam_id}/import/{uuid}.xlsx
└── proctor/{exam_id}/{submission_id}/{timestamp}.jpg
```

**响应**：

```json
{ "code": 0, "data": { "url": "/uploads/...", "thumb_url": "/uploads/...", "size": 84321, "mime": "image/webp" } }
```

**访问**：静态文件由 1Panel OpenResty 直服 `/uploads`，性能更好；抓拍图片访问需鉴权，走 `/api/exam/snapshot/{id}` 由后端校验后返回。

**清理**：抓拍保留 30 天定时清理；内容删除时清理关联图片；每周巡检清理孤儿文件。

### 3.5 环境变量清单

**通用**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `APP_ENV` | 是 | `development` | `development` / `production` |
| `APP_NAME` | 否 | `qingci-web` | |
| `SECRET_KEY` | 是 | — | 会话签名密钥 |
| `LOG_LEVEL` | 否 | `INFO` | |

**数据库**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `DATABASE_URL` | 是 | — | `mysql+asyncmy://user:pass@host:3306/qingci_web` |
| `DB_ECHO` | 否 | `false` | 打印 SQL |

**认证**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `RP_ID` | 是 | — | 生产 `admin.example.com`，本地 `localhost` |
| `RP_NAME` | 否 | `qingci-web` | |
| `RP_ORIGIN` | 是 | — | 生产 `https://admin.example.com`，本地 `http://localhost:5173` |
| `SESSION_EXPIRE_DAYS` | 否 | `7` | |
| `TOTP_ISSUER` | 否 | `qingci-web` | |
| `FERNET_KEY` | 是 | — | TOTP secret 加密密钥 |

**搜索**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `MEILI_URL` | 是 | `http://127.0.0.1:7700` | |
| `MEILI_MASTER_KEY` | 是 | — | |
| `MEILI_ENABLED` | 否 | `true` | 关闭后降级为 LIKE |

**AI（可选）**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `AI_ENABLED` | 否 | `false` | |
| `AI_API_KEY` | 否 | — | |
| `AI_BASE_URL` | 否 | — | 兼容 OpenAI 协议 |
| `AI_MODEL` | 否 | — | |

**上传**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `UPLOAD_DIR` | 否 | `./uploads` | |
| `UPLOAD_MAX_SIZE_MB` | 否 | `10` | |
| `IMAGE_MAX_EDGE` | 否 | `1920` | |
| `IMAGE_QUALITY` | 否 | `80` | |
| `SNAPSHOT_RETAIN_DAYS` | 否 | `30` | |

**站点**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `SITE_DOMAIN` | 是 | — | 生产 `example.com`，本地 `localhost:5173` |
| `SITE_URL` | 否 | — | 生成考试分享链接 |

**CORS**：

| 变量 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `CORS_ORIGINS` | 否 | 本地默认 | 逗号分隔，生产填各子域名 |

提供 `.env.example` 含全部变量与注释；敏感值部署时生成；本地提供 `.env.dev`。

### 3.6 日志

- 使用 `loguru`，输出到 `logs/app.log`，按天切割，保留 30 天
- 同时输出控制台，1Panel 可查看
- 不单独做审计日志表。考试删除、评分等敏感操作在应用日志记录 `INFO`，含操作人、时间、对象 ID

### 3.7 备份与恢复

- MySQL：1Panel 计划任务每日凌晨 3 点备份，保留 14 份，存 `/www/backup/mysql/`
- 上传文件：每周备份一次 `uploads/` 到本地备份目录，保留 4 份
- 站点配置：随 MySQL 备份
- Meilisearch：不备份，可从 MySQL 全量重建
- 恢复流程写入 `docs/backup-restore.md`

### 3.8 缓存

- 用 `cachetools` 进程内缓存，不引入 Redis
- 站点配置缓存 5 分钟，更新时主动清除
- 首页数据缓存 1 分钟
- 博客列表缓存 30 秒
- 缓存 key 带版本号，更新即失效

### 3.9 通知

- 考试提交：后台仪表盘红点提示，不做邮件
- 待办到期：仪表盘提示，不做推送
- 人工评判完成：考生凭 token 可查，不主动通知
- 预留邮件接口，后续可接

### 3.10 错误页

- 前台、后台、考试端各自 404 页面
- 500 页面统一
- 考试 token 无效 / 过期 / 已结束 / 已提交，分别给出明确提示页

## 四、系统架构

### 4.1 分层架构

```
┌─────────────────────────────────────────────┐
│  前端 (Vue3 SPA)                              │
│  按子域名 / 路径加载不同路由组                 │
└────────────────┬────────────────────────────┘
                 │ HTTPS / JSON
┌────────────────▼────────────────────────────┐
│  1Panel OpenResty  子域名 → 127.0.0.1:8000    │
│  （host 网络，指宿主机端口，见 D51）           │
└────────────────┬────────────────────────────┘
                 │
┌────────────────▼────────────────────────────┐
│  FastAPI                                       │
│  ├─ 中间件层：域名分发 / 认证 / 日志            │
│  ├─ 路由层：按模块挂载                          │
│  ├─ 服务层：业务逻辑，模块间唯一调用入口        │
│  ├─ 仓储层：数据访问                            │
│  └─ 模型层：SQLAlchemy ORM                     │
└────────────────┬────────────────────────────┘
                 │
     ┌───────────┼───────────┐
     ▼           ▼           ▼
  MySQL     Meilisearch   AI API
```

### 4.2 后端模块划分

| 模块 | 路由前缀 | 可见性 | 职责 |
|---|---|---|---|
| `home` | `/api/home` | 前台 | 站点配置、关于、备案信息 |
| `auth` | `/api/auth` | 后台 | Passkey、TOTP、恢复码、会话 |
| `blog` | `/api/blog` | 前台 | 文章、分类、标签 |
| `share` | `/api/share` | 前台 | 动态、短内容、图片 |
| `workspace` | `/api/ws` | 后台 | 待办、笔记、AI 助手 |
| `exam` | `/api/exam` | 混合 | 题目、刷题、考试、判分、监控 |
| `search` | `/api/search` | 前台 | 聚合搜索 |
| `upload` | `/api/upload` | 混合 | 统一文件上传 |

模块间通过 service 层调用，不直接跨模块访问 repository 或 model。

### 4.3 项目目录结构

```
qingci-web/
├── backend/
│   ├── app/
│   │   ├── main.py
│   │   ├── core/                # config、database、security、dependencies、response、pagination
│   │   ├── modules/
│   │   │   ├── home/
│   │   │   ├── auth/
│   │   │   ├── blog/
│   │   │   ├── share/
│   │   │   ├── workspace/
│   │   │   ├── exam/
│   │   │   ├── search/
│   │   │   └── upload/
│   │   └── search/
│   ├── alembic/
│   ├── uploads/
│   ├── logs/
│   ├── .env
│   ├── requirements.txt
│   └── manager.sh        ← 仅本地开发，生产由 1Panel 容器接管
├── frontend/
│   ├── src/
│   ├── vite.config.ts
│   └── package.json
└── docs/
```

服务器上 `backend/` 的目录内容会挂载给 1Panel 的 Python 容器作为项目目录，
因此容器重建不会丢 `uploads/`、`logs/` 与 `.env`。

## 五、数据库设计

### 5.1 认证相关

**users**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| username | VARCHAR(64) UNIQUE | 单账号 |
| display_name | VARCHAR(64) | |
| created_at | DATETIME | |

**passkey_credentials**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| user_id | BIGINT FK | |
| credential_id | VARBINARY(255) UNIQUE | |
| public_key | BLOB | |
| sign_count | INT | |
| transports | VARCHAR(255) | |
| name | VARCHAR(64) | 设备别名 |
| created_at | DATETIME | |

**totp_secrets**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| user_id | BIGINT FK | |
| secret_encrypted | VARBINARY(255) | Fernet 加密 |
| confirmed | BOOLEAN | |
| created_at | DATETIME | |

**recovery_codes**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| user_id | BIGINT FK | |
| code_hash | VARCHAR(128) | bcrypt |
| used | BOOLEAN | |
| used_at | DATETIME | |

**sessions**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| user_id | BIGINT FK | |
| token_hash | VARCHAR(128) | SHA-256 |
| expires_at | DATETIME | |
| created_at | DATETIME | |

### 5.2 站点配置

**site_config**（单行）

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| site_name | VARCHAR(64) | |
| tagline | VARCHAR(255) | |
| hero_images | JSON | 首页大图 URL 数组 |
| about_content | TEXT | 关于页 Markdown |
| footer_text | VARCHAR(255) | |
| social_links | JSON | |
| icp_enabled | BOOLEAN | |
| icp_number | VARCHAR(64) | |
| icp_link | VARCHAR(255) | 默认 `https://beian.miit.gov.cn/` |
| police_enabled | BOOLEAN | |
| police_number | VARCHAR(64) | |
| police_link | VARCHAR(255) | |
| police_icon | VARCHAR(255) | |
| updated_at | DATETIME | |

### 5.3 博客模块

**posts**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| title | VARCHAR(255) | |
| slug | VARCHAR(255) UNIQUE | |
| summary | VARCHAR(500) | |
| content | LONGTEXT | Markdown |
| cover | VARCHAR(255) | |
| status | TINYINT | 0草稿 1发布 |
| published_at | DATETIME | |
| created_at / updated_at | DATETIME | |

**categories**：id、name、slug
**tags**：id、name、slug
**post_tags**：post_id、tag_id

### 5.4 分享模块

**shares**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| content | TEXT | |
| images | JSON | |
| mood | VARCHAR(32) | |
| created_at | DATETIME | |

### 5.5 工作台模块

**todos**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| title | VARCHAR(255) | |
| description | TEXT | |
| due_at | DATETIME | |
| priority | TINYINT | 0-3 |
| status | TINYINT | 0待办 1完成 2归档 |
| created_at / updated_at | DATETIME | |

**notes**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| content | TEXT | Markdown |
| tags | JSON | |
| created_at / updated_at | DATETIME | |

### 5.6 考试模块

**exams**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| title | VARCHAR(255) | |
| token | VARCHAR(32) UNIQUE | 可自定义 |
| mode | TINYINT | 1刷题 2考试 |
| duration_min | INT | |
| start_at / end_at | DATETIME | |
| status | TINYINT | 0未发布 1进行中 2已结束 |
| archived | BOOLEAN | |
| archived_at | DATETIME | |
| deleted_at | DATETIME | 软删除 |
| created_at | DATETIME | |

**exam_questions**（题目主表，不设独立题库）

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| exam_id | BIGINT FK | |
| order_no | INT | |
| type | TINYINT | 1单选 2多选 3判断 4填空 5代码 6简答 |
| stem | TEXT | |
| options | JSON | |
| answer | TEXT | 标准答案 |
| analysis | TEXT | |
| knowledge_tags | JSON | |
| score | DECIMAL(5,2) | |
| created_at | DATETIME | |

**exam_participants**：exam_id、name、student_no

**exam_submissions**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| exam_id | BIGINT FK | |
| participant_id | BIGINT FK | |
| started_at / submitted_at | DATETIME | |
| total_score | DECIMAL(6,2) | |
| status | TINYINT | 0进行中 1待评判 2已完成 |

**exam_answers**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| submission_id | BIGINT FK | |
| question_id | BIGINT FK | |
| user_answer | TEXT | |
| score | DECIMAL(5,2) | |
| auto_scored | BOOLEAN | |
| needs_manual_review | BOOLEAN | |
| reviewer_comment | TEXT | |
| time_spent_sec | INT | 前端记录 |

**exam_client_info**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| submission_id | BIGINT FK | |
| ip | VARCHAR(64) | |
| ip_region | VARCHAR(64) | 可选 |
| user_agent | VARCHAR(512) | |
| os_name / os_version | VARCHAR(64) | |
| browser_name / browser_version | VARCHAR(64) | |
| device_type | VARCHAR(32) | |
| screen | VARCHAR(32) | |
| pixel_ratio | DECIMAL(3,2) | |
| language | VARCHAR(32) | |
| timezone | VARCHAR(64) | |
| fingerprint | VARCHAR(128) | |
| created_at | DATETIME | |

**proctor_events**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| submission_id | BIGINT FK | |
| event_type | VARCHAR(32) | tab_hidden / window_blur / heartbeat / snapshot / screen_share_denied / screen_share_stopped / screen_share_unsupported |
| payload | JSON | |
| occurred_at | DATETIME | 前端时间 |
| server_at | DATETIME | 服务端时间 |

**proctor_snapshots**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| submission_id | BIGINT FK | |
| file_path | VARCHAR(255) | |
| file_size | INT | |
| captured_at | DATETIME | |
| ip | VARCHAR(64) | |

**exam_stats**

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| exam_id | BIGINT FK UNIQUE | |
| participant_count | INT | |
| submitted_count | INT | |
| avg_score | DECIMAL(6,2) | |
| median_score | DECIMAL(6,2) | |
| std_score | DECIMAL(6,2) | |
| max_score / min_score | DECIMAL(6,2) | |
| pass_rate | DECIMAL(5,2) | |
| score_distribution | JSON | |
| computed_at | DATETIME | |

**question_stats**（单场考试内）

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGINT PK | |
| exam_id | BIGINT FK | |
| question_id | BIGINT FK | |
| answered_count | INT | |
| correct_count | INT | |
| avg_score_rate | DECIMAL(5,2) | |
| discrimination | DECIMAL(5,2) | |
| computed_at | DATETIME | |

## 六、认证流程设计

### 6.1 首次初始化

1. 部署后访问 `admin.example.com/setup`（本地 `localhost:5173/admin/setup`）
2. 仅当 `users` 表为空时可访问，创建账号
3. 强制注册第一枚 Passkey，引导页提示"建议注册第二枚设备，防止丢失后无法登录"，可跳过
4. 引导绑定 TOTP，生成 8 组恢复码（仅显示一次）

### 6.2 登录流程

```
用户 → 输入用户名（或固定单账号直接进入）
     → Passkey 挑战（WebAuthn）
     → 验证成功
     → 若 TOTP 已绑定 → 要求输入 TOTP
     → 若 TOTP 未绑定 → 直接签发 session
     → 全部通过 → 下发 session cookie
```

**恢复码路径**：TOTP 环节可切换为"使用恢复码"，校验 bcrypt 哈希，标记已用。

**恢复码重新生成**：后台「安全设置」可重新生成一批（8 组），旧码立即作废，新码仅显示一次。

### 6.3 本地开发

- WebAuthn 要求 `RP_ID` 与访问域名一致，本地 `RP_ID=localhost`，`RP_ORIGIN=http://localhost:5173`
- 浏览器对 `localhost` 豁免 HTTPS 要求，可用 HTTP 测试 Passkey
- Cookie `Secure=false`

### 6.4 会话

- Session 存 MySQL，token 用 SHA-256 哈希入库
- Cookie `HttpOnly + Secure + SameSite=Lax`（本地 `Secure=false`）
- 有效期 7 天，滑动续期
- 后台路由 `Depends(require_auth)` 统一校验

### 6.5 权限边界

| 区域 | 访问要求 |
|---|---|
| 首页、博客、分享 | 公开 |
| 后台、考试管理、考试创建 | 登录 |
| 考试答题 | 凭 token 公开访问 |

## 七、首页模块设计

### 7.1 页面结构

```
┌─────────────────────────────────────────┐
│         全屏大图（背景，可轮播）           │
│         站点名称 / 一句话签名              │
│     [ 博客 ]  [ 分享 ]  [ 关于 ]           │
│         底部：版权 / ICP / 公安备案        │
└─────────────────────────────────────────┘
```

### 7.2 功能点

| 区块 | 内容 |
|---|---|
| 背景 | 全屏大图，多张轮播间隔 5–8 秒 |
| 主标题 | 站点名称或签名 |
| 副标题 | 一句话介绍 |
| 导航按钮 | 博客、分享、关于 |
| 关于 | 独立路由 `/about` 或弹层 |
| 底部 | 版权、ICP、公安备案、社交链接 |

### 7.3 API

| 方法 | 路径 | 用途 |
|---|---|---|
| GET | `/api/home/config` | 获取站点配置（公开） |
| PUT | `/api/home/config` | 更新（后台） |
| GET | `/api/home/about` | 关于内容 |

## 八、博客模块设计

### 8.1 定位

**博客是"作品"**：面向输出、沉淀、被检索。内容长期有效，会被反复阅读，是搜索的主要入口。

### 8.2 内容规则

| 维度 | 规则 |
|---|---|
| 写作动机 | 输出、沉淀、被检索 |
| 内容形态 | 长文、结构化、Markdown |
| 生命周期 | 长期有效 |
| 组织方式 | 分类 + 标签 + 归档 |
| 读者预期 | 来"读文章" |
| 检索价值 | 高 |
| 发布成本 | 高 |

**判定标准**：超过 300 字或需要 Markdown 结构的内容归博客。

### 8.3 技术实现

- 编辑器：Markdown 全功能，支持图片粘贴上传
- 前端展示：文章列表 + 详情页
- 组织：分类、标签、按年份归档
- 搜索：纳入 Meilisearch 索引
- RSS：输出
- SEO：`sitemap.xml`、`robots.txt`、meta、Open Graph
- 评论：可选开启

### 8.4 草稿与自动保存

- 编辑页每 30 秒自动保存草稿态
- 同时写 `localStorage`，防网络中断
- 关闭页面前若有未保存内容，浏览器提示

### 8.5 发布入口

后台"写文章"入口，与"发动态"分离。

## 九、生活分享模块设计

### 9.1 定位

**生活分享是"状态"**：面向记录、表达、当下情绪。时效性强，过后少回看，很少被搜。

### 9.2 内容规则

| 维度 | 规则 |
|---|---|
| 写作动机 | 记录、表达、当下情绪 |
| 内容形态 | 短文本、图片为主、碎片 |
| 生命周期 | 时效性强 |
| 组织方式 | 时间线流 |
| 读者预期 | 来"看你最近在干嘛" |
| 检索价值 | 低 |
| 发布成本 | 低 |

**判定标准**：配图为主、碎片记录、情绪表达的内容归分享。

### 9.3 技术实现

- 编辑器：简单文本框 + 图片上传
- 字数提示：超过 500 字提示"是否改为博客"
- 前端展示：时间线流、图片墙
- 搜索：默认不纳入索引，可选开关
- RSS：不输出
- 评论：可关闭

### 9.4 发布入口

后台"发动态"入口，与"写文章"分离。

### 9.5 边界固化手段

| 手段 | 博客 | 生活分享 |
|---|---|---|
| 字数提示 | 无限制 | 超过 500 字提示"是否改为博客" |
| 编辑器 | Markdown 全功能 | 简单文本框 + 图片上传 |
| 发布入口 | 后台"写文章" | 后台"发动态" |
| 前端展示 | 列表 + 详情页 | 时间线流 |
| 搜索 | 纳入索引 | 默认不纳入 |
| RSS | 输出 | 不输出 |
| 评论 | 可选 | 可关 |

### 9.6 数据库独立

`posts` 和 `shares` 两张独立表，不共用。查询模式、搜索索引、扩展方向均不同。

### 9.7 桥接机制

- **分享转博客**：某条分享可一键"转为博客草稿"，补充标题、分类后发布
- **博客摘要自动发分享**：新博客发布时，可选自动在 share 域发一条"我写了新文章：《xxx》+ 链接"

## 十、工作台模块设计

### 10.1 待办清单

- CRUD、优先级、截止时间、状态流转
- 支持自然语言输入（AI 可选）

### 10.2 快速笔记

- Markdown、`#标签` 自动归类
- 全局快捷键 `Ctrl+K` 唤起
- 每 30 秒自动保存

### 10.3 AI 助手（可选）

- 开关控制，后端 `AIService` 统一代理，前端不接触 key
- 用途：待办自然语言解析、笔记摘要/改写、写作助手
- `provider` 抽象接口，可换任意兼容 OpenAI 协议的模型

### 10.4 后台仪表盘

登录后进入 `/admin/dashboard`：

- 最近 5 篇文章（含草稿）
- 待办数量、今日到期数量
- 待评判考试列表（红点）
- 最近 5 条分享
- 快捷入口：写文章、发动态、创建考试、新建待办

## 十一、考试模块设计

### 11.1 两种模式对比

| 维度 | 刷题模式 | 考试模式 |
|---|---|---|
| 入口 | 后台创建，生成 token | 后台创建，生成 token 分享 |
| 题型 | 以客观题为主 | 全部题型 |
| 判分 | 实时判定 | 客观题即时，主观题人工 |
| 身份 | 无需登录 | 名单匹配（姓名+学号） |
| 时限 | 无 | 有 |
| 监控 | 不启用 | 切屏检测 + 屏幕抓拍 |
| 结果 | 即时反馈 + 解析 | 提交后进入评判流程 |

### 11.2 题目模型

不设独立题库。题目直接属于某场考试，存于 `exam_questions`，通过 JSON / Excel 模板一次性导入。不同考试的同名题目相互独立。

### 11.3 考试创建流程

```
1. 创建考试（标题、模式、时长、有效期、token 可自定义）
2. 从模板导入题目（JSON / Excel）到 exam_questions
3. 导入考生名单（CSV / Excel）到 exam_participants
4. 系统确认 token
5. 分享链接（生产）：exam.example.com/{token}
   分享链接（本地）：localhost:5173/exam/{token}
6. 考生访问 → 输入姓名/学号 → 校验名单 → 知情同意 → 开始答题
```

### 11.4 判分状态机

```
提交答卷
   │
   ├─ 单选/多选/判断 → 程序精确比对 → 立即出分
   │
   ├─ 填空/代码 → 精确比对
   │     ├─ 完全一致 → 满分
   │     └─ 不一致 → 标记 needs_manual_review
   │
   └─ 简答 → 一律标记 needs_manual_review
                    │
                    ▼
              submission.status = 1（待评判）
                    │
              后台人工评分
                    │
                    ▼
              status = 2（已完成）
                    │
                    ▼
        触发统计计算 → exam_stats / question_stats
                    │
                    ▼
        可导出 Excel / PDF / CSV / JSON
```

### 11.5 实时监控

**切屏检测**：前端监听 `visibilitychange`、`blur`、`focus`，用 `navigator.sendBeacon` 上报，避免页面切走丢包。

**屏幕抓拍**：

- 用 Screen Capture API：`navigator.mediaDevices.getDisplayMedia({ video: true })`
- 考生进入考试时请求屏幕共享权限
- 前端按随机间隔（60–180 秒）从共享流截帧
- canvas 缩放至 640×360，`toBlob('image/jpeg', 0.5)`，目标 ≤ 30KB，必要时降至 0.4/0.35
- 切屏事件触发后 3 秒内补抓一张
- 首次进入 30 秒抓第一张
- 单人单场上限 30 张

**降级处理**：

- 拒绝共享 → 记录 `screen_share_denied`，提示"未授权屏幕共享，监考将仅依赖切屏数据"，不阻断答题
- 共享中途停止 → `track.onended` 记录 `screen_share_stopped`，提示重新授权
- 浏览器不支持 → 记录 `screen_share_unsupported`，降级为仅切屏检测

**心跳**：前端每 15 秒上报在线状态和当前题号。

**实时面板**：后台 `/admin/exam/{id}/monitor`，轮询（10 秒）拉取。考生列表显示在线/离线/已提交，每人显示当前题号、已答题数、切屏次数、最近抓拍缩略图，异常排序。

### 11.6 环境信息采集

| 类别 | 字段 |
|---|---|
| 网络 | IP（从 `X-Forwarded-For` / `X-Real-IP` 取） |
| 系统 | OS 名称、版本 |
| 浏览器 | 名称、版本、内核 |
| 设备 | 类型、屏幕分辨率、像素比 |
| 语言 | `navigator.language` |
| 时区 | `Intl.DateTimeFormat().resolvedOptions().timeZone` |
| 指纹 | canvas 指纹 + 字体 hash（轻量，用于识别同一设备） |

前端用 `ua-parser-js` 解析后上报结构化数据，后端只存结果。

### 11.7 量化分析

**单场考试**：参考率、平均分、中位数、标准差、最高/最低分、分数段分布、及格率、各题正确率、各题平均得分率、知识点掌握度、区分度（高分组得分率 − 低分组得分率，各取 27%）。

**单考生**：总分、排名、百分位、逐题明细、知识点雷达、每题耗时、切屏次数、抓拍次数、评语。

不做跨考试维度分析。

### 11.8 导出

| 格式 | 内容 | 用途 |
|---|---|---|
| Excel（多 Sheet） | 总成绩 / 题目分析 / 知识点分析 / 行为异常 | 归档、上报 |
| CSV | 总成绩单 | 快速处理 |
| PDF | 单人成绩报告（含雷达图） | 发给考生 |
| JSON | 完整原始数据 | 二次分析 |

**Excel Sheet 结构**：

- Sheet1「总成绩」：学号、姓名、总分、排名、百分位、切屏次数、抓拍次数、提交时间
- Sheet2「题目分析」：题号、题型、满分、平均分、正确率、区分度
- Sheet3「知识点分析」：知识点、平均得分率、参考人数
- Sheet4「行为异常」：学号、姓名、切屏次数、抓拍图片链接、IP、浏览器、操作系统

大数据量导出用后台任务生成，完成后给下载链接。

### 11.9 归档与删除

| 操作 | 行为 | 可逆 |
|---|---|---|
| 归档 | `archived=true`，移入"已归档"分组 | ✅ |
| 删除 | `deleted_at=NOW()`，列表不显示 | ✅ |
| 彻底删除 | 物理删除全部关联数据与磁盘文件 | ❌ |

**彻底删除连带清理**：按顺序清理 `exam_answers` → `exam_submissions` → `exam_participants` → `exam_questions` → `exam_client_info` / `proctor_events` / `proctor_snapshots` → `exam_stats` / `question_stats` → 磁盘 `uploads/proctor/{exam_id}/` → `exams`。数据库用 `ON DELETE CASCADE`，磁盘文件由 service 层删除前单独清理。

**保护规则**：

- 有 `status=1（进行中）` 的考试禁止归档和删除
- 有 `status=1（待评判）` 提交时，删除需二次确认
- 彻底删除需输入考试标题确认

**后台列表分组**：

- 默认：`archived=false AND deleted_at IS NULL`
- 已归档：`archived=true AND deleted_at IS NULL`，可展开
- 回收站：`deleted_at IS NOT NULL`，可还原或彻底删除

### 11.10 防作弊基础措施

- 单 token 单次提交，提交后锁定
- 切屏次数、抓拍、IP、指纹多维记录
- 服务端记录开始时间，超时自动提交
- 同一学号重复进入提示
- 同一 IP / 指纹多学号，行为异常标记

### 11.11 隐私与合规

知情同意页文案：

> 本次考试将：
> 1. 记录页面切换、窗口失焦等行为
> 2. 请求屏幕共享权限，按随机间隔截取屏幕内容用于监考
> 3. 采集 IP、浏览器、操作系统等环境信息
>
> 截屏仅用于本次考试监考，考试结束后 30 天内自动删除。是否同意？

考生需勾选同意才能开始。

### 11.12 成绩可见性

- 考试结束后，考生凭原 token 可查看本人成绩与评语
- 不可查看他人，不可查看统计

### 11.13 前端页面

**考生端**：

- `/exam/:token/consent` 知情同意页
- `/exam/:token/answer` 答题页（含切屏监听、屏幕抓拍、心跳）
- `/exam/:token/submitted` 提交完成页
- `/exam/:token/result` 成绩查看页

**后台**：

- `/admin/exam` 考试列表（含归档、回收站）
- `/admin/exam/create` 创建考试
- `/admin/exam/:id/edit` 编辑
- `/admin/exam/:id/monitor` 实时监控面板
- `/admin/exam/:id/stats` 统计分析页（ECharts）
- `/admin/exam/:id/export` 导出中心
- `/admin/exam/:id/review` 人工评判页
- `/admin/exam/:id/report/:sid` 单人报告页

## 十二、搜索方案

**Meilisearch 索引**：

| 索引 | 内容 | 主要检索字段 |
|---|---|---|
| `posts` | 博客文章 | title、summary、content、tags |
| `questions` | 题目（按 exam_id 隔离） | stem、knowledge_tags |

生活分享默认不索引，可选开关。

**同步策略**：写入 MySQL 后 `BackgroundTasks` 异步推送，轮询 `/tasks/{taskUid}` 直到 `succeeded`；每日凌晨全量重建兜底。

**前端搜索**：`/api/search?q=xxx&type=post|question`，结果按类型分组。

## 十三、前端设计

### 13.1 项目结构

```
frontend/
├── src/
│   ├── api/
│   │   ├── client.ts
│   │   ├── auth.ts
│   │   ├── home.ts
│   │   ├── blog.ts
│   │   ├── share.ts
│   │   ├── workspace.ts
│   │   ├── exam.ts
│   │   ├── search.ts
│   │   └── upload.ts
│   ├── stores/
│   │   ├── auth.ts
│   │   ├── site.ts
│   │   ├── todo.ts
│   │   └── exam.ts
│   ├── router/
│   │   └── index.ts
│   ├── composables/
│   │   ├── usePasskey.ts
│   │   ├── useTOTP.ts
│   │   ├── useMarkdown.ts
│   │   ├── useScreenCapture.ts
│   │   └── useProctorReporter.ts
│   ├── views/
│   │   ├── home/
│   │   ├── blog/
│   │   ├── share/
│   │   ├── admin/
│   │   └── exam/
│   ├── components/
│   │   └── SiteFooter.vue
│   └── main.ts
├── vite.config.ts
└── package.json
```

### 13.2 路由分发

**生产**（按 `window.location.hostname`）：

- `www.*` → home
- `blog.*` → blog
- `share.*` → share
- `admin.*` → admin（含 auth 守卫）
- `exam.*` → exam（按 token 解析）

**本地**（按路径前缀）：

- `/` → home
- `/blog` → blog
- `/share` → share
- `/admin` → admin
- `/exam/:token` → exam

通过 `import.meta.env.DEV` 切换两套逻辑，生产与开发共用视图组件。

### 13.3 Vite 配置

```ts
export default defineConfig({
  server: {
    port: 5173,
    proxy: { '/api': { target: 'http://localhost:8000', changeOrigin: true } },
  },
})
```

### 13.4 代码规范

- `<script setup lang="ts">`
- 单文件超 250 行必须拆分
- API 调用一律走 `src/api/`，组件内不直接 axios
- 全局状态用 Pinia，局部用 `ref/reactive`

### 13.5 移动端

- 考试答题页必须移动端可用，响应式布局
- 前台博客、分享做基础响应式
- 后台以桌面为主

### 13.6 错误页

前台、后台、考试端各自 404；500 统一；考试 token 无效/过期/已结束/已提交分别提示。

## 十四、部署方案（1Panel）

### 14.1 环境准备

服务器上需要：

1. 1Panel 已装 MySQL 8.0+，新建库 `qingci_web`（utf8mb4 / utf8mb4_unicode_ci）
2. 1Panel 已装 OpenResty，网站功能可用
3. Meilisearch 二进制下载到 `/opt/meilisearch`，用 1Panel 进程守护管理（可选）

**不需要在宿主机上装 Python，也不需要建虚拟环境**：后端跑在 1Panel
「运行环境 → Python」创建的**容器**里（见 14.5）。

**服务器上不需要 Git，也不需要 Node**：代码以自包含压缩包的形式上传，
前端产物在开发机构建好一并带上去。

### 14.2 目录规划

```
/opt/qingci-web/
├── backend/              ← 挂载给 1Panel Python 容器作为项目目录
│   ├── app/
│   ├── alembic/
│   ├── .env              ← 部署脚本生成，手工填写（不进发布包）
│   ├── logs/             ← 运行产物
│   ├── uploads/          ← 用户上传（不进发布包，升级时需迁移）
│   ├── requirements.txt
│   ├── alembic.ini
│   └── manager.sh        ← 仅本地开发使用，生产由 Docker 接管
├── frontend/
│   └── dist/             ← 开发机构建好，随包带上来
├── deploy/openresty/
├── deploy.sh
└── release.sh
```

**没有 `.venv/`** —— 依赖装在容器镜像层里，由容器启动命令安装。

保留上一版目录（如 `/opt/qingci-web-prev`）用于秒级回滚。

### 14.3 发布包构建 `release.sh`（开发机）

开发机执行：跑门禁（后端 pytest + 前端 type-check/test）→ `npm run build` →
打包成 `release/qingci-web-<版本>-<时间戳>.tar.gz`，同时输出 `.sha256`
与固定名字的副本 `qingci-web-latest.tar.gz`。

包内排除：`.env`、`logs/`、`uploads/`、`.backups/`、`.venv/`、`node_modules/`、
`frontend/src`、`.git/`、`_smoke/`。
包内包含 `frontend/dist`（已构建）与 `BUILD-INFO.txt`（说明本次包的内容）。

### 14.4 服务器端部署 `deploy.sh`

服务器解包后执行。因为后端跑在容器里，脚本**只做宿主机侧的准备工作**：

并发锁 → 预检（工具链、`.env`、目录可写）→ 备份数据库（`.backups/`）→
创建 `logs/` 与 `uploads/` → 打印重启容器的命令。

**装依赖 / 跑迁移 / 起 uvicorn 都不由它做**，而在容器的启动命令里，
由 `docker restart` 触发重跑。

开关：`--first-run`（首次：生成 `.env` 模板）、`--no-backup`、
`--check-only`（只读检查，不改任何东西）。

### 14.5 后端运行环境（1Panel Python 容器）

1Panel 的「运行环境 → Python」不是安装系统解释器，而是**创建一个容器**。
在创建表单里这样填：

| 字段 | 值 |
|---|---|
| 名称 | `qingci-web` |
| 项目目录 | `/opt/qingci-web/backend` |
| 应用 / 版本 | Python / 3.12（3.11+ 均可） |
| 容器名称 | `qingci-web` |
| 端口 | `127.0.0.1:8000` → 容器 `8000`（**必须**，OpenResty 是 host 网络，反代走宿主机这个端口） |
| 环境变量 | 留空（配置统一走 `backend/.env`） |
| 挂载 | 不需要额外配（项目目录已挂载宿主目录） |

> 容器内看到的路径是 `/app/...`（1Panel 把宿主项目目录挂到 `/app` 并以此为工作目录），
> 对应宿主的 `/opt/qingci-web/backend/...`，**不是配置错误**。

启动命令（三步串联，容器每次重建都会自动重跑；`-i` 为国内镜像源，见 D51）：

```bash
pip install --no-cache-dir -i https://pypi.tuna.tsinghua.edu.cn/simple -r requirements.txt \
  && alembic upgrade head \
  && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
```

三个关键点：

- `&&` 串联：装依赖失败就不该继续跑迁移和服务
- `--host 0.0.0.0`：容器内绑 `127.0.0.1` 的话宿主机的端口转发进不来
- `--workers 2`：挑战走 `StatelessChallengeStore`（签名无状态），跨 worker 不丢

**端口必须映射 `127.0.0.1:8000`，但不要映射成 `0.0.0.0:8000`**：
1Panel 的 OpenResty 是 **host 网络**，反代写的 `127.0.0.1:8000` 就是**宿主机**端口，
所以**这条映射不能省**（省了 → 宿主机 8000 无人监听 → 反代全部 502）。
而绑定地址若是 `0.0.0.0`，会绕过 OpenResty 的 `/uploads/proctor/` 拒绝规则，
考生屏幕截图变成公网可直接下载。

**容器内 `127.0.0.1` 是容器自己**：`.env` 里 `DATABASE_URL` 的主机位要填
**MySQL 容器的 IP**（1Panel「容器」列表的「IP 地址」列，形如 `172.18.0.2`；
用容器名也行）。`host.docker.internal` 是 Docker Desktop 的写法，1Panel 的
Linux 环境没有内置解析，填了同样连不上。

> **两条链路，两种结论，别混**：
> · `后端容器 → MySQL 容器`：`.env` 的 `DATABASE_URL` **不能**填 `127.0.0.1`（容器内它是自己）；
> · `OpenResty(host 网络) → 后端容器`：反代**就是要**填 `127.0.0.1:8000`（宿主回环 + 端口映射）。
> 判断依据始终是「**谁发起连接、在哪个网络命名空间里**」。

**部署路径用 `/opt/qingci-web`**：容器的「项目目录」填 `/opt/qingci-web/backend`，
与宿主机上的解包路径一致。

`manager.sh` 保留给本地开发：生产的启停、开机自启、日志分别归 1Panel、
容器自启策略、`docker logs`。`logs/app.log` 仍由 loguru 写在挂载目录里，
`logs/manager.log` 在生产不再出现（那是 shell 重定向产物）。

### 14.6 反向代理（1Panel 面板配置）

在 1Panel「网站」中为每个域名创建站点，类型选「反向代理」，目标 `http://127.0.0.1:8000`。证书一键申请 Let's Encrypt 自动续期。

> **为什么 `127.0.0.1:8000` 成立**：1Panel 的 OpenResty 使用 **host 网络**，与宿主机共用
> 网络命名空间，因此这里写的 `127.0.0.1` 就是**宿主机**的回环地址。
> **前提是后端容器做了端口映射** `127.0.0.1:8000 → 8000`（见 D51 / `docs/deploy-guide.md` 第 10 步）；
> 没映射则宿主机 8000 无人监听 → 反代 502。
>
> （对照：`.env` 的 `DATABASE_URL` **不能**填 `127.0.0.1`，因为那是从**后端容器内部**
> 发起连接，容器里的 `127.0.0.1` 是容器自己。判断依据是「谁发起连接、在哪个网络命名空间」。）

| 站点域名 | 类型 | 目标 |
|---|---|---|
| `example.com` | 重定向 | `https://www.example.com` |
| `www.example.com` | 反向代理 | `http://127.0.0.1:8000` |
| `blog.example.com` | 反向代理 | `http://127.0.0.1:8000` |
| `share.example.com` | 反向代理 | `http://127.0.0.1:8000` |
| `admin.example.com` | 反向代理 | `http://127.0.0.1:8000` |
| `exam.example.com` | 反向代理 | `http://127.0.0.1:8000` |

六个子域名服务**同一份**前端产物，前端按 `window.location.hostname` 分发路由，
因此不需要为每个子域名单独构建。

静态资源 `/uploads` 由 1Panel 站点配置静态目录直服，`/api` 转发后端。
HTTPS、gzip、HTTP/2 由 1Panel 托管。

配置模板见 `deploy/openresty/`（`qingci-locations.conf` 为站点 include 片段，
`qingci-web.conf.example` 为完整 server 块示例）。

### 14.7 首次部署初始化

1. 解包发布包到 `/opt/qingci-web`
2. 在 1Panel 创建 Python 运行环境容器（14.5 的字段与启动命令）
3. `./deploy.sh --first-run` 生成 `backend/.env` 模板，按提示填写必填项
4. `docker restart qingci-web`：容器自动装依赖、建库表、起服务
5. 访问 `/admin/setup` 创建账号
6. 写入默认 `site_config`

完整教程见 `docs/deploy-guide.md`，上线自检见 `docs/launch-checklist.md`。

## 十五、开发阶段规划

| 阶段 | 内容 | 产出 |
|---|---|---|
| P0 骨架 | FastAPI 项目结构、分层、MySQL 连接、迁移、统一响应、分页、配置 | 可运行空壳 |
| P1 认证 | users 初始化、Passkey 注册登录、TOTP、恢复码、会话 | 可登录后台 |
| P2 首页与站点设置 | 站点配置、关于、备案信息、页脚 | 首页可用 |
| P3 博客 | posts CRUD、前台展示、Markdown、SEO、自动保存 | 博客可用 |
| P4 分享 | shares CRUD、前台时间线、边界提示、桥接 | 分享可用 |
| P5 工作台 | todos、notes、AI 服务骨架、仪表盘 | 工作台可用 |
| P6 考试 | 题目导入、刷题、考试创建、token 分享、判分、人工评判、归档删除 | 考试闭环 |
| P7 监控与分析 | 切屏、屏幕抓拍、环境采集、实时面板、统计分析、导出 | 监控闭环 |
| P8 搜索 | Meilisearch 集成、聚合搜索 | 全站可搜 |
| P9 AI | 待办解析、笔记摘要、写作助手 | AI 可选启用 |
| P10 部署 | 反向代理、启动脚本、备份、文档 | 上线 |

## 十六、风险与权衡

| 风险点 | 说明 | 应对 |
|---|---|---|
| Passkey + TOTP 冗余 | Passkey 已是多因素 | 保留，TOTP 环节可用恢复码绕过 |
| 单账号无注册 | 忘记全部凭证锁死 | 恢复码 + 数据库直改双保险 |
| MySQL 中文全文检索弱 | 无原生分词 | 交给 Meilisearch |
| 考试主观题判分 | 依赖人工 | 后台"待评判"列表集中处理 |
| 单点部署 | 无高可用 | 个人站点可接受，备份优先 |
| 前端多域名单 SPA | 首次加载需判断 host | 路由懒加载 |
| 博客与分享边界模糊 | 内容趋同 | 字数提示、编辑器差异、发布入口分离 |
| 屏幕共享被拒 | 考生拒绝授权 | 降级为仅切屏检测，异常标记 |
| 屏幕抓拍隐私 | 可能含敏感信息 | 知情同意 + 鉴权访问 + 30 天清理 |
| 抓拍存储增长 | 单场多人多次 | 压缩到 KB 级 + 定期清理 |
| 实时面板性能 | 轮询频率 | 10 秒间隔，个人站点够用 |
| 统计计算耗时 | 大考试提交多 | 后台任务 + 快照表缓存 |

### 未决点处理

| 问题 | 决定 |
|---|---|
| Passkey 是否强制两枚 | 不强制，引导页建议注册第二枚 |
| 恢复码用完后 | 后台可重新生成，旧的作废 |
| 考试 token 是否可自定义 | 支持，默认随机 **20** 位（8–32 可自定义），需校验唯一 |
| 抓拍是否刷题模式启用 | 仅考试模式启用 |
| 人工评判协作 | 单账号，不做协作 |
| 成绩对考生可见性 | 考试结束后凭 token 可查本人成绩与评语 |
| 站点是否需访问密码 | 首页、博客、分享公开；后台需登录；考试凭 token 访问 |

## 十七、其他规范

### 17.1 测试

- 后端 `pytest` + `httpx`，覆盖认证、考试判分、上传
- 前端 `Vitest`，覆盖关键 composable 和判分展示
- 考试判分逻辑必须有单测

### 17.2 代码规范

- 后端：`ruff` + `black` + `mypy`
- 前端：`ESLint` + `Prettier`
- Git：Conventional Commits，主分支 `main`，功能分支 `feat/*`

### 17.3 依赖锁定

- 后端 `requirements.txt` 用 `pip-tools` 生成 `requirements.txt` + `requirements-dev.txt`
- 前端 `package-lock.json` 提交
- README 声明 Python 3.11+、Node 20+

### 17.4 文档

- `README.md`：项目说明、本地启动、部署
- `docs/database.md`：表结构说明
- `docs/dev-guide.md`：开发约定、目录说明、提交规范
- `docs/backup-restore.md`：备份与恢复
- API 文档由 FastAPI `/docs` 提供

## 十八、后续可扩展方向

- 图片存储接入对象存储（1Panel 支持的 S3 兼容服务）
- 博客 RSS、`sitemap.xml` 已有规划，可加 JSON Feed
- 考试结果导出增加图表版 PDF
- 错题本与艾宾浩斯复习计划（仅刷题模式）
- 移动端 PWA 支持
- Webhook 通知（考试提交、待办到期）
- 访问统计接入 Umami 或自建
- 暗色模式

---

## 附录 A：实现偏差记录

本附录记录实现阶段对本文档的偏离。按本文档开头的约定，变更需先记录再落地。

| 编号 | 位置 | 规划书原文 | 实际实现 | 原因 |
|---|---|---|---|---|
| D1 | 二、技术选型 / 认证 | `fastapi-passkeys + two-fast-auth` | `fastapi-passkeys` + `pyotp` | `two-fast-auth` 是面向 `fastapi-users` 的中间件，与本项目自建的单账号 + 会话模型不匹配；且自 2025-02 起未再更新。TOTP 逻辑简单，直接用 `pyotp` 可完全掌控 Fernet 加密存储、恢复码兜底、可解绑等本文档要求的行为 |
| D2 | 5.1 `passkey_credentials` | 仅列 8 个字段 | 额外增加 `aaguid`、`backup_eligible`、`backup_state`、`is_discoverable`、`attestation_fmt`、`last_used_at` | WebAuthn 注册校验会产生这些数据，不落库则丢失；克隆检测与设备同步状态判断也依赖它们 |
| D3 | 6.x 认证端点 | 未列出解绑 TOTP | 新增 `POST /api/auth/totp/disable` | 没有解绑入口则 TOTP 一旦绑定无法重绑，且恢复码无法作废 |
| D4 | 3.1 统一响应 | 失败体为 `{code, message, detail}` | 失败体固定含 `data: null`，`detail` 仅在非空时输出 | `data` 恒存在便于前端统一处理；本文档同节亦写明「`data` 失败时为 `null`」 |
| D5 | 11.13 前端页面 | 后台路径为 `/admin/exam` 等 | 未变；P1 仅新增认证端点，前端页面属 P2 起 | 本阶段不涉及前端 |
| D6 | 5.3 博客表结构 | 定义了 `categories` 表，但未给出 posts 与 categories 的关联字段 | `posts` 增加 `category_id`（可空，`ON DELETE SET NULL`），即「一篇文章属于一个分类」 | §8.2/§8.3 把「分类」列为组织维度，缺关联字段则分类无法使用。按常见博客语义取一对多，而非多对多 |
| D7 | 3.4 上传 scene | 列出 6 个 scene | P3 实现 4 个（blog_cover / blog_image / share_image / beian_icon）；`exam_import` 与 `proctor_snapshot` 留待 P6/P7 | 后两者需要 `exam_id` / `submission_id` 参与落盘路径，属考试模块职责；提前实现会是无调用方的死代码 |
| D8 | 3.4 上传处理 | 「图片类：统一转 WebP 并压缩」 | 动图 GIF 尝试转动图 WebP，**转换失败则回退原样保存** | 动画 WebP 编码存在丢帧/时长失真的风险，回退可保证动图不损坏；静态图仍严格转 WebP |
| D9 | 8.3 SEO | 列出 sitemap.xml / robots.txt / meta / Open Graph | 一致；meta 与 OG 由前端在路由进入时动态写入 | 本项目为 SPA，无 SSR，故 meta 只能在客户端设置 |
| D10 | 6.x 认证前端 | 13.1 列出 `usePasskey.ts` / `useTOTP.ts` | **已实现**（`usePasskey.ts` + 登录页 + 初始化引导 + 安全设置 + 后台路由守卫）；TOTP 部分并入 `TotpBindPanel.vue` 与登录页，未单独建 `useTOTP.ts` | 认证前端是 P1 的遗留部分，于 P3 之后补齐；已用浏览器端虚拟认证器完成全链路 E2E 验证 |
| D11 | 9.7 桥接机制 | 未规定端点归属与触发时机 | 「分享转博客草稿」端点为 `POST /api/blog/admin/posts/from-share`（放在博客模块）；自动分享仅在**首次发布**触发（判据 `published_at IS NULL`） | 两端都放博客侧可让依赖方向保持单向 `blog → share`，避免循环导入；「转草稿后再发布」不应重复发动态刷屏 |
| D12 | 9.5 边界固化 | 「超过 500 字提示是否改为博客」 | 实现为前端提示 + 「改为博客」一键交接（sessionStorage），后端不拒绝长内容 | 规划书原文是「提示」而非硬限制；把它做成可一键切换的动线，比只弹一句提示更有效 |
| D13 | 10.3 AI 助手 | 「`provider` 抽象接口，可换任意兼容 OpenAI 协议的模型」 | 实现为 `AIProvider` Protocol + `OpenAICompatibleProvider`；`AI_ENABLED=false` 时不构造 provider，端点返回业务码 32003 | 开关关闭时不应有任何外部依赖被触达；测试用注入的假 provider，不发起真实请求 |
| D14 | 10.4 「今日到期」 | 未定义「今日」的时区口径 | 由前端传 `tz_offset_minutes`，服务端换算成 UTC 日区间；不传按 UTC 解释 | 数据库统一存 UTC，但「今日」是用户本地日历日；服务端无法自行推断客户端时区 |
| D15 | 11.4 判分状态机 | 「填空/代码 不一致 → 标记 needs_manual_review」 | 一致，但**空作答一律自动记 0 且不进人工队列**（含简答） | 空作答没有可评判的内容，转人工只会污染待评判列表；非空的近似答案仍转人工以留出部分给分空间 |
| D16 | 15 阶段规划 | P6 为一整相 | 拆为 **P6a 题库与刷题**、**P6b 考试模式与判分**（均已完成） | P6 体量最大，一次交付难以独立验证；拆分后每步都有可运行的闭环 |
| D17 | 11.3 / 11.10 考生身份 | 仅说明「凭 token 公开访问」「单 token 单次提交」 | 答卷下发 HMAC 签名的 `submission_token`（含 submission_id 与 exam_id），保存与提交都需携带 | submission_id 是自增数字，只传它可被枚举，考生能提交别人的卷子 |
| D18 | 11.10 超时自动提交 | 「服务端记录开始时间，超时自动提交」 | 无后台调度器，采用**惰性判定**：超时在下一次交互（保存/提交/查成绩）时触发；前端倒计时到点也会主动提交 | 项目不引入定时任务组件；两条路径互补，且不依赖前端（前端可被篡改） |
| D19 | 3.4 上传 scene | `proctor_snapshot` 限 `jpg`，落盘名为 `{timestamp}.jpg` | 允许 `jpg/jpeg/png/webp`（前端固定发 JPEG），落盘名用 **32 位 UUID**，与其余 scene 一致 | 时间戳文件名可被枚举且同秒会撞名；UUID 既不可猜又统一了命名约定。放宽扩展名是因为「内容才是判据」——位图一律交给 Pillow 实际打开并重编码为 WebP |
| D20 | 11.5 抓拍访问 | 「静态文件由 OpenResty 直服 `/uploads`；抓拍访问需鉴权，走 `/api/exam/snapshot/{id}`」 | 端点落在考试命名空间：`GET /api/exam/proctor/snapshots/{id}/file`；**应用层额外注册一条 `/uploads/proctor/**` → 404 的拦截路由**；生产 OpenResty 需同步加 `location ^~ /uploads/proctor/ { return 404; }` | 原文的「直服 /uploads」与「抓拍需鉴权」直接冲突——只要 OpenResty 直服整个 `/uploads`，抓拍就是公开可下载的。应用层拦截保证开发环境与未配置 OpenResty 时也不泄露；OpenResty 那条规则是生产环境的必要补充 |
| D21 | 5.6 抓拍质量 | 「质量 0.5，必要时降至 0.4/0.35」 | 实现为质量阶梯 `(50, 40, 35)` + 30KB 目标；**整条阶梯都超限时保留末位结果照常入库，不拒收** | 实测纯噪点图（理论最坏情况）降到 0.35 仍有 58KB，30KB 物理上不可达。拒收会直接丢掉监考证据，与「宁可体积略大也不能丢帧」的取舍不符；真实屏幕（白底黑字）在首档 0.5 即 ~2KB，远低于目标 |
| D22 | 11.6 环境信息 | 网络类别含 `ip_region` | 字段保留，**恒定写入 `NULL`** | 需要外部 IP 地理库（离线库或付费 API），当前未选定供应商；写入假值比留空更糟。已在 `docs/dev-guide.md` 标注为待接入项 |
| D23 | 11.5 心跳与在线判定 | 「前端每 15 秒上报在线状态和当前题号」 | 补充服务端判定规则：**距最近心跳超过 3 个周期（45 秒）即判离线**；且答卷状态优先于在线状态（已提交一律显示「已提交」而非「离线」） | 原文只规定了上报频率，没规定「多久算离线」。阈值必须由服务端定（前端时间可篡改）；交卷后前端即停发心跳，若仍按心跳判在线，面板会把已交卷考生显示成离线，属误导 |
| D24 | 15 阶段规划 | P7 为一整相 | 拆为 **P7a 监控闭环**（已完成）与 **P7b 统计与导出** | 与 D16 同理：P7 含监控与量化分析两条独立链路，一次交付难以独立验证 |
| D25 | 11.7 及格率 | 要求给出「及格率」，但全篇未定义及格线来自哪里（`exams` 表也没有该字段） | 新增 `exams.pass_score` DECIMAL(6,2) NULL；**缺省按卷面满分的 60%** 计算，可逐场覆盖 | 及格率没有及格线就是无意义的数字。60% 是国内考试通行约定，做成可配置字段比硬编码更诚实，也避免「想改就得改代码」 |
| D26 | 11.7 统计口径与时机 | 定义了 `exam_stats` / `question_stats` 两表，但未说明：待评判答卷是否计入、何时计算 | **待评判答卷计入**并额外暴露 `pending_review_count`（前端提示「暂定值」）；**每次查询实时计算并 upsert 快照** | ①排除待评判会静默丢掉真实数据，排除与计入都需明说，选计入 + 提示更透明。②「重新评分」不会改动 `submitted_at`，任何基于时间戳的过期判定都会漏判，因此不做「快照 + 过期重算」，直接实时算——班级规模下成本可忽略 |
| D27 | 11.7 知识点掌握度 | 列为指标，但 `exam_stats` 没有对应列 | **不落库**，随每次统计计算返回 | 为它单独加列/加表收益极低；掌握度是派生视图，源数据（题目标签 + 作答得分）都在，随时可算 |
| D28 | 11.7 分数段分布 / 区分度 | 只写「分数段分布」「高分组 − 低分组，各取 27%」，未定义分段与分组人数 | 分数段按**得分率**固定 5 档（＜60 / 60–69 / 70–79 / 80–89 / ≥90），**与及格线解耦**；分组人数取 `ceil(n × 27%)`，人数不足时退化为各取一半，`n < 2` 不给区分度 | 分数段是分布描述，若跟着可自定义的及格线漂移，两次统计就没法比。分组人数必须定义边界行为，否则小班（n=2）会出现高低组重叠、区分度变成自己减自己 |
| D29 | 11.10 同一 IP / 指纹多学号 | 「行为异常标记」 | **只标记不判定**，并区分两级：共用出口 IP（机房常态，仅记录）与「同一 IP **且**同一指纹」（同一台设备换学号登录，单独强调） | 一个出口 IP 下几十个学号完全正常，把它当异常会产生大量噪声、掩盖真信号。IP + 指纹同时相同才具备指向性 |
| D30 | 15 阶段规划 | 11.8 导出与 11.9 彻底删除同属 P7 | 顺延为 **P7c 导出与彻底删除**（已完成） | 导出与彻底删除共用「遍历一场考试的全部数据」这套装配逻辑，放一起实现可少写一遍；但两者体量都不小，与统计分开验证更稳 |
| D31 | 11.8 「大数据量导出用后台任务生成」 | 后台任务 + 下载链接 | **同步生成、直接返回字节流** | 本项目的考试规模是班级级（几十人 × 几十题），生成 Excel/CSV/JSON 都在几十毫秒量级，引入任务队列 + 临时文件 + 链接过期只会平添一套要维护的机制。规模真的上去时再改 |
| D32 | 11.8 Excel Sheet4 列 | 学号、姓名、切屏次数、抓拍图片链接、IP、浏览器、操作系统（7 列） | **扩充为 10 列**，追加「失焦次数」「异常合计」「设备指纹」 | 「行为异常」表若只有切屏次数，看不出失焦与指纹维度的问题；这三项在监控面板里本来就有，导出时丢掉会让表格与面板口径不一致 |
| D33 | 11.9 彻底删除的前置条件 | 只写「需输入考试标题确认」 | **额外要求考试已在回收站**（`deleted_at IS NOT NULL`） | 否则「彻底删除」就是随手可点的按钮，误操作的代价是整场考试数据消失。两步走（先软删、可还原）才让「输入标题」这道闸门有意义 |
| D34 | 11.9 回收站中的考试 | 未说明能否查看统计与导出 | **导出允许、统计与单人报告不允许**（回收站里的一律 404） | 「先软删 → 导出留底 → 确认无误再彻底删」正是两步删除的正常用法，若导出也按「已删除即不存在」处理，用户就没机会在删之前留一份底；而统计页与报告是实时工作视图，已删除的不该再出现在工作流里 |
| D35 | 11.8 PDF 中文字体 | 未规定 | 用 reportlab 内置的 Adobe CID 字体 `STSong-Light`，**不随包附带字体文件** | 内置的 Helvetica 系列不含汉字，直接画中文会变成黑块；而附带一份 Noto Sans SC 是几 MB 的二进制资源，为一份报告不值得。CID 字体还自带 ToUnicode 映射，因此测试能把中文抽回来做断言 |
| D36 | 十二章 索引同步 | 「写入 MySQL 后 `BackgroundTasks` 异步推送」 | 一致；但**搜索模块直接读各域的 repository**（只读）来构造索引文档 | 「文档形状」的知识必须集中在一处，拆到三个域里会让每个域都要知道索引字段与过滤属性。这里不调用任何 service，因而不触发业务逻辑、不写数据，是对「模块间只经 service 调用」的一处有意例外 |
| D37 | 十二章 题目索引 | 「题目（按 exam_id 隔离）」，`/api/search?q=xxx&type=post\|question` | **`type=question` 必须带 `exam_token`**，且校验该考试处于开放状态；`type=all` 时题目是「给了 token 才搜」的附加项 | 考题在开考前是保密的。若允许跨考试检索，任何人都能把别人的卷子搜出来；校验复用考生入口，保证「未开放就搜不到」与考生端口径一致 |
| D38 | 十二章 同步策略 | 「轮询 `/tasks/{taskUid}` 直到 succeeded」 | 一致：推送后**在后台任务内**轮询（最长 3 秒），设置更新同样等任务落地；状态查询用引擎自己的 `/tasks`，不维护本地任务表 | 自建任务表要处理持久化、清理与重启恢复，而 Meilisearch 本身就是任务的权威来源。后台任务内等待不会阻塞响应 |
| D39 | 十二章 「每日凌晨全量重建兜底」 | 定时全量重建 | 提供 `POST /api/search/rebuild`（同步执行并返回各索引文档数），**由 1Panel 定时任务在凌晨调用**；项目不引入调度组件 | 与「无后台调度器」的既有约定一致（见 D18）。端点同步执行是为了让调用方知道这次到底成功没有——改成后台任务就只能看到「已提交」 |
| D40 | 10.1 / 10.3 AI 助手 | 「待办自然语言解析」「笔记摘要/改写」，未说明交互细节 | ①**AI 未启用时整个入口不渲染**（判断放在组件内部，不靠调用方加 `v-if`）；②解析结果**只预填表单、不直接落库**；③摘要/改写**先展示结果再由用户决定应用**，且应用落点按场景区分（笔记→插入正文开头，文章→填入摘要字段） | ①「点了才发现不能用」是最差的交互，而调用方总会忘记加守卫；②AI 对时间与优先级的理解并不可靠，让用户扫一眼再点「添加」比事后去列表里改便宜得多；③AI 输出不可控，直接覆盖用户正文不可接受 |
| D41 | 3.1 统一响应 | 「`detail` 可选，生产环境可关闭」 | 新增 `EXPOSE_ERROR_DETAIL` 开关，**留空则跟随环境**（开发开、生产关）；同时新增 `API_DOCS_ENABLED`，生产默认关闭 `/docs` 与 `/openapi.json` | 原文只说「可关闭」没给默认值。字段名与校验原因能帮攻击者推断内部结构，完整 schema 更是一份免费的内部说明，因此生产默认关；服务端日志始终记全，排障不受影响。两项都可用环境变量显式打开 |
| D42 | 14.4 部署流程 | 提到 `deploy.sh` 但未展开 | 实现为：加锁 → 预检 → **迁移前自动备份**（并校验 `Dump completed`）→ 建 `logs/` 与 `uploads/` → 提示重启容器；任一环节失败即中止。**不装依赖、不跑迁移、不启停服务**——那三件事在容器启动命令里 | 部署脚本最怕「前半段成功、后半段失败」。自动备份是因为迁移是唯一可能造成不可逆数据变更的步骤，而 `mysqldump` 失败时会留下半截文件，所以额外校验完成标记。后端跑在容器里之后，宿主机脚本再多做依赖与迁移只会与容器启动命令重复（且宿主上根本没有 Python） |
| D43 | 14.3 `manager.sh` | 示例脚本硬编码 `/opt/...`，无健康检查 | 目录按脚本位置推导（可环境变量覆盖）、**启动后轮询健康检查**、新增 `logs`/`health` 子命令；stdout 与 loguru 的日志分文件。生产改用 1Panel Python 容器后，该脚本转为本地开发工具 | 硬编码路径让脚本换部署位置就失效、也无法本地验证。只报告「进程起来了」不够——配置错误、端口被占都会让进程活着但不服务。stdout 与 loguru 写同一文件会交错，且 loguru 轮转改名后 shell 仍握着旧 inode，日志看似消失。生产改容器是因为用户的实际环境就是 1Panel，而 1Panel 的「Python 运行环境」本身就是一个容器 |
| D51 | 14.1 / 14.4 / 14.6 后端运行方式 | 规划书写「服务器安装 Python 3.11+，仅需 `python3 -m venv` 可用」 | 改为 **1Panel Python 运行环境容器**：项目目录挂载宿主 `/opt/qingci-web/backend`，启动命令串「`pip install -i <清华源> -r requirements.txt` → `alembic upgrade head` → `uvicorn --host 0.0.0.0 --port 8000 --workers 2`」，代码更新靠 `docker restart` | 用户贴出 1Panel 运行环境界面确认实际是**创建容器**而非装系统解释器。连带四处调整：①`DATABASE_URL` 主机位填 **MySQL 容器的 IP**（1Panel 的 MySQL 也是容器，`172.18.x` 网段；`127.0.0.1` 是后端容器自身，`host.docker.internal` 只对 Docker Desktop 有效）；②端口**必须**映射 `127.0.0.1:8000`（不可映射 `0.0.0.0:8000`，会绕过 OpenResty 的抓拍拒绝规则）——1Panel 的 OpenResty 是 **host 网络**，反代写的 `127.0.0.1:8000` 就是宿主机端口，没映射则反代 502；③`manager.sh` 的启停/自启/日志职责分别归 1Panel、容器自启策略、`docker logs`；④pip 加国内镜像源，否则容器内从 pypi.org 拉包要等数分钟甚至超时 |
| D52 | 14.1 容器内路径 | — | 1Panel 的 Python 镜像把宿主项目目录挂到容器 **`/app`** 并以此为工作目录，因此 `docker logs` 的回溯路径是 `/app/alembic/env.py`、`/app/app/core/config.py`，对应宿主 `/opt/qingci-web/backend/...` | 这是排查时的**易误判点**：看到 `/app` 容易以为「项目目录没填对、用的镜像层代码」。实测证据：日志里 `pip install -r requirements.txt` 成功（说明工作目录里确有本项目文件），说明 `/app` 就是挂载结果。已在 `docs/deploy-guide.md` 第 10 步写明「`/app` 是正常的」 |
| D53 | 6.x 会话管理 | 规划书未提「已登录设备」的管理界面，安全页只有「退出登录」一个按钮 | 新增**已登录设备列表**：`sessions` 表加 `user_agent` / `ip_address` / `last_seen_at`（迁移 `e41d6201aeb1`），登录时记录设备信息；新增 `GET /auth/sessions` 与 `DELETE /auth/sessions/{id}`；安全页的「会话」区块改为设备列表，当前设备打徽章且不提供撤销按钮 | 单账号站也会多设备登录（电脑 + 手机），出问题时需要能单独踢掉一台。几个设计点：①三个字段都可空，以兼容加字段之前已存在的会话行；②`last_seen_at` 的写入做 **5 分钟节流**，否则每个请求都要 UPDATE 一次；③IP 取自反代写入的 `X-Real-IP`（后端在容器里，`request.client.host` 只会是反代自己），**只用于展示、不参与任何鉴权判断**；④**禁止撤销当前会话**（应走登出），否则用户点一下就把自己踢下线 |

| D54 | 6.x 已登录设备的设备名 | 11.6 只要求采集「浏览器：名称、版本、内核」，未规定设备列表该怎么显示 | 「已登录设备」的设备名由前端 `utils/device.ts` 解析 UA，判据是**品牌优先于内核**：①先判 20 余个浏览器品牌标识（一律加 `i`，且同一品牌在不同平台的标识都写上：`EdgiOS/` `OPiOS/` `FxiOS/` `CriOS/`，夸克移动版 `Quark/` / **PC 版 `QuarkPC/`**）；②再判应用内浏览器（微信 / QQ / 钉钉 / 微博 / 支付宝 / 飞书）；③再判 `; wv` → 「应用内浏览器」；④鸿蒙无品牌标识时给「鸿蒙浏览器」；⑤**最后**才用 `Chrome/` / `Safari/` 兜底。另在设备名上挂 `title`，悬停可看到**原始 UA** | 用户反馈「显示的是浏览器的**内核**，不是浏览器」。`Chrome/`、`Safari/` 是内核标识而非品牌——华为、QQ、360、夸克都基于 Chromium，UA 里一律带 `Chrome/`；iOS 上的 Edge/Opera 连 `Chrome/` 都没有、只带 `Safari/`。只判内核会把「华为浏览器」显示成「Chrome」，用户就没法据此判断「这台设备是不是我的」，而设备列表的唯一用途正是这个。顺序必须是「最具体 → 最泛」，规格 `frontend/src/utils/device.test.ts`（13 例，含「带 Chrome 内核的国产浏览器一条都不许显示成 Chrome」的表驱动用例）。**这个功能上线后连踩两次同一类坑**：先是 iOS 上的 Edge 被判成 Safari，后是夸克 PC 版（标识 `QuarkPC/`，与移动版 `Quark/` 不同）被判成 Chrome——所以规则改为「宁可多写几个永不命中的变体，也不能漏」，并加了「悬停看原始 UA」这条取证通道，让下次反馈能直接给出确切标识而不是靠猜 |
| D44 | 视觉基调 | 规划书只要求界面「简洁」，未规定风格 | 定为**夜空深色（非纯黑）+ 樱粉/天青渐变**的二次元风格；颜色、圆角、阴影、玻璃模糊全部收敛为 `:root` CSS 变量 | 「简洁」不足以指导实现——先前的纯黑底让页面看起来像没做完。变量化让换肤只改一处，也让后台注入主色成为可能 |
| D45 | 外观可配置 | 规划书 4.x 的 `site_config` 只有站点名/标语/备案等，未提外观 | `site_config` 新增 `theme` JSON 列（背景图、模糊、遮罩、是否固定、主色 ×2）；新增 `site_background` 上传场景（12MB、最长边 2560、质量 82、**不生成缩略图**） | 拆成一堆独立列会变成「总是成组修改的字段散落各处」，JSON 更贴合「一组外观参数」的语义；背景图单列一个场景是因为它比文章配图大得多，且缩略图对它毫无意义 |
| D46 | 背景遮罩的生效条件 | — | **只有存在自定义背景图时才叠遮罩**；无图时露出夜空渐变本身 | 遮罩是为「图片上压文字」准备的可读性保险。夜空渐变本身已是可读底色，无条件再压一层会把彩色直接压成纯黑——这正是「设了彩色背景却还是全黑」的根因 |
| D47 | 组件样式的组织方式 | — | 抽出「基础组件层」集中在 `global.css`（按钮/输入框/卡片/面板/标签/徽章/提示条/表格），组件内只保留布局属性；**`.item` 有意不抽取** | 这 9 类原子外观在 28 个组件里重复了 402 条声明，且视觉属性完全一致、布局属性各不相同——正是可抽取的信号。`.item` 例外：它在后台是「分隔行」（靠 `border-bottom` 分行），在博客/归档却是 `<li>` 包裹层（真正的视觉是内部的 `.item__link`），统一会让后者凭空多出一条线 |
| D48 | 主题的运行时注入 | — | 后端下发 `theme` → 前端 `applyThemeVars()` 写入 `documentElement.style`；写入前**先清空全部受管变量** | 只改 `:root` 默认值无法反映后台设置。先清空是为了幂等：否则用户清掉背景图后，旧的 `--bg-image` 会残留在内联样式里，图片层继续显示 |
| D49 | 视觉验收方式 | — | 无头 Chrome 截图 + **像素统计**（平均亮度、近黑像素占比、WCAG 对比度、彩度）与 **computedStyle 断言**，代替「看一眼」 | 「页面是不是黑的」可以量化：实测纯黑页面平均亮度 0.007–0.02、近黑占比 94–100%，而主题应 ≥0.03 / ≤35%。判据可复跑、可回归，也不把图片读回模型——长任务下的多模态输入有平台限制风险 |

| D50 | 6.1 / 6.2 认证流程 | 「首次创建账号（无密码）→ 强制第一枚 Passkey → 绑定 TOTP → 8 组恢复码」；登录「Passkey → 若已绑 TOTP 则要求动态码」 | 改为：首次初始化需**用户名 + 密码**，Passkey **必需**（不可跳过），TOTP **可选**；日常登录两条**独立**路径——① Passkey 断言直接签发会话（**不再要求 TOTP**）；② 密码 + （已绑 TOTP 时）动态码或恢复码，未绑则密码直接通过。密码强度：≥10 位、不限字符类型，拒绝常见弱口令 / 等于用户名 / 纯重复 / 纯顺序。连续失败按指数退避锁定（5 次起 30s，翻倍封顶 15 分钟，计数存库以跨 worker 生效）。另提供服务器端 `python -m app.cli reset-password` 作为「忘记密码且 Passkey 全丢」的兜底 | ①「密码」是用户明确要求的一条登录腿，原设计完全没有；②TOTP 设为可选是必要的，否则「跳过 TOTP 的用户」将永远无法用密码登录；③Passkey 免二次因子：Passkey 本身已含「设备持有 + 生物识别/PIN」两道，再叠动态码只是每次多一步（这是**有意的安全取舍**，已用测试固化）；④站点无邮箱、发不了重置链接，若不留 CLI 兜底，忘记密码就等于账号永久丢失；⑤锁定计数必须落库——`manager.sh` 用 `--workers 2`，进程内计数等于把爆破次数翻倍 |

| D55 | 3.4 上传处理 | 「`beian_icon` / `site_icon` 允许 svg，原样保存、`image/svg+xml` 直服」 | SVG 落盘前经 `_sanitize_svg` 清洗（剥离 `<script>`、`<foreignObject>`、`on*` 事件属性、`javascript:`/`data:text/html` 链接）；`/uploads` 静态响应统一加 `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox`（应用侧中间件 + OpenResty 模板 `qingci-locations.conf` 各一层） | 浏览器把 SVG 按**文档**解析，原样落盘 + 直服等于给站点 origin 开存储型 XSS——上传面虽仅限登录管理员，favicon/备案图标又常被直接访问，值得收口。不引入 sanitizer 依赖：正则剥离 + CSP 兜底对该威胁模型足够 |
| D56 | 11.6 环境信息 | 「`ip` 取 `X-Forwarded-For` 第一段（最外层代理写入，相对可信）」 | `resolve_client_ip` 改为：**`X-Real-IP` 优先（单值、nginx 覆写）→ XFF 的最后一段 → 直连地址**；auth 模块原本另一套口径的实现合并到 `core/utils` 一处 | 原文对 XFF 的语义理解是反的：XFF 是**追加式**头，第一段恰恰是客户端可伪造的部分——考生伪造头即可污染「同 IP 多学号」异常标记。只有我们的 OpenResty 追加的「最后一段」是服务端写入、不可伪造的（前提 `proxy_add_x_forwarded_for`）。两处实现口径不一致也是这次合并的动机 |
| D57 | 11.7 统计时机 | 「每次查询实时计算并 upsert 快照」（D26） | 口径不变；读路径补 60 秒进程内缓存（`SimpleCache`），命中返回深拷贝且跳过快照落库；答卷提交/超时结算/人工评分/名单导入与删除/考试更新与删除共九处写路径调 `invalidate_exam_stats` 主动失效 | 统计页刷新与导出三连发会把全量装配（题目+名单+答卷+事件+抓拍）放大数倍；写路径失效保证「重新评分后立刻反映」的既有语义不破。深拷贝是因为导出会往返回体追加字段，共享对象会污染缓存。多 worker 下其它进程最多沿用旧值到 TTL，与既有缓存取舍一致 |
| D58 | 3.2 / 5.3 / 5.6 / 13.3 查询与前端 | 未规定热路径索引与列裁剪；Vite 无分包配置 | ①复合索引 `proctor_events(submission_id, event_type)`、`posts(status, published_at)`（迁移 `a7c3f19d52b4`）；②博客列表/归档/sitemap/RSS/相邻文章不加载 LONGTEXT 正文（`defer(Post.content)`，搜索重建除外）；③心跳取最新改为 `GROUP BY + MAX(id)` 子查询；④前端手动分包（vendor-vue/markdown/echarts/http）、HomeView 懒加载、静态 favicon 与 og meta、hero 背景图按需加载；⑤新增 `core/crud.py` patch 助手与前端 `Pagination.vue` 收敛重复 | 心跳 2h×50 人 ≈ 24 万行而监控面板 10 秒轮询一次，是全站最大热点；博客列表把几百 KB 正文拉回来再丢弃；前者靠索引+改写解决，后者靠列裁剪解决。前端无分包导致 vendor 与业务混在同一 chunk。以上均为增量优化，口径与接口形状未变 |
| D59 | 5.3 / 8.4 slug 生成 / 11.2 考试入口 | slug 由标题提取 ASCII（中文退化为日期+随机串）；冲突时加 `-2` 计数器；考试 token 默认随机 6 位（自定义 4–32） | ①引入 `pypinyin`，slug 统一为**标题转换（英文原样、中文逐字转拼音）+ 6 位十六进制短 token**，文章与分类/标签一致；②考试/刷题考生链接 token 统一**长 token**：默认随机 20 位（自定义 8–32），已建考试不回填 | ①中文标题此前得到 `post-20261110-xxxx` 之类的无意义 URL，拼音 slug 可读且对 SEO/分享友好；token 后缀取代 `-2` 计数器，同标题文章的 URL 彼此无关、不泄漏篇数。②考生链接是唯一的访问凭证，6 位（31^6≈9 亿）在脚本枚举面前偏弱；20 位（31^20≈10^30）不可枚举，自定义下限同步提到 8 位。已有考试的 token 不回填——改了会作废已分发到考生手里的链接 |
| D60 | 8.4 写作体验 | 未提预览 | 后台文章编辑器的正文区增加「预览 / 继续编辑」切换，渲染复用博客详情页同一套管线（`renderMarkdown`：markdown-it html:false + DOMPurify + highlight.js），排版直接用全局 `.markdown` 样式 | 「预览即所得」必须与详情页同源渲染，否则预览的排版与发布后不一致；管线与样式都是现成的，成本只有切换交互本身 |
| D61 | 十八章 扩展方向「错题本与艾宾浩斯复习计划」 | 未定义归属与调度 | **新增 `wrong_questions` 表**（迁移 `c4d8e21a97b3`）：归属 `learner_key`（浏览器本地随机 UUID，设备身份）；间隔 1/2/4/7/15 天，答错进本/打回，复习答对推进、走完判掌握；**仅刷题模式登记**；复习判卷客观题走服务端、主观题自评；复习作答提交后才下发答案 | 刷题匿名，错题归属只能用本地随机标识（学号可伪造且把「谁错了哪些题」绑到人身上不合适）。列表不下发答案与「答案不下发」的刷题原则一致；考试删除时条目随题目 CASCADE，不留孤儿快照 |
| D62 | 十八章 扩展方向「Webhook 通知」 | 未定义渠道 | 实现为**邮件 SMTP**（stdlib smtplib，无新依赖）：①答卷提交通知，`BackgroundTasks` 后台发送，`NOTIFY_EXAM_SUBMIT` 默认**关**（班级规模每人一封容易扰民）；②待办到期摘要，由 1Panel 每日计划任务调 `python -m app.cli notify-todo-due`（项目无调度器，见 D18）。SMTP 配置化（`SMTP_*` + `NOTIFY_EMAIL`，留空 = 不启用），发送失败只记日志、绝不影响主流程 | 邮件零第三方依赖、单账号站主本人就是唯一收件人；提交通知默认关是刻意的——50 人考试就是 50 封；待办「到点提醒」没有调度器做不了，退化为每日早晨的一次性摘要 |
| D63 | 十八章 扩展方向 / 11.6 ip_region | 「网络类别含 ip_region」，D22 记录恒空待接入 | 接入 **ip2region v4 离线库**（官方 Python 绑定 vendored 到 `vendor/ip2region`，Apache-2.0）：数据文件 `data/ip2region_v4.xdb`（~11MB）不入库不入发布包，缺失时恒空降级；content-buffer 模式加载（一次读入、查询零 IO）；内网 / 保留地址返回空 | 离线库零调用成本、无外部请求；省份只到省级（考生归属地用于监考参考，非精确定位）。 vendored 而非 pip 依赖：官方包未发布到 PyPI，绑定仅三个小文件且 API 稳定 |

以上偏差均已同步到 `README.md`、`docs/dev-guide.md`、`docs/database.md`、
`docs/deploy-guide.md`、`docs/launch-checklist.md` 与 `deploy/openresty/qingci-locations.conf`。
