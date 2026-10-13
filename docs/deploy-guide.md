# 部署指南（上传文件到服务器）

对应 `docs/plan.md` 第十四章。本指南的起点是 **开发机上跑通的代码**，
终点是 **服务器上稳定提供服务的站点**。

> **为什么不是「git clone 再 pull」**
>
> 这台服务器上没有 Git，也不该有。生产的发布物是**一个自包含的压缩包**：
> 里面带着已经构建好的前端产物，服务器上不需要 Node，不需要 npm，
> 只需要一个 Python 运行环境。这样做的两个直接好处：
>
> 1. **发布即快照**。包里是什么，服务器上就运行什么。不存在「服务器上偶发
>    多出几个本地改动」这种只能靠 `git status` 才发现的问题。
> 2. **回滚是换目录**，不是 `git checkout`。上一版目录原封不动留着，
>    出问题几秒钟就能切回去，不用等重新拉代码 + 重装依赖。
>
> 代价是每次发版都要在开发机上构建一次。这是值得的。

---

## 一、总览：一次发版长什么样

```
开发机                                    服务器
──────────────────────────────           ──────────────────────────────
./release.sh
  ├─ 跑门禁（后端 pytest + 前端 type-check/test）
  ├─ 构建前端 → frontend/dist
  └─ 打包 → release/qingci-web-<版本>-<时间>.tar.gz
                                          tar -xzf ... -C /www/wwwroot/
scp 上传 ───────────────────────────────▶
                                          ./deploy.sh
                                            ├─ 备份数据库
                                            ├─ 装后端依赖
                                            ├─ alembic upgrade head
                                            └─ manager.sh restart
                                          （健康检查通过才算成功）
```

首次部署多两步：建数据库、建虚拟环境、填 `.env`、配反向代理、跑初始化引导。
下面按顺序讲。

---

## 二、准备开发机（本地构建环境）

开发机上需要：

| 工具 | 用途 | 检查 |
|---|---|---|
| Node 20+ / npm | 构建前端 | `node --version` |
| Python 3.11+ | 跑打包前的后端测试 | `python3 --version` |
| bash | 执行 `release.sh` | Windows 用 Git Bash |
| `scp` 或 1Panel 文件管理器 | 上传 | — |

首次在开发机上准备：

```bash
# 1. 后端依赖（打包前的测试需要）
cd backend
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt          # Windows: .venv/Scripts/pip.exe

# 2. 前端依赖
cd ../frontend
npm ci
```

开发机**不需要**填生产用的 `.env`——`.env` 是服务器上的东西，不进发布包。

---

## 三、准备服务器

### 3.1 装什么

在 1Panel 里：

1. **MySQL 8.0+**（应用商店安装）
2. **Python 运行环境 3.11+**（用于 `python3 -m venv`；只装 Python 本体即可，不装运行环境容器）
3. **OpenResty**（网站功能）
4. 可选：**Meilisearch**（不装则 `MEILI_ENABLED=false`，其余功能不受影响）

> 服务器上**不需要 Node**。前端在开发机构建好后随包带上来。

### 3.2 建数据库

1Panel「数据库」→ 新建：

- 数据库名：`qingci_web`
- 字符集：`utf8mb4`
- 排序规则：`utf8mb4_unicode_ci`

记下用户名与密码，下一步要写进 `.env`。

也可以在服务器上手工建：

```sql
CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
```

### 3.3 规划目录

```
/www/wwwroot/qingci-web/          ← 当前版本（发布包解压到这里）
├── backend/
│   ├── app/
│   ├── alembic/
│   ├── .venv/                    ← 部署脚本创建
│   ├── .env                      ← 部署脚本生成，手工填写
│   ├── logs/                     ← 运行产物
│   ├── uploads/                  ← 用户上传（含考试抓拍，必须纳入备份）
│   ├── requirements.txt
│   └── manager.sh
├── frontend/
│   └── dist/                     ← 开发机构建好，随包带上来
├── deploy/openresty/             ← 站点配置模板
├── docs/
├── deploy.sh
└── release.sh
```

保留上一版用于快速回滚：

```
/www/wwwroot/qingci-web-20261013_120000/    ← 旧版本目录，原样留着
/www/wwwroot/qingci-web -> ...              ← 当前版本
```

> **`uploads/` 是用户数据，不属于发布包**。发布包里刻意排除了它。
> 升级时用「解压到**新目录**、然后把 `uploads/` 与 `.env` 移过去」的方式，
> 不要直接覆盖解压到旧目录上，否则用户上传的文件会被包里的空目录顶掉。
> 见 5.3 的升级脚本写法。

---

## 四、发布包怎么来的

在**开发机**上：

```bash
cd /path/to/qingci-web

./release.sh                     # 跑门禁 → 构建前端 → 打包
./release.sh --no-frontend       # 本次没改前端，省掉几分钟构建
./release.sh --skip-checks       # 急着重发且刚验证过，跳过门禁（不建议）
./release.sh --out /tmp          # 换个输出目录
```

产物：

```
release/qingci-web-<版本>-<时间戳>.tar.gz
release/qingci-web-<版本>-<时间戳>.tar.gz.sha256    ← 校验和
release/qingci-web-latest.tar.gz                    ← 固定名字的副本
```

包里有什么、没什么：

| 包含 | 排除 |
|---|---|
| `backend/app`、`backend/alembic`、`requirements.txt`、`manager.sh` | `.venv/`（服务器上重建） |
| `frontend/dist`（**已构建**） | `frontend/src`、`node_modules`、`package.json` |
| `deploy/`、`docs/`、`README.md` | `.git/` |
| `deploy.sh`、`release.sh`、`BUILD-INFO.txt` | **`.env`、`logs/`、`uploads/`、`.backups/`** |

> **`.env` 永远不进发布包**。它含 `SECRET_KEY`、`FERNET_KEY` 与数据库口令，
> 泄露等于把后台交给别人。发布包可以随便传，`.env` 要单独保管。

打包结束时会打印上传与解包的命令，直接照抄即可。

---

## 五、上传与部署

### 5.1 上传

三种方式任选：

```bash
# A. scp（最直接）
scp release/qingci-web-latest.tar.gz root@<服务器IP>:/tmp/

# B. 先在服务器上核对校验和（推荐，能挡住「传了一半」）
scp release/qingci-web-latest.tar.gz{,.sha256} root@<服务器IP>:/tmp/
ssh root@<服务器IP> "cd /tmp && sha256sum -c qingci-web-latest.tar.gz.sha256"

# C. 1Panel 面板：文件 → /tmp → 上传
#    大文件（几十 MB）走面板更稳，断点续传友好
```

### 5.2 首次部署

```bash
# 1. 解包
cd /www/wwwroot
tar -xzf /tmp/qingci-web-latest.tar.gz
# 解出来是 qingci-web-<版本>-<时间戳>/，改名成固定路径
mv qingci-web-* qingci-web
cd qingci-web
chmod +x deploy.sh release.sh backend/manager.sh

# 2. 生成 .env（脚本会停下并提示要填什么）
./deploy.sh --first-run

# 3. 按提示填 backend/.env（见下一节），然后正式跑
./deploy.sh
```

`--first-run` 做了三件事：从 `.env.example` 生成 `backend/.env`（权限 600）、
创建虚拟环境、然后**故意停下**让你确认必填项。填完再跑 `./deploy.sh` 即可。

想先看现状不动手：

```bash
./deploy.sh --check-only      # 只读检查：目录、前端产物、.env、虚拟环境、当前迁移版本
```

### 5.3 `.env` 必填项

```bash
APP_ENV=production
SECRET_KEY=...          # python3 -c "import secrets; print(secrets.token_urlsafe(48))"
DATABASE_URL=mysql+asyncmy://root:<密码>@127.0.0.1:3306/qingci_web
FERNET_KEY=...          # python3 -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())"
RP_ID=admin.<你的域名>
RP_ORIGIN=https://admin.<你的域名>
SITE_DOMAIN=<你的域名>
CORS_ORIGINS=https://www.<域名>,https://blog.<域名>,https://share.<域名>,https://admin.<域名>,https://exam.<域名>
```

三个最容易踩的坑：

1. **密码里的 `@ : / ? #` 必须百分号转义**。`p@ss` 要写成 `p%40ss`，
   否则 SQLAlchemy 会把 `@` 当成主机分隔符，报「invalid DSN」。
2. **`SECRET_KEY` 与 `FERNET_KEY` 必须重新生成**，不能用 `.env.dev` 里的。
   `FERNET_KEY` 换掉等于**作废所有已绑定的 TOTP**（密钥被重新加密后旧密文解不开）。
3. **`RP_ID` / `RP_ORIGIN` 必须与实际访问域名逐字符一致**。写错不报配置错误，
   而是在用户登录时由浏览器抛 `SecurityError` —— 现场很难联想到配置。

完整变量清单见 `backend/.env.example` 的注释与 `docs/launch-checklist.md` 第一节。

### 5.4 之后的每次发版

```bash
# 开发机
./release.sh
scp release/qingci-web-latest.tar.gz root@<服务器>:/tmp/

# 服务器
cd /www/wwwroot
tar -xzf /tmp/qingci-web-latest.tar.gz
NEW=$(ls -dt qingci-web-2* | head -1)
cp -r qingci-web/.env          "$NEW/.env"
cp -r qingci-web/backend/uploads "$NEW/backend/uploads"
mv qingci-web qingci-web-prev && mv "$NEW" qingci-web
cd qingci-web && ./deploy.sh
```

把上面这段存成服务器上的 `upgrade.sh` 会更省事；关键是**先备份旧目录，
再把 `.env` 与 `uploads` 迁过去**——这两样是发布包里没有的。

`deploy.sh` 的可用开关：

| 开关 | 用途 |
|---|---|
| `--skip-deps` | `requirements.txt` 没变，跳过 pip install |
| `--skip-migrate` | 没有数据库结构变更 |
| `--no-restart` | 只做准备，稍后自己挑时间重启 |
| `--no-backup` | 跳过迁移前自动备份（**不建议**） |
| `--check-only` | 只读检查，不做任何变更 |

### 5.5 部署脚本的设计取舍

**任一环节失败立即中止。** 每个关键步骤都是 `|| fail`。带着半成品继续往后跑
（尤其是还去重启服务）是部署脚本最危险的失误。

**迁移前自动备份，并校验备份完整性。** `mysqldump` 失败时会留下半截文件，
所以判据不是「文件存在」，而是文件里有 `Dump completed` 标记。

**用目录锁防并发。** 两次部署同时跑会让迁移撞车。`mkdir` 是原子的，
比 `flock` 更可移植。锁目录 `.deploy.lock` 里记着持锁 PID，异常退出时可以直接删掉。

**`logs/` 与 `uploads/` 在部署时确保存在。** 发布包刻意排除了它们，
而缺了目录 uvicorn 起不来、上传会 500。

---

## 六、反向代理（1Panel + OpenResty）

### 6.1 建站点

在 1Panel「网站」里为每个域名建站，类型选「反向代理」，目标 `http://127.0.0.1:8000`：

| 域名 | 类型 | 说明 |
|---|---|---|
| `example.com` | 重定向 | 301 → `https://www.example.com` |
| `www.example.com` | 反向代理 | 首页 |
| `blog.example.com` | 反向代理 | 文章 |
| `share.example.com` | 反向代理 | 动态 |
| `admin.example.com` | 反向代理 | 后台（**也是 WebAuthn 的 RP 域名**） |
| `exam.example.com` | 反向代理 | 考生答题 |

六个域名服务的是**同一份前端产物**：前端按 `window.location.hostname` 决定挂哪组路由
（见 `frontend/src/router/index.ts`），因此不需要为每个子域名单独构建。

### 6.2 合并 location 片段

把 `deploy/openresty/qingci-locations.conf` 的内容合并进每个站点的 server 块。
完整示例见 `deploy/openresty/qingci-web.conf.example`。

**顺序很重要**：`/uploads/proctor/` 的拒绝规则必须排在 `/uploads` 静态目录**之前**。

### 6.3 三处漏了就出事的地方

#### ① 抓拍拒绝规则（**最严重**）

```nginx
location ^~ /uploads/proctor/ { return 404; }
```

漏了这条，**考生的屏幕截图就是公开可下载的**。应用层虽然有拦截路由，
但生产由 OpenResty 直服 `/uploads`，会绕过应用。

验证方式（上线前必做）：

```bash
# 先用后台登录态拿一张真实抓拍 id，再匿名请求
curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp
# 期望 404。若返回 200，立刻停下修配置。
```

#### ② 真实客户端 IP

```nginx
proxy_set_header X-Real-IP       $remote_addr;
proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
```

少了这两行，**监考记录里的 IP 全是代理地址**（`127.0.0.1`），
同一 IP 多学号的异常检测就完全失效了。

#### ③ `index.html` 不缓存

```nginx
location = /index.html { add_header Cache-Control "no-cache, must-revalidate"; }
```

带哈希的 `/assets/` 可以永久缓存，但 `index.html` 一旦被缓存，
发版后用户拿到的还是旧入口，会加载到已被删掉的旧 chunk，报错却看不出原因。

---

## 七、首次初始化

1. 打开 `https://admin.<你的域名>` → 应自动跳到 `/setup`
2. 创建账号：设置密码 → 绑定 Passkey → 绑定 TOTP → **保存恢复码**
   （恢复码**只显示一次**，丢了就没了）
3. 进后台「站点设置」填站点名、备案号、导航等
4. 可选：若启用了 Meilisearch，跑一次全量重建：

   ```bash
   curl -X POST https://admin.<域名>/api/search/rebuild -H "Cookie: qingci_session=<管理员会话>"
   ```

5. 按 `docs/launch-checklist.md` 逐项自检

---

## 八、回滚

出问题时按顺序处理，**不要先改代码**。

### 8.1 快（手动换目录）

```bash
cd /www/wwwroot
mv qingci-web qingci-web-broken
mv qingci-web-prev qingci-web      # 或任何上一版目录
cd qingci-web
./deploy.sh --skip-deps            # 依赖通常没变；迁移视情况加 --skip-migrate
```

### 8.2 若本次有数据库结构变更

```bash
cd /www/wwwroot/qingci-web/backend
./manager.sh stop

# 法一：回退迁移（只写 drop_table 的 downgrade，本项目已实测可用）
.venv/bin/python -m alembic downgrade -1

# 法二：恢复迁移前的备份（deploy.sh 已导出到 .backups/）
mysql -h 127.0.0.1 -u root -p -e "DROP DATABASE IF EXISTS qingci_web;
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
mysql -h 127.0.0.1 -u root -p qingci_web < ../.backups/qingci_web_YYYYMMDD_HHMMSS.sql

./manager.sh start
```

> 备份文件同样是「看 `Dump completed` 标记」而不是「看文件存不存在」。

### 8.3 回滚后自检

| 检查项 | 方式 |
|---|---|
| 服务存活 | `GET /api/health` 返回 `code: 0` |
| 数据库连通 | `GET /api/health/db` 返回 `database: up` |
| 迁移版本 | `alembic current` 与这版代码期望一致 |
| 后台可登录 | Passkey + TOTP 登录一次 |
| 前台可打开 | 首页、一篇文章详情、一条动态 |
| 图片可访问 | 抽查一条文章的封面图 URL |
| 搜索 | 若启用，重建一次索引后能搜到文章 |

详细步骤见 `docs/backup-restore.md`。

---

## 九、日常运维

```bash
cd /www/wwwroot/qingci-web/backend
./manager.sh start|stop|restart|status|health
./manager.sh logs 100      # 看应用日志尾部
```

两个日志文件，职责不同，**不要合并**：

| 文件 | 内容 | 轮转 |
|---|---|---|
| `logs/app.log` | 应用自身日志（loguru 写） | 自动轮转，保留 30 天 |
| `logs/manager.log` | 进程 stdout/stderr（uvicorn 启动信息、未捕获的崩溃栈） | 不轮转，量大时手工清理 |

`manager.sh` 启动后会**轮询健康检查**，不是只报告「进程起来了」。
配置错误、端口被占、迁移没跑都会让进程活着但不服务，所以判据是
`/api/health` 真的返回了，而不是 `kill -0` 成功。

开机自启：1Panel「计划任务」里加一条开机执行
`bash /www/wwwroot/qingci-web/backend/manager.sh start`。

### 备份

全部由 1Panel 计划任务承担，不在应用内实现。详细策略见 `docs/backup-restore.md`。

| 对象 | 频率 | 保留 | 位置 |
|---|---|---|---|
| MySQL `qingci_web` | 每日 03:00 | 14 份 | `/www/backup/mysql/` |
| `backend/uploads/` | 每周一次 | 4 份 | 本地备份目录 |
| 站点/反代配置 | 随 MySQL 备份 | 14 份 | 同上 |
| Meilisearch 索引 | **不备份** | — | 可从 MySQL 全量重建 |
| `.env` | **单独离线保管** | — | 不随常规备份流转 |

---

## 十、本地验证发布包（可选但推荐）

发布包最怕「传上去才发现解不开」。可以在开发机上先把包解开、
用本地数据库跑一遍，确认完整：

```bash
# 开发机上
./release.sh --no-frontend
mkdir -p /tmp/pkgtest && tar -xzf release/qingci-web-latest.tar.gz -C /tmp/pkgtest
cd /tmp/pkgtest/qingci-web-*
cp /path/to/qingci-web/backend/.env.dev backend/.env
./deploy.sh --check-only      # 看清单
./deploy.sh --skip-migrate    # 起了个服务在 8000
curl -s http://127.0.0.1:8000/api/health
```

能在开发机上跑通，服务器上就只剩「路径与域名不同」这一类差异了。
