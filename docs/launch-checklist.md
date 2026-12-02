# 上线与升级核对清单

每次首次上线或发版升级前按本清单逐项验证。完整操作步骤见 [`deploy-guide.md`](deploy-guide.md)，备份恢复见 [`backup-restore.md`](backup-restore.md)。

## 一、发布包核对

- [ ] 开发机已执行 `./release.sh`，且 `BUILD-INFO.txt` 显示包含 `frontend/dist` 与 `backend/requirements.lock`（Python 3.14 锁文件）。
- [ ] 包内不含敏感与运行目录：`tar -tzf release/qingci-web-latest.tar.gz | grep -E '\.env($|\.)|/uploads/'` 无输出。
- [ ] 服务器已校验完整性：`cd /tmp && sha256sum -c qingci-web-latest.tar.gz.sha256` 返回 `OK`。

## 二、环境变量核对（`backend/.env`）

| 变量 | 要求 | 验证 |
| --- | --- | --- |
| `APP_ENV` | `production` | `/api/health` 或容器启动检查 |
| `SECRET_KEY` / `FERNET_KEY` | 新生成强密钥，绝不用 `.env.dev` 默认值；`FERNET_KEY` 须离线备份 | 容器无拒绝启动报错 |
| `MEILI_MASTER_KEY` | 启用搜索（`MEILI_ENABLED=true`）时使用强随机串，与 Meilisearch 一致且不用 `.env.dev` 默认值；未启用时允许留空 | `rebuild-search` 成功 |
| `DATABASE_URL` | 主机位填 **MySQL 容器 IP 或容器名**，密码特殊字符已百分号转义 | `alembic current` 连通 |
| `RP_ID` / `RP_ORIGIN` | 与 `admin.<域名>` / `https://admin.<域名>` 逐字一致 | Passkey 注册与登录无 `SecurityError` |
| `SITE_DOMAIN` / `SITE_URL` | 指向实际线上主域名 | `robots.txt` 与 Sitemap 域名正确 |
| `CORS_ORIGINS` | **留空**（同域 OpenResty 反代无需 CORS，避免开放跨子域带 Cookie 写权限） | `.env` 保留 `CORS_ORIGINS=` |
| `LOG_TO_FILE` / `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` | **留空**（生产默认关闭，日志走 stdout 交 Docker，不暴露 `/docs` 与校验细节） | `/docs` 返回 404 |
| `SETUP_TOKEN` | 首次初始化时临时设置，建完账号后立即删除并重启容器 | 初始化后 `/setup` 已关闭 |

容器内快速核对非敏感配置值：

```bash
docker exec qingci-web python -c "
from sqlalchemy.engine import make_url
from app.core.config import settings
print('APP_ENV=', settings.APP_ENV, 'RP_ID=', settings.RP_ID, 'CORS=', settings.cors_origin_list, 'DB_HOST=', make_url(settings.DATABASE_URL).host)
"
```

## 三、容器、数据与迁移

- [ ] 1Panel Python 容器以 `pip install ... -r requirements.lock && alembic upgrade head && uvicorn ... --workers 2` 启动，日志显示 `Application startup complete`。
- [ ] 端口仅映射 `127.0.0.1:8000->8000/tcp`（禁止 `0.0.0.0`）。
- [ ] 迁移已达最新：`docker exec qingci-web alembic current` 为 `head`，`alembic check` 无差异（含 `9b41c7e05f3a`、`4c8d2a1e7b90`、`7f2b9c3d81ae`、`c9e4a1b27d03`）。
- [ ] `/opt/qingci-web/backend/logs/` 与 `uploads/` 存在；`.deploy.lock` 不存在。
- [ ] 已保留本次升级前 MySQL 备份（含 `Dump completed`），且 1Panel 定时备份（MySQL 每日、uploads 每周）与容器清理任务（`purge-snapshots` / `purge-sessions` / `purge-orphans` / `notify-todo-due`）均已开启。

## 四、反向代理（1Panel OpenResty）

- [ ] `/opt/qingci-web` 已只读挂载到 OpenResty 容器同路径（`docker exec <openresty> ls /opt/qingci-web/frontend/dist/index.html` 正常）。
- [ ] `example.com`（301 → `www`）及 `www` / `blog` / `share` / `admin` / `exam` 五站点均以 `qingci-locations.conf` **整体替换**默认 `proxy/root.conf`（不含残余 `location ~ /`）。
- [ ] 全站已签发 HTTPS 证书并开启强制 HTTPS（80 → 443）；已配置 `gzip on`。
- [ ] 安全响应头与模板生效：`nginx -t` 通过，且已引入 `qingci-security-headers.conf`、`qingci-csp.conf`，建议在 `http{}` / `server{}` 成对引入 `qingci-limits.conf` 与 `qingci-locations-limits.conf`。
- [ ] **关键边界实测**：
  ```bash
  curl -sS http://127.0.0.1:8000/api/health
  curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp   # 必须为 404
  curl -sI https://admin.<域名>/uploads/beian/<任意>.svg | grep -i content-security-policy
  curl -sI https://admin.<域名>/ | grep -iE "strict-transport|content-security|x-frame|x-content-type"
  ```

## 五、功能与隐私联调（真实 HTTPS 下执行）

- [ ] **健康检查**：`GET /api/health` 与 `GET /api/health/db` 返回正常。
- [ ] **认证与 CSRF**：真实 HTTPS 下完成 Passkey / 密码登录、保存一次站点设置（验证 `X-Forwarded-Proto` 下 `SameOriginWriteMiddleware` 放行同源带 Cookie 写请求）。
- [ ] **内容与上传**：发布一篇文章与一条动态，前台可见且封面图/正文图正常加载（若含 SVG 则带 `sandbox` CSP）。
- [ ] **考试闭环与隐私**：新建考试并导入题目与名单 → 手机浏览器端弹出知情同意（拒权可降级继续作答）→ 开考作答与交卷 → 后台可查看抓拍（经 `/api/exam/proctor/snapshots/{id}/file`）与统计/四格式导出（Excel / CSV / JSON / PDF）。
- [ ] **搜索（若启用）**：Meilisearch 仅监听 `127.0.0.1:7700`，已跑 `docker exec qingci-web python -m app.cli rebuild-search`，可正常搜索文章并验证中文分词。
- [ ] **回滚预案就绪**：`/opt/qingci-web-prev` 与最近 `.backups/*.sql` 可用（回滚步骤见 [`deploy-guide.md`](deploy-guide.md) 第 16 步）。
