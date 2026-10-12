# 上线前检查清单（P10）

对应 `docs/plan.md` 第十四章。按顺序走完，每项都有可执行的验证方式；
「看着没问题」不算通过。

---

## 一、环境变量（`backend/.env`）

| 项 | 要求 | 验证 |
|---|---|---|
| `APP_ENV` | `production` | `curl -s /api/health \| grep production` |
| `SECRET_KEY` | **必须重新生成**，≥48 字符随机串 | `python -c "import secrets; print(secrets.token_urlsafe(48))"` |
| `FERNET_KEY` | 重新生成，且**单独离线保管**（换掉它等于作废已绑定的 TOTP） | `python -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())"` |
| `DATABASE_URL` | 指向生产库；密码里的 `@` 等字符要百分号转义 | `alembic current` 能连上 |
| `RP_ID` | `admin.<你的域名>` | 登录一次 Passkey，成功即正确 |
| `RP_ORIGIN` | `https://admin.<你的域名>` | 同上；不一致时 `navigator.credentials` 抛 SecurityError |
| `SITE_DOMAIN` / `SITE_URL` | 主域名 | 打开 `robots.txt` 看 `Sitemap:` 是否指向正确域名 |
| `CORS_ORIGINS` | 只列真实用到的来源，**不要 `*`** | 见 `app/core/config.py` 的 `cors_origin_list` |
| `EXPOSE_ERROR_DETAIL` | 留空或 `false` | 故意发一个非法请求，响应体里不应有 `detail` |
| `API_DOCS_ENABLED` | 留空或 `false` | `curl -o /dev/null -w '%{http_code}' /docs` 应为 404 |
| `MEILI_MASTER_KEY` | 与 Meilisearch 启动参数一致，强随机 | `curl /api/search/status` 返回 `available: true` |
| `AI_ENABLED` | 按需；关闭时前端自动隐藏入口 | 待办页不应出现「AI 解析」 |

> `.env` **不入版本库、不随常规备份流转**，单独离线保管。

## 二、数据与迁移

```bash
cd /www/wwwroot/qingci-web/backend
.venv/bin/python -m alembic current     # 应等于代码里的 head
.venv/bin/python -m alembic check       # 应输出 No new upgrade operations detected
```

- [ ] 迁移已执行到 head
- [ ] **已有一份可用的数据库备份**（`deploy.sh` 在迁移前会自动导出一份到 `.backups/`）
- [ ] 1Panel 的每日 03:00 备份任务已创建且执行记录为成功
- [ ] 上传目录已纳入备份（每周一次，保留 4 份）

## 三、反向代理（1Panel + OpenResty）

- [ ] 五个子域名站点已建：`www` / `blog` / `share` / `admin` / `exam`，均反代 `127.0.0.1:8000`
- [ ] 根域名 301 跳到 `www`
- [ ] 各站点证书已申请且自动续期开启
- [ ] 前端产物由站点静态目录直服，SPA 回退到 `index.html`
- [ ] **`/api` 转发时带上 `X-Real-IP` 与 `X-Forwarded-For`**
      （否则监考记录的 IP 全是代理地址，见规划书 11.6）
- [ ] **`location ^~ /uploads/proctor/ { return 404; }` 已配置**
      —— 漏了这条，考生的屏幕截图就是公开可下载的

**验证抓拍确实被挡住**（最关键的一条）：

```bash
# 先用后台登录态拿一张真实抓拍 id，再匿名请求
curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp
# 期望 404；若返回 200，立刻停下修配置
```

## 四、服务与进程

```bash
cd /www/wwwroot/qingci-web/backend
./manager.sh start      # 启动后会自己做健康检查
./manager.sh status     # 应输出「运行中」+「健康检查通过」
```

- [ ] `manager.sh start` 的健康检查通过
- [ ] 1Panel「计划任务」里已加开机执行 `bash .../manager.sh start`
- [ ] `GET /api/health` 返回 `code: 0`
- [ ] `GET /api/health/db` 返回 `database: up`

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

出问题时按以下顺序处理，**不要先改代码**：

1. 停服务：`./manager.sh stop`
2. 回退代码：`git checkout <上一个可用版本>`
3. 若本次有迁移，恢复迁移前的那份备份（`deploy.sh` 已导出到 `.backups/`）
4. `alembic upgrade head`（或 `downgrade` 到对应版本）
5. 重新构建前端（前端产物与后端版本必须配套）
6. `./manager.sh start`，确认健康检查通过
7. 搜索索引全量重建一次

详细步骤见 `docs/backup-restore.md`。
