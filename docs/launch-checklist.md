# 上线与升级核对清单

每次首次上线或发版升级前按本清单逐项验证。完整操作步骤见 [`deploy-guide.md`](deploy-guide.md)，备份恢复见 [`backup-restore.md`](backup-restore.md)。

## 一、GitHub Actions 构建与镜像核对

- [ ] GitHub Actions `CI` 工作流全部通过（`rust-check`、`frontend-check`、`backend-check` 含 MySQL 8.4 Alembic `upgrade`/`downgrade`/`check` 与 `pytest`）。
- [ ] GitHub Actions `Docker Publish` 工作流已成功推送目标版本（`latest` / `v*` / `sha-<commit>`）至 `ghcr.io/luoqingciya/qingci-web-api` 、`ghcr.io/luoqingciya/qingci-web-web` 与 `ghcr.io/luoqingciya/qingci-web-allinone`。
- [ ] 如需锁定回滚基线，已记录当前线上正在运行的 `IMAGE_TAG`（`sha-<commit>`）并完成本次升级前数据库备份。

- [ ] 正式 GitHub Release 包含一体化与分容器两个镜像包、部署工具包和 `SHA256SUMS`。校验本次下载的文件，确认目标 Docker 守护进程为 Linux amd64。
- [ ] 一体化使用 `.env.allinone`，已保存 `/data/secrets.env`，未覆盖已绑定 Passkey 的 RP ID。用 `bash allinone-manage.sh status` 验证健康并检查原数据卷。
- [ ] 从外网验证后台域名 HTTPS 和初始化页。只映射 443 不会启用 TLS。保存密钥灾备包，旧备份换机时先看[恢复范围与密钥](backup-restore.md)。
- [ ] 内置 Meilisearch 仅对内部服务可见。用“备案与维护”核对索引状态，检索一篇已发布文章，并确认未发布文章不可查。关闭或连接失败时检查文章 SQL 降级。

## 二、分容器环境变量核对（`/opt/qingci-web/.env`）

| 变量 | 要求 | 验证 |
| --- | --- | --- |
| `APP_ENV` | `production` | `/api/health` 或容器启动检查 |
| `SECRET_KEY` / `FERNET_KEY` | 新生成强密钥，绝不用 `.env.dev` 默认值；`FERNET_KEY` 须离线备份 | `api` 容器无拒绝启动报错 |
| `MEILI_MASTER_KEY` | 启用搜索（`MEILI_ENABLED=true`）时使用强随机串，与 `.env` 中 `meilisearch` 共享同一配置；未启用时留空 | `rebuild-search` 成功 |
| `DATABASE_URL` | 指向外部 MySQL 或 Compose `--profile db` 服务名 `mysql`，密码特殊字符已百分号转义 | `alembic current` 连通 |
| `RP_ID` / `RP_ORIGIN` | 与 `admin.<域名>` / `https://admin.example.com` 逐字一致 | Passkey 注册与登录无 `SecurityError` |
| `SITE_DOMAIN` / `SITE_URL` | 指向实际线上主域名 | `robots.txt` 与 Sitemap 域名正确 |
| `CORS_ORIGINS` | **留空**（同域反代无需 CORS，避免开放跨子域带 Cookie 写权限） | `.env` 保留 `CORS_ORIGINS=` |
| `LOG_TO_FILE` / `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` | **留空**（生产默认关闭，日志走 stdout 交 Docker，不暴露 `/docs` 与校验细节） | `/docs` 返回 404 |
| `SETUP_TOKEN` | 首次初始化时临时设置，建完账号后清空并执行 `docker compose up -d api` | 初始化后 `/setup` 已关闭 |

在 Compose 目录快速核对非敏感配置值与 Rust 扩展状态：

```bash
docker compose exec api python -c "
from sqlalchemy.engine import make_url
from app.core.accel import accel_info
from app.core.config import settings
print('APP_ENV=', settings.APP_ENV, 'RP_ID=', settings.RP_ID, 'CORS=', settings.cors_origin_list, 'DB_HOST=', make_url(settings.DATABASE_URL).host, 'ACCEL=', accel_info())
"
```

## 三、分容器数据卷与迁移

- [ ] `docker compose ps` 显示 `api` 与 `web`（以及启用的 `mysql` / `meilisearch`）均为 `Up (healthy)`。
- [ ] `web` 端口仅绑定回环或预期网关（默认 `127.0.0.1:8080->80/tcp`），未将 `api:8000` 或 `mysql:3306` 直接暴露到公网。
- [ ] 迁移已达最新：`docker compose exec api alembic current` 为 `head`，`docker compose exec api alembic check` 无差异（含 `9b41c7e05f3a`、`4c8d2a1e7b90`、`7f2b9c3d81ae`、`c9e4a1b27d03`）。
- [ ] 已验证 `uploads_data` 持久化卷正常挂载到 `api:/app/uploads` 与 `web:/data/uploads:ro`。
- [ ] 已保留本次升级前 MySQL 备份（含 `Dump completed`），且宿主机定时备份与容器 CLI 清理任务（`purge-snapshots` / `purge-sessions` / `notify-todo-due`）均已开启。

## 四、容器 Nginx 与外层 HTTPS 反向代理

- [ ] 核对双栈直连与可信代理地址，登录设备页显示预期的出口 IP。详见[部署手册](deploy-guide.md)。
- [ ] 同一证书覆盖的独立站点和后台分别返回正确首页，执行 `nginx -t` 无重复域名警告。

- [ ] `example.com`（301 → `www`）及 `www` / `blog` / `share` / `admin` / `exam` 五站点均已签发 HTTPS 证书并强制 HTTPS，反代至 `127.0.0.1:8080` 并透传 `Host`、`X-Real-IP`、`X-Forwarded-Proto`。
- [ ] 容器内置安全头、CSP 与 gzip 生效，**关键边界实测**：
  ```bash
  curl -sS http://127.0.0.1:8080/nginx-health
  curl -sS http://127.0.0.1:8080/api/health
  curl -o /dev/null -w '%{http_code}\n' https://admin.example.com/uploads/proctor/1/1/x.webp   # 必须为 404
  curl -sI https://admin.example.com/uploads/beian/example.svg | grep -i content-security-policy
  curl -sI https://admin.example.com/ | grep -iE "strict-transport|content-security|x-frame|x-content-type"
  ```

## 五、功能与隐私联调（真实 HTTPS 下执行）

- [ ] **健康检查与加速模式**：`GET /api/health` 中 `accel.rust_available` 为 `true`，`GET /api/health/db` 返回正常。
- [ ] **认证与 CSRF**：真实 HTTPS 下完成 Passkey / 密码登录、保存一次站点设置（验证外层 `X-Forwarded-Proto` 下 `SameOriginWriteMiddleware` 放行同源带 Cookie 写请求）。
- [ ] **内容与上传**：发布一篇文章与一条动态，前台可见且封面图/正文图（静态 WebP 压缩与缩略图）正常加载（若含 SVG 则带 `sandbox` CSP）。
- [ ] **考试闭环与隐私**：新建考试并导入题目与名单 → 手机浏览器端弹出知情同意（拒权可降级继续作答）→ 开考作答与交卷 → 后台可查看抓拍（经 `/api/exam/proctor/snapshots/{id}/file`）与统计/四格式导出（Excel / CSV / JSON / PDF）。
- [ ] **搜索（若启用）**：已跑 `docker compose exec api python -m app.cli rebuild-search`，可正常搜索文章并验证中文分词。
- [ ] **回滚预案就绪**：已记录上一稳定 `sha-<commit>` 镜像标签及升级前 MySQL 备份文件，随时可执行回滚（步骤见 [`deploy-guide.md`](deploy-guide.md) 第五节）。
