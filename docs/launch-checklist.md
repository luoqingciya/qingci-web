# 上线前检查清单（P10）

对应 `docs/plan.md` 第十四章。按顺序走完，每项都有可执行的验证方式；
「看着没问题」不算通过。

**部署方式：把开发机构建好的发布包上传到服务器**（不是服务器上 `git pull`）。
完整流程见 [`docs/deploy-guide.md`](deploy-guide.md)。

```bash
# 开发机
./release.sh                              # 门禁 → 构建前端 → 打包
scp release/qingci-web-latest.tar.gz root@<服务器>:/tmp/

# 服务器
cd /opt && tar -xzf /tmp/qingci-web-latest.tar.gz && mv qingci-web-* qingci-web
cd qingci-web && chmod +x deploy.sh release.sh
./deploy.sh --first-run                   # 首次：生成 .env 并提示填写
./deploy.sh                               # 正式部署（预检 → 备份 → 提示重启容器）
```

> 后端跑在 **1Panel 的 Python 运行环境容器**里（项目目录挂载宿主
> `/opt/qingci-web/backend`）。`deploy.sh` 只做宿主机侧的预检与备份，
> 装依赖 / 迁移 / 启动全在容器启动命令里，由 `docker restart qingci-web` 触发。

---

## 〇、发布包

- [ ] `release/` 里已生成 `.tar.gz` 与 `.sha256`
- [ ] `BUILD-INFO.txt` 里「前端产物」显示**已包含**（否则前台打不开）
- [ ] 包里**没有** `.env`：`tar -tzf release/qingci-web-latest.tar.gz | grep -E '\.env$|/uploads/'` 应无输出
- [ ] 上传后在服务器上核对过校验和：`sha256sum -c qingci-web-latest.tar.gz.sha256`

## 一、环境变量（`backend/.env`）

| 项 | 要求 | 验证 |
|---|---|---|
| `APP_ENV` | `production` | `curl -s /api/health \| grep production` |
| `SECRET_KEY` | **必须重新生成**，≥48 字符随机串 | `python -c "import secrets; print(secrets.token_urlsafe(48))"` |
| `FERNET_KEY` | 重新生成，且**单独离线保管**（换掉它等于作废已绑定的 TOTP） | `python -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())"` |
| `DATABASE_URL` | 指向生产库；**主机位填 MySQL 容器的 IP**（形如 `172.18.0.2`，在 1Panel「容器」列表的「IP 地址」列看；用容器名更稳，重建后 IP 会变）；**不能写 `127.0.0.1`**（那在容器里指向容器自身）、**也不能写 `host.docker.internal`**（那是 Docker Desktop 的写法）；密码里的 `@` 等字符要百分号转义 | 容器里 `alembic current` 能连上 |
| `RP_ID` | `admin.<你的域名>` | 登录一次 Passkey，成功即正确 |
| `RP_ORIGIN` | `https://admin.<你的域名>` | 同上；不一致时 `navigator.credentials` 抛 SecurityError |
| `SITE_DOMAIN` / `SITE_URL` | 主域名 | 打开 `robots.txt` 看 `Sitemap:` 是否指向正确域名 |
| `CORS_ORIGINS` | 只列真实用到的来源，**不要 `*`** | 见 `app/core/config.py` 的 `cors_origin_list` |
| `EXPOSE_ERROR_DETAIL` | 留空或 `false` | 故意发一个非法请求，响应体里不应有 `detail` |
| `API_DOCS_ENABLED` | 留空或 `false` | `curl -o /dev/null -w '%{http_code}' /docs` 应为 404 |
| `MEILI_MASTER_KEY` | 与 Meilisearch 启动参数一致，强随机 | `curl /api/search/status` 返回 `available: true` |
| `AI_ENABLED` | 按需；关闭时前端自动隐藏入口 | 待办页不应出现「AI 解析」 |

> `.env` **不入版本库、不进发布包**，单独离线保管。

**填完 `.env` 先自检**（这几条全是不报配置错、只在运行时炸的类型）。
这一段跑在**容器里**，宿主机没有 Python 也没关系：

```bash
docker exec qingci-web python -c "
from app.core.config import settings
print('APP_ENV     =', settings.APP_ENV)
print('RP_ID       =', settings.RP_ID)
print('RP_ORIGIN   =', settings.RP_ORIGIN)
print('SITE_DOMAIN =', settings.SITE_DOMAIN)
print('DB_HOST     =', __import__('sqlalchemy').engine.make_url(settings.DATABASE_URL).host)
"
```

- [ ] `APP_ENV = production`
- [ ] `DATABASE_URL` 密码里的 `@ : / ? #` 已百分号转义（未转义会在连接时才报错）
- [ ] `SECRET_KEY` / `FERNET_KEY` 是**新生成**的，不是 `.env.dev` 里那两个
- [ ] `RP_ID` / `RP_ORIGIN` 与 `admin.<域名>` 逐字符一致

## 二、数据与迁移

```bash
docker exec qingci-web alembic current   # 应等于代码里的 head
docker exec qingci-web alembic check     # 应输出 No new upgrade operations detected
```

- [ ] `logs/` 与 `uploads/` 目录存在（发布包刻意排除，由 `deploy.sh` 创建）
- [ ] 迁移已执行到 head
- [ ] **已有一份可用的数据库备份**（`deploy.sh` 在迁移前会自动导出一份到 `.backups/`）
- [ ] 1Panel 的每日 03:00 备份任务已创建且执行记录为成功
- [ ] 上传目录已纳入备份（每周一次，保留 4 份）

## 三、反向代理（1Panel + OpenResty）

- [ ] **宿主 `/opt/qingci-web` 已挂进 OpenResty 容器**（`-v /opt/qingci-web:/opt/qingci-web:ro`）
      —— 忘了挂，前端产物全 404（后端不提供前端页面）
- [ ] 五个子域名站点已建：`www` / `blog` / `share` / `admin` / `exam`，均反代 `127.0.0.1:8000`
      （1Panel 的 OpenResty 是 **host 网络**，这里的 `127.0.0.1` 就是宿主机回环，
      前提是后端容器已做端口映射——见下一条）
- [ ] 根域名 301 跳到 `www`
- [ ] 各站点证书已申请且自动续期开启
- [ ] **已用 `deploy/openresty/qingci-locations.conf` 整体替换**
      `/opt/1panel/www/sites/<域名>/proxy/root.conf`（**不是**新增 qingci.conf——
      1Panel 默认那份含 `location ~ /` 正则，会抢在 `/api/`、`/assets/` 之前）
- [ ] 前端产物由站点静态目录直服，SPA 回退到 `index.html`
- [ ] **`/api` 转发时带上 `X-Real-IP` 与 `X-Forwarded-For`**
      （否则监考记录的 IP 全是代理地址，见规划书 11.6）
- [ ] **`location ^~ /uploads/proctor/ { return 404; }` 已配置**
      —— 漏了这条，考生的屏幕截图就是公开可下载的
- [ ] **`/uploads/` 响应带 `Content-Security-Policy`**
      —— 上传目录里可能有 SVG，CSP 的 `sandbox` 让静态目录内的文档无法执行脚本
      （模板 `deploy/openresty/qingci-locations.conf` 已自带；验证：
      `curl -sI https://<域名>/uploads/<某文件>.svg | grep -i content-security-policy`）
- [ ] `index.html` 的 `Cache-Control` 是 `no-cache`（否则发版后用户仍拿旧入口）
- [ ] `/uploads/` 的 `alias` 指向 `/opt/qingci-web/backend/uploads/`（发布包不带 uploads）

**验证反代链路通**（在**宿主机**上跑，不是容器里）：

```bash
curl -sS http://127.0.0.1:8000/api/health
# 期望返回 JSON。Connection refused = 后端容器没做端口映射（OpenResty 是 host 网络，
# 它访问的就是宿主机这个端口，没映射就没人监听 → 反代全部 502）
```

**验证抓拍确实被挡住**（最关键的一条）：

```bash
# 先用后台登录态拿一张真实抓拍 id，再匿名请求
curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp
# 期望 404；若返回 200，立刻停下修配置
```

## 四、服务与进程

后端由 1Panel 的 Python 运行环境容器托管，**没有宿主机的 systemd 或 `manager.sh`**：

```bash
docker restart qingci-web      # 重启：重跑「装依赖 → 迁移 → uvicorn」三步
docker logs --tail 50 qingci-web   # 看启动过程有没有报错
docker ps --filter name=qingci-web --format '{{.Status}}\t{{.Ports}}'
```

- [ ] 容器状态是 `Up`，端口映射形如 `127.0.0.1:8000->8000/tcp`
      （**必须有这条映射**——OpenResty 走 host 网络访问宿主机的 8000；
      **不能是 `0.0.0.0:8000->8000/tcp`**，那会绕过抓拍拒绝规则）
- [ ] `docker logs` 里能看到 `Application startup complete`
- [ ] 1Panel 里容器的「开机自启」已开启（或建一条容器启动的计划任务）
- [ ] `GET /api/health` 返回 `code: 0`
- [ ] `GET /api/health/db` 返回 `database: up`
- [ ] `.deploy.lock` **不存在**（存在说明有部署异常退出了，删掉再部署）

## 五、搜索（可选）

- [ ] Meilisearch 进程由 1Panel 守护，只监听 `127.0.0.1:7700`
- [ ] 首次上线后执行一次全量重建：

  ```bash
  curl -X POST -H "Cookie: qingci_session=<管理员会话>" \
    https://admin.<域名>/api/search/rebuild
  ```

- [ ] 已加每日凌晨的定时重建任务（兜底）
- [ ] 前端搜索页能搜到刚发布的文章
- [ ] **中文分词是否符合预期**——用「青瓷」搜一篇标题为「青瓷与诗」的文章验证；
      若搜不到，说明当前 Meilisearch 版本对中文按整句切词

## 六、功能自检

| 检查项 | 方式 |
|---|---|
| 初始化引导 | 首次访问 `admin.<域名>` 应跳到 `/setup` |
| 账号创建 | 完成 Passkey + TOTP + 保存恢复码（**恢复码只显示一次**） |
| 重新登录 | 登出后用 Passkey + TOTP 登录成功 |
| 发文章 | 新建并发布一篇，前台能看到，封面图能显示 |
| 发动态 | 发布一条，前台时间线可见 |
| 考试闭环 | 建考试 → 导名单与题目 → 开放 → 手机扫码进入 → 提交 → 后台看统计与导出 |
| 抓拍鉴权 | 匿名访问 `/uploads/proctor/...` 返回 404；登录后经接口能看图 |
| 导出 | Excel / CSV / JSON / PDF 四种都能下载且内容非空 |
| 搜索 | 文章能被搜到（若启用） |
| AI | 启用时待办页出现「AI 解析」（若启用） |

## 七、移动端与隐私

- [ ] 手机浏览器能正常打开考试页并完成作答（考场常见场景）
- [ ] 考生端首次进入会弹出知情同意，拒绝屏幕共享时**不阻断答题**（降级为仅切屏检测）
- [ ] 抓拍保留 30 天的清理策略已确认（规划书 3.4 / 11.11）
- [ ] 备份中的抓拍可能含已过期图片，属预期行为

## 八、回滚预案

出问题时按以下顺序处理，**不要先改代码**。因为发布物是整包目录，回滚的第一步是
**换目录**而不是 `git checkout`：

1. 停容器：`docker stop qingci-web`
2. 换回上一版目录：`mv qingci-web qingci-web-broken && mv qingci-web-prev qingci-web`
3. 起容器：`docker start qingci-web`（启动命令会自动重装依赖 / 迁移 / 起 uvicorn）
4. 若本次有迁移：`docker exec qingci-web alembic downgrade -1`，
   或恢复 `.backups/` 里迁移前那份备份
5. 确认健康检查通过、后台能登录、前台能打开
6. 搜索索引全量重建一次

> 目录换掉后容器里的项目目录是同一个宿主路径，因此**不需要重建容器**，
> `docker restart` 即可让新代码生效。

详细步骤见 `docs/backup-restore.md` 与 `docs/deploy-guide.md` 第 18–21 步。
