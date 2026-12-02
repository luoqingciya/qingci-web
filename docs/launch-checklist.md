# 上线与升级核对清单

每次首次上线或发版升级前按本清单逐项验证。完整操作步骤见 [`deploy-guide.md`](deploy-guide.md)，备份恢复见 [`backup-restore.md`](backup-restore.md)。

## 一、GitHub Actions 构建与镜像核对

- [ ] GitHub Actions `CI` 工作流全部通过（`rust-check`、`frontend-check`、`backend-check` 含 MySQL 8.4 Alembic `upgrade`/`downgrade`/`check` 与 `pytest`）。
- [ ] GitHub Actions `Docker Publish` 工作流已成功推送目标版本（`latest` / `v*` / `sha-<commit>`）至 `ghcr.io/luoqingciya/qingci-web-api` 与 `ghcr.io/luoqingciya/qingci-web-web`。
- [ ] 如需锁定回滚基线，已记录当前线上正在运行的 `IMAGE_TAG`（`sha-<commit>`）并完成本次升级前数据库备份。

## 二、环境变量核对（`backend/.env` 与可选 `.env`）

| 变量 | 要求 | 验证 |
| --- | --- | --- |
| `APP_ENV` | `production` | `/api/health` 或容器启动检查 |
| `SECRET_KEY` / `FERNET_KEY` | 新生成强密钥，绝不用 `.env.dev` 默认值；`FERNET_KEY` 须离线备份 | `api` 容器无拒绝启动报错 |
| `MEILI_MASTER_KEY` | 启用搜索（`MEILI_ENABLED=true`）时使用强随机串，与 `.env` 中 `meilisearch` 一致；未启用时留空 | `rebuild-search` 成功 |
| `DATABASE_URL` | 指向外部 MySQL 或 Compose `--profile db` 服务名 `mysql`，密码特殊字符已百分号转义 | `alembic current` 连通 |
| `RP_ID` / `RP_ORIGIN` | 与 `admin.<域名>` / `https://admin.<域名>` 逐字一致 | Passkey 注册与登录无 `SecurityError` |
| `SITE_DOMAIN` / `SITE_URL` | 指向实际线上主域名 | `robots.txt` 与 Sitemap 域名正确 |
| `CORS_ORIGINS` | **留空**（同域反代无需 CORS，避免开放跨子域带 Cookie 写权限） | `backend/.env` 保留 `CORS_ORIGINS=` |
| `LOG_TO_FILE` / `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` | **留空**（生产默认关闭，日志走 stdout 交 Docker，不暴露 `/docs` 与校验细节） | `/docs` 返回 404 |
| `SETUP_TOKEN` | 首次初始化时临时设置，建完账号后立即删除并执行 `docker compose up -d api` | 初始化后 `/setup` 已关闭 |

在 Compose 目录快速核对非敏感配置值与 Rust 扩展状态：

```bash
docker compose exec api python -c "
from sqlalchemy.engine import make_url
from app.core.accel import accel_info
from app.core.config import settings
print('APP_ENV=', settings.APP_ENV, 'RP_ID=', settings.RP_ID, 'CORS=', settings.cors_origin_list, 'DB_HOST=', make_url(settings.DATABASE_URL).host, 'ACCEL=', accel_info())
"
```

## 三、容器、数据卷与迁移

- [ ] `docker compose ps` 显示 `api` 与 `web`（以及启用的 `mysql` / `meilisearch`）均为 `Up (healthy)`。
- [ ] `web` 端口仅绑定回环或预期网关（默认 `127.0.0.1:8080->80/tcp`），未将 `api:8000` 或 `mysql:3306` 直接暴露到公网。
- [ ] 迁移已达最新：`docker compose exec api alembic current` 为 `head`，`docker compose exec api alembic check` 无差异（含 `9b41c7e05f3a`、`4c8d2a1e7b90`、`7f2b9c3d81ae`、`c9e4a1b27d03`）。
- [ ] 已验证 `uploads_data` 持久化卷正常挂载到 `api:/app/uploads` 与 `web:/data/uploads:ro`。
- [ ] 已保留本次升级前 MySQL 备份（含 `Dump completed`），且宿主机定时备份与容器 CLI 清理任务（`purge-snapshots` / `purge-sessions` / `notify-todo-due`）均已开启。

## 四、容器 Nginx 与外层 HTTPS 反向代理

- [ ] `example.com`（301 → `www`）及 `www` / `blog` / `share` / `admin` / `exam` 五站点均已签发 HTTPS 证书并强制 HTTPS，反代至 `127.0.0.1:8080` 并透传 `Host`、`X-Real-IP`、`X-Forwarded-Proto`。
- [ ] 容器内置安全头、CSP 与 gzip 生效，**关键边界实测**：
  ```bash
  curl -sS http://127.0.0.1:8080/nginx-health
  curl -sS http://127.0.0.1:8080/api/health
  curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp   # 必须为 404
  curl -sI https://admin.<域名>/uploads/beian/<任意>.svg | grep -i content-security-policy
  curl -sI https://admin.<域名>/ | grep -iE "strict-transport|content-security|x-frame|x-content-type"
  ```

## 五、功能与隐私联调（真实 HTTPS 下执行）

- [ ] **健康检查与加速模式**：`GET /api/health` 中 `accel.rust_available` 为 `true`，`GET /api/health/db` 返回正常。
- [ ] **认证与 CSRF**：真实 HTTPS 下完成 Passkey / 密码登录、保存一次站点设置（验证外层 `X-Forwarded-Proto` 下 `SameOriginWriteMiddleware` 放行同源带 Cookie 写请求）。
- [ ] **内容与上传**：发布一篇文章与一条动态，前台可见且封面图/正文图（静态 WebP 压缩与缩略图）正常加载（若含 SVG 则带 `sandbox` CSP）。
- [ ] **考试闭环与隐私**：新建考试并导入题目与名单 → 手机浏览器端弹出知情同意（拒权可降级继续作答）→ 开考作答与交卷 → 后台可查看抓拍（经 `/api/exam/proctor/snapshots/{id}/file`）与统计/四格式导出（Excel / CSV / JSON / PDF）。
- [ ] **搜索（若启用）**：已跑 `docker compose exec api python -m app.cli rebuild-search`，可正常搜索文章并验证中文分词。
- [ ] **回滚预案就绪**：已记录上一稳定 `sha-<commit>` 镜像标签及升级前 MySQL 备份文件，随时可执行回滚（步骤见 [`deploy-guide.md`](deploy-guide.md) 第五节）。
