# 上线与升级核对清单

每次首次上线或发版升级前按本清单逐项验证。完整操作步骤见 [`deploy-guide.md`](deploy-guide.md)，备份恢复见 [`backup-restore.md`](backup-restore.md)。

## 一、GitHub Actions 构建与镜像核对

- [ ] GitHub Actions `CI` 工作流全部通过，包含前端检查、Rust 格式与静态检查、单元测试及隔离 MySQL 8.4 的集成测试。
- [ ] GitHub Actions `Docker Publish` 工作流已成功推送目标版本（`latest` / `v*` / `sha-<commit>`）至 `ghcr.io/luoqingciya/qingci-web-api` 、`ghcr.io/luoqingciya/qingci-web-web` 与 `ghcr.io/luoqingciya/qingci-web-allinone`。
- [ ] 如需锁定回滚基线，已记录当前线上正在运行的 `IMAGE_TAG`（正式版 `vX.Y.Z`）并完成本次升级前数据库备份。

- [ ] 正式 GitHub Release 包含一体化与分容器两个镜像包、部署工具包和 `SHA256SUMS`。校验本次下载的文件，确认目标 Docker 守护进程为 Linux amd64。
- [ ] 一体化使用 `.env.allinone`，已保存 `/data/secrets.env`，未覆盖已绑定 Passkey 的 RP ID。用 `bash allinone-manage.sh status` 验证健康并检查原数据卷。
- [ ] 从外网验证后台域名 HTTPS 和初始化页。只映射 443 不会启用 TLS。保存密钥灾备包，旧备份换机时先看[恢复范围与密钥](backup-restore.md)。
- [ ] 内置 Meilisearch 仅对内部服务可见。在“系统管理 → 系统维护 → 全文搜索”核对索引状态，检索一篇已发布文章，并确认未发布文章不可查。关闭或连接失败时检查文章 SQL 降级。

## 二、分容器环境变量核对（`/opt/qingci-web/.env`）

| 变量 | 要求 | 验证 |
| --- | --- | --- |
| `APP_ENV` | `production` | `/api/v1/health` 或容器启动检查 |
| `SECRET_KEY` / `FERNET_KEY` | 新装生成强随机密钥，升级保留原值，离线备份 | `api` 容器无拒绝启动报错 |
| `MEILI_MASTER_KEY` | 启用搜索（`MEILI_ENABLED=true`）时使用强随机串，与 `.env` 中 `meilisearch` 共享同一配置；未启用时留空 | `rebuild-search` 成功 |
| `DATABASE_URL` | 指向外部 MySQL 或 Compose `--profile db` 服务名 `mysql`，密码特殊字符已百分号转义 | `qingci-gateway check-db` 连通 |
| `RP_ID` / `RP_ORIGIN` | 与 `admin.<域名>` / `https://admin.example.com` 逐字一致 | Passkey 注册与登录无 `SecurityError` |
| `SITE_DOMAIN` / `SITE_URL` | 指向实际线上主域名 | `robots.txt` 与 Sitemap 域名正确 |
| `CORS_ORIGINS` | **留空**（同域反代无需 CORS，避免开放跨子域带 Cookie 写权限） | `.env` 保留 `CORS_ORIGINS=` |
| `SETUP_TOKEN` | 首次初始化时临时设置，建完账号后清空并执行 `docker compose up -d api` | 初始化后 `/setup` 已关闭 |

在 Compose 目录核对数据库连接和后台初始化状态。输出含管理员账号，请勿直接贴到公开日志。

```bash
docker compose exec -T api qingci-gateway check-db
docker compose exec -T api qingci-gateway status
```

## 三、分容器数据卷与迁移

- [ ] `docker compose ps` 显示 `api` 与 `web`（以及启用的 `mysql` / `meilisearch`）均为 `Up (healthy)`。
- [ ] `web` 端口仅绑定回环或预期网关（默认 `127.0.0.1:8080->80/tcp`），未将 `api:8001` 或 `mysql:3306` 直接暴露到公网。
- [ ] `check-db` 返回数据库版本 `qc_20261228_01`，`/api/v1/health/db` 成功。早于 `b92688773307` 的数据库需先通过 v1.3.9 升级。
- [ ] 已验证 `uploads_data` 持久化卷正常挂载到 `api:/app/uploads` 与 `web:/data/uploads:ro`，`sites_data`、`drops_data`、`certs_data` 也已挂载。
- [ ] 已保留本次升级前 MySQL 备份（含 `Dump completed`），且宿主机定时备份与容器 CLI 清理任务（`purge-snapshots` / `purge-sessions` / `notify-todo-due`）均已开启。
- [ ] 启用 [Git 仓库备份](git-backup.md) 时检查私有卷、Git 子域证书和 `/healthz`，测试推送、归档，并下载一个文件克隆到新目录核对分支与标签。验证重复推送和周期内变更后恢复原状均不会产生额外的定时备份。
- [ ] 需要宿主机文件浏览时，核对[只读挂载](deploy-guide.md#host-files)和访问权限，确认没有共享密钥、环境配置和备份。

## 四、容器 Nginx 与外层 HTTPS 反向代理

- [ ] 核对双栈直连与可信代理地址，登录设备页显示预期的出口 IP。详见[部署手册](deploy-guide.md)。
- [ ] 同一证书覆盖的独立站点和后台分别返回正确首页，执行 `nginx -t` 无重复域名警告。

- [ ] `example.com`（301 → `www`）及 `www` / `blog` / `share` / `admin` / `exam` 五站点均已签发 HTTPS 证书并强制 HTTPS，反代至 `127.0.0.1:8080` 并透传 `Host`、`X-Real-IP`、`X-Forwarded-Proto`。
- [ ] 容器内置安全头、CSP 与 gzip 生效，**关键边界实测**：
  ```bash
  curl -sS http://127.0.0.1:8080/nginx-health
  curl -sS http://127.0.0.1:8080/api/v1/health
  curl -o /dev/null -w '%{http_code}\n' https://admin.example.com/uploads/proctor/1/1/x.webp   # 必须为 404
  curl -sI https://admin.example.com/uploads/beian/example.svg | grep -i content-security-policy
  curl -sI https://admin.example.com/ | grep -iE "strict-transport|content-security|x-frame|x-content-type"
  ```

## 五、功能与隐私联调（真实 HTTPS 下执行）

- [ ] **网关健康检查**　`GET /api/v1/health` 的 `data.server` 为 `rust`，`GET /api/v1/health/db` 的 `data.database` 为 `up`。
- [ ] 网页、代理、监控和脚本统一使用 `/api/v1/`，终端能连接 `/api/v1/shell/ws`，访问旧版和未知版本的接口返回 404。
- [ ] **认证与 CSRF**：真实 HTTPS 下完成 Passkey / 密码登录、保存一次站点设置（验证外层 `X-Forwarded-Proto` 下 网关能识别携带 Cookie 的同源写请求）。
- [ ] **留言审核** 验证过滤词、重复提交、审核前隐藏、通过后展示和撤下后隐藏。确认访客响应无邮箱，未登录无法访问审核与统计接口。
- [ ] **浏览统计** 查看公开页面与文章后核对当日数据和热门文章。首次升级从启用后开始累计，旧文章阅读总量不回填到历史趋势。
- [ ] **内容与上传**：发布一篇文章与一条动态，前台可见且封面图/正文图（静态 WebP 压缩与缩略图）正常加载（若含 SVG 则带 `sandbox` CSP）。
- [ ] **考试闭环与隐私**：新建考试并导入题目与名单 → 手机浏览器端弹出知情同意（拒权可降级继续作答）→ 开考作答与交卷 → 后台可查看抓拍（经 `/api/v1/exam/proctor/snapshots/{id}/file`）与统计/四格式导出（Excel / CSV / JSON / PDF）。
- [ ] **搜索（若启用）**：已跑 `docker compose exec api qingci-gateway rebuild-search`，可正常搜索文章并验证中文分词。
- [ ] 在原目录执行 `./qingci.sh check` 和 `./qingci.sh verify`。定期执行 `./qingci.sh drill`，核对后台最近演练记录、服务告警和日志保留期限。
- [ ] **回滚预案就绪**。记录升级前实际运行的镜像标签，核对上一版镜像及数据库备份可用。正式版一键升级后检查两版快照和清理日志，处理跳过或失败告警（步骤见 [`deploy-guide.md`](deploy-guide.md) 第五节）。
