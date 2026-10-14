# 部署指南：从上传文件到服务器上线

对应 `docs/plan.md` 第十四章。

**本指南是按顺序执行的教程**：从第 1 步做到第 21 步，中间不需要跳转查阅。  
每一步都写清**要执行什么**，以及**怎么确认这一步做对了**。

遇到报错时，直接翻到最后面的 [附录 A：排障](#附录-a排障)。

---

## 开始之前

### 这套部署模型长什么样

```
开发机                                        服务器
──────────────────────────────────           ──────────────────────────────────
./release.sh
  ├─ 跑门禁（后端 pytest + 前端 type-check/test）
  ├─ 构建前端 → frontend/dist
  └─ 打包 → release/qingci-web-<版本>-<时间>.tar.gz

scp 上传 ─────────────────────────────────▶  第 7 步  tar -xzf ... -C /opt/
                                             第 8 步  ./deploy.sh --first-run → 生成 .env
                                                      手工填 backend/.env
                                             第 9 步  ./deploy.sh --check-only → 自检
                                             第 10 步 1Panel 建 Python 容器
                                             第 13 步 1Panel 建反代站点
                                             第 11 步 docker restart qingci-web
                                                        └─ 容器启动命令自动：
                                                           装依赖 → alembic upgrade head → uvicorn
                                             ✔ curl /api/health 有响应 = 成功
```

### 三个贯穿全文的前提

理解这三条，后面每一步都能自己想明白为什么。

1. **服务器上没有 Git、没有 Node、不需要 Python。**  
   发布物是**一个自包含的压缩包**：前端已经构建好，后端依赖由容器在启动时安装。
2. **后端跑在 1Panel 的 Python 运行环境容器里**，不在宿主机上直接跑。  
   Python 解释器由容器镜像提供，所以**不需要装 Python、不需要建 venv**。
3. **容器的「项目目录」指向宿主机 `/opt/qingci-web/backend`。**  
   所以代码、`.env`、`uploads/` 都在宿主机上；升级 = 解包覆盖 + 重启容器；回滚 = 换目录。

> **为什么不用 `git pull`**：包里的内容就是服务器上运行的内容，不存在「服务器上  
> 偶发多出几个本地改动」这类只有 `git status` 才发现的问题；回滚也不用等重新拉代码。

### 全程需要的信息，先准备好

填 `.env` 和建站点时会用到，建议先记在一边：

| 需要什么                | 从哪来                    | 示例                                  |
| ------------------- | ---------------------- | ----------------------------------- |
| 服务器 IP / SSH 账号     | 你的云服务商                 | `root@1.2.3.4`                      |
| 主域名                 | 你的域名解析                 | `example.com`                       |
| MySQL 的库名 / 用户 / 密码 | 第 3 步创建时设定             | `qingci_web` / `qingci_web` / `...` |
| MySQL 容器的 IP 或容器名   | 第 3 步建库时从 1Panel 容器列表看 | `172.18.0.2`                        |

### 全程时间预期

- **首次部署**：30–45 分钟（含装软件、建库、建容器、填 `.env`、配反代、跑初始化）。
- **之后每次发版**：3–5 分钟。

---

# 第一部分：准备开发机（打包环境）

## 第 1 步：装好开发机依赖

只在**第一次**部署前做一次。之后每次发版直接跳到第 5 步。

需要的东西：

| 工具                   | 用途                            | 检查                  |
| -------------------- | ----------------------------- | ------------------- |
| Node 20+ / npm       | 构建前端                          | `node --version`    |
| Python 3.11+         | 跑打包前的后端测试                     | `python3 --version` |
| bash                 | 执行 `release.sh` / `deploy.sh` | Windows 用 Git Bash  |
| `scp` 或 1Panel 文件管理器 | 上传发布包                         | —                   |

安装依赖：

```bash
# 1. 后端依赖（打包前的测试需要）
cd backend
python3 -m venv .venv
.venv/bin/pip install -r requirements.txt          # Windows: .venv/Scripts/pip.exe

# 2. 前端依赖
cd ../frontend
npm ci
```

**确认做对了**：`backend/.venv` 与 `frontend/node_modules` 都存在。

> 开发机**不需要**填生产用的 `.env` —— `.env` 是服务器上的东西，不进发布包。  
> 这里的 venv 只服务于**开发机上的打包前测试**；服务器上既不需要 Python，也不需要建虚拟环境。

---

# 第二部分：准备服务器

## 第 2 步：安装 MySQL 与 OpenResty

在 1Panel 应用商店里安装：

1. **MySQL 8.0+**
2. **OpenResty**（网站功能会自动带上）
3. *可选*：**Meilisearch**（不装就在 `.env` 里设 `MEILI_ENABLED=false`，其余功能不受影响）

**确认做对了**：1Panel「容器」列表里能看到 `1Panel-mysql-xxxx` 与 `1Panel-openresty-xxxx` 两行，状态是 `Running`。

> **服务器上不需要 Node**（前端在开发机构建好随包带上来）。  
> **也不需要装 Python、不需要建 venv**（后端跑在容器里，见第 10 步）。

## 第 3 步：建数据库

1Panel「数据库」→「MySQL」→ 新建：

| 字段       | 填什么                         |
| -------- | --------------------------- |
| 数据库名     | `qingci_web`                |
| 字符集      | `utf8mb4`                   |
| 排序规则     | `utf8mb4_unicode_ci`        |
| 用户名 / 密码 | 自己设，**记下来，第 8 步要写进 `.env`** |

1Panel 通常会同时创建同名用户。若没有，在「用户」里单独建一个并授权给 `qingci_web`。

**顺便记下 MySQL 容器的 IP**（第 8 步填 `DATABASE_URL` 要用）：

```bash
# 在服务器上执行；把 1Panel-mysql-xxxx 换成你实际的容器名
docker inspect 1Panel-mysql-xxxx --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}'
# 输出形如 172.18.0.2 —— 也可以直接用容器名代替 IP
```

> ⚠️ **为什么不能填 `127.0.0.1`**：后端跑在**另一个容器**里，那个容器的 `127.0.0.1`  
> 指的是它自己，不是 MySQL。容器之间必须用**容器 IP 或容器名**互访。

**确认做对了**：1Panel 数据库列表里点「连接信息」能看到 `qingci_web` 库与对应用户，  
且上面的命令打印出一个 `172.x.x.x` 地址。

> 也可以手工建库（在 MySQL 容器的终端里执行）：
>
> ```sql
> CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
> ```

## 第 4 步：规划目录

```bash
mkdir -p /opt
```

目录结构最终会是这样：

```
/opt/qingci-web/                 ← 当前版本（发布包解压到这里并改名）
├── backend/                     ← **容器的「项目目录」指向这里**
│   ├── app/
│   ├── alembic/
│   ├── .env                     ← 部署脚本生成，手工填写（不进发布包）
│   ├── logs/                    ← 应用日志（loguru 写）
│   ├── uploads/                 ← 用户上传（含考试抓拍，**必须纳入备份**）
│   ├── requirements.txt
│   └── manager.sh               ← 保留备用（本地开发用），生产由容器接管
├── frontend/
│   └── dist/                    ← 开发机构建好，随包带上来
├── deploy/openresty/            ← 站点配置模板
├── docs/
├── deploy.sh
└── release.sh

/opt/qingci-web-prev/            ← 上一版，用于秒级回滚（首次部署时不存在）
```

**确认做对了**：`ls /opt` 无报错，`mkdir -p /opt` 是幂等的。

> **没有 `.venv/`**：依赖装在容器镜像的 site-packages 里，不落项目目录。  
> **`uploads/` 与 `.env` 不属于发布包**：它们是用户数据与密钥，升级时要单独迁过去。

---

# 第三部分：打包与上传

## 第 5 步：在开发机上打包

```bash
cd /path/to/qingci-web
./release.sh                     # 跑门禁 → 构建前端 → 打包
```

常用变体：

```bash
./release.sh --no-frontend       # 本次没改前端，省掉几分钟构建
./release.sh --skip-checks       # 刚验证过、急着重发，跳过门禁（不建议）
./release.sh --out /tmp          # 换个输出目录
```

> **Windows 上怎么跑**：`release.sh` 是 POSIX bash 脚本，**不能在 cmd / PowerShell 里
> 直接执行**，需要 Git Bash。两种方式任选：
>
> ```cmd
> REM 方式一：包装脚本（推荐，可双击，也可在 cmd / PowerShell 里调用）
> release.cmd
> release.cmd --no-frontend
>
> REM 方式二：显式调 Git Bash
> "C:\Program Files\Git\bin\bash.exe" -lc "cd /d/Project/qingci-web && ./release.sh"
> ```
>
> `release.cmd` 只是个包装：自动定位 `bash.exe`、把 Windows 路径转成 bash 能认的
> 正斜杠形式，再委托给 `release.sh`，参数原样透传。
> 脚本依赖的 `tar` / `sha256sum` / `du` / `find` 由 Git Bash 自带；`node` / `npm` 需在
> PATH 中；Python 用的是 `backend/.venv/Scripts/python.exe` **绝对路径**——不依赖 PATH，
> 正好避开 Microsoft Store 的 `python` 占位符。

产物在 `release/`：

```
release/qingci-web-<版本>-<时间戳>.tar.gz
release/qingci-web-<版本>-<时间戳>.tar.gz.sha256    ← 校验和
release/qingci-web-latest.tar.gz                    ← 固定名字的副本
```

打包结束时会直接打印上传与解包命令，可以照抄。

**确认做对了**：`ls -lh release/qingci-web-latest.tar.gz` 能看到文件，且大小合理（几十 MB）。

> **包里有什么**：`backend/app`、`backend/alembic`、`requirements.txt`、`manager.sh`、  
> `frontend/dist`（已构建）、`deploy/`、`docs/`、`deploy.sh`、`release.sh`、`BUILD-INFO.txt`。  
> **包里没有什么**：`.venv/`、`frontend/src`、`node_modules`、`.git/`，以及  
> **`.env`、`logs/`、`uploads/`、`.backups/`**。  
> `.env` 含 `SECRET_KEY`、`FERNET_KEY` 和数据库口令，泄露等于把后台交出去 ——  
> 发布包可以随便传，`.env` 要单独保管。

## 第 6 步：上传到服务器

在**开发机**上执行（推荐带校验和，能挡住「传了一半」）：

```bash
scp release/qingci-web-latest.tar.gz{,.sha256} root@<服务器IP>:/tmp/
ssh root@<服务器IP> "cd /tmp && sha256sum -c qingci-web-latest.tar.gz.sha256"
```

也可以走 1Panel 面板：**文件 → /tmp → 上传**（大文件断点续传更稳）。

**确认做对了**：最后一条命令输出 `qingci-web-latest.tar.gz: OK`。

## 第 7 步：解包到 /opt

在**服务器**上执行：

```bash
cd /opt
tar -xzf /tmp/qingci-web-latest.tar.gz

# 包内顶层目录名是 qingci-web-<版本>-<时间戳>，取刚解出来的那个
NEW=$(ls -dt qingci-web-* | grep -v '^qingci-web-prev$' | head -1)
mv "$NEW" qingci-web          # 改名成固定路径
cd qingci-web
chmod +x deploy.sh release.sh
```

**确认做对了**：

```bash
ls /opt/qingci-web/deploy.sh /opt/qingci-web/backend/requirements.txt
ls /opt/qingci-web/frontend/dist/index.html
```

三个文件都在就对了。`frontend/dist/index.html` 缺失会导致站点打开是空白（见附录 A.4）。

> 上面是**首次部署**的写法（此时 `/opt` 下只有刚解出来的一个 `qingci-web-*`）。  
> **后续发版不要照抄「改名成 qingci-web」** —— `/opt/qingci-web` 已存在，直接改名会冲突。  
> 后续流程见 **第 18 步（常规发版）**，它会把旧版留作 `qingci-web-prev`。

---

# 第四部分：配置后端

## 第 8 步：生成并填写 `.env`

```bash
cd /opt/qingci-web
./deploy.sh --first-run
```

`--first-run` 从 `.env.example` 生成 `backend/.env`（权限 600），然后**故意停下**，提示你填必填项。

用编辑器打开 `/opt/qingci-web/backend/.env`，填好这些：

```bash
APP_ENV=production
SECRET_KEY=...          # python3 -c "import secrets; print(secrets.token_urlsafe(48))"
DATABASE_URL=mysql+asyncmy://qingci_web:<密码>@<MySQL容器IP>:3306/qingci_web
FERNET_KEY=...          # python3 -c "from cryptography.fernet import Fernet; print(Fernet.generate_key().decode())"
RP_ID=admin.<你的域名>
RP_ORIGIN=https://admin.<你的域名>
SITE_DOMAIN=<你的域名>
CORS_ORIGINS=https://www.<域名>,https://blog.<域名>,https://share.<域名>,https://admin.<域名>,https://exam.<域名>
```

### 填 `DATABASE_URL` 前必须知道的一件事

**主机位要填 MySQL 容器的 IP（第 3 步记下的那个）**，不是 `127.0.0.1`。

因为后端跑在**容器**里，它自己的 `127.0.0.1` 指向它自己，连不到 MySQL。  
（对照组：第 10 步的反代目标**反而要**填 `127.0.0.1:8000`，  
因为发起连接的是 host 网络的 OpenResty。判断依据始终是「谁在发起连接、在哪个网络命名空间」。）

各种写法对错：

| 写法                                   | 结果                                          |
| ------------------------------------ | ------------------------------------------- |
| **MySQL 容器 IP（如 `172.18.0.2`）**      | ✅ 正确。同一 docker 网络内直连，最稳                     |
| **MySQL 容器名（如 `1Panel-mysql-xxUh`）** | ✅ 也对，且容器重建后名字不变，比记 IP 可靠                    |
| `127.0.0.1` / `localhost`            | ❌ 容器里指的是**后端容器自己**，连不到 MySQL                |
| `host.docker.internal`               | ❌ 面向 Docker Desktop；1Panel 的 Linux 环境没有内置解析 |
| `172.17.0.1`（默认 bridge 网关）           | ❌ 1Panel 的 MySQL 也在容器里，网关不对                 |

### 三个最容易踩的坑

1. **密码里的 `@ : / ? #` 必须百分号转义**。`p@ss` 要写成 `p%40ss`，  
   否则 SQLAlchemy 会把 `@` 当成主机分隔符，报「invalid DSN」。
2. **`SECRET_KEY` 与 `FERNET_KEY` 必须重新生成**，不能用 `.env.dev` 里的。  
   `FERNET_KEY` 换掉等于**作废所有已绑定的 TOTP**（密钥被重新加密后旧密文解不开）。
3. **`RP_ID` / `RP_ORIGIN` 必须与实际访问域名逐字符一致**。写错不报配置错误，  
   而是在用户登录时由浏览器抛 `SecurityError` —— 现场很难联想到配置。

### 非必填项可以留空

写 `KEY=`（等号后什么都不写）是**合法**的，等于不设置、回落到默认值。

- 可空开关 `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` 留空 = 「跟随环境」；
- `AI_*` 与 `SITE_URL` 留空 = 「不启用」。

**必填项留空等同于没填**，会报 `missing`。

**确认做对了**：`ls -l /opt/qingci-web/backend/.env` 存在，且四个必填项（`SECRET_KEY` /  
`DATABASE_URL` / `FERNET_KEY` / `RP_ID`）都有真实值、没有留下 `CHANGE_ME`。

## 第 9 步：自检（`.env` 填完之后）

```bash
cd /opt/qingci-web
./deploy.sh --check-only
```

只读检查，不做任何变更：目录、前端产物、`.env` 存在性与必填项、数据库连通、当前迁移版本。

**确认做对了**：没有 `FAIL` 项。数据库连通那一项失败时，回第 8 步确认主机位填的是  
**MySQL 容器的 IP 或容器名**。

---

# 第五部分：创建容器

## 第 10 步：创建 Python 运行环境容器

1Panel「运行环境」→「Python」→ 右上角「创建」，按下表填：

| 字段       | 填什么                                  |
| -------- | ------------------------------------ |
| 名称       | `qingci-web`（容器列表里显示的名字，随便取）         |
| **项目目录** | `/opt/qingci-web/backend`（宿主机上的真实路径） |
| **启动命令** | 见下方（**一行粘完**）                        |
| 应用       | `Python`                             |
| 版本       | **`3.11` 或更高**（实测 3.14.7 全部依赖可装可导入）  |
| 容器名称     | `qingci-web`（Docker 容器名）             |
| **端口**   | `127.0.0.1:8000` → `8000`（**必填**，见下） |
| 环境变量     | **留空**（配置统一走 `backend/.env`）         |
| 挂载       | **不需要**（项目目录已经是宿主目录）                 |


**启动命令**（一整行，直接粘）：

```bash
pip install --no-cache-dir -i https://pypi.tuna.tsinghua.edu.cn/simple -r requirements.txt && alembic upgrade head && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
```

> ⚠️ **粘完检查末尾**：1Panel 的输入框较窄，长命令容易被**截断显示**。  
> 保存前点一下输入框、按 `End` 键，确认末尾是完整的 `--workers 2`，而不是停在 `u`。  
> 截断的启动命令会因为半截 token 不是合法命令而立即退出 → 无限重启。

这条命令的四个要点：

1. **`&&` 串联**：装依赖 → 跑迁移到 head → 起服务。任一环节失败就整个不启动 ——  
   比「起来了但表结构是旧的」好排查得多。
2. **`-i https://pypi.tuna.tsinghua.edu.cn/simple`** 走清华 TUNA 镜像源。  
   默认从 `pypi.org` 拉包国内常常几十 KB/s，换源后一般十几秒装完。**只影响速度，不影响正确性。**  
   其他可用源（挑一个顺手的）：
   | 源       | 地址                                                                                 |
   | ------- | ---------------------------------------------------------------------------------- |
   | 清华 TUNA | `https://pypi.tuna.tsinghua.edu.cn/simple`                                         |
   | 阿里云     | `https://mirrors.aliyun.com/pypi/simple/`（建议加 `--trusted-host mirrors.aliyun.com`） |
   | 腾讯云     | `https://mirrors.cloud.tencent.com/pypi/simple/`                                   |
   | 中科大     | `https://pypi.mirrors.ustc.edu.cn/simple/`                                         |
3. **`--host 0.0.0.0`**，不能是 `127.0.0.1`。容器里的 `127.0.0.1` 只绑容器自己，  
   宿主机上的 OpenResty 转发不进来。
4. **`--workers 2`**。Passkey 挑战已用 `StatelessChallengeStore`（HMAC 签名、无服务端状态），  
   多 worker 下不会随机失败。

### 为什么端口映射是「必填」

**1Panel 的 OpenResty 使用 host 网络**，与宿主机共用网络命名空间。  
所以站点配置里的 `proxy_pass http://127.0.0.1:8000` 请求的是**宿主机的 8000 端口**  
—— 只有后端容器做了端口映射，宿主机上才会有这个监听。

**端口栏留空 → 宿主机 8000 上没有东西在听 → 反代全部 502。**

> ⚠️ **绑定地址必须是 `127.0.0.1`，不要填 `0.0.0.0`**。后者会监听所有网卡，  
> 等于把后端 API 直接暴露到公网，绕过 OpenResty 的所有规则 —— 包括  
> `/uploads/proctor/` 的抓拍拒绝规则（见第 14 步 ①）。考生的屏幕截图会变成公开可下载。
>
> （注意区分：第 8 步的 `DATABASE_URL` **不能**填 `127.0.0.1`，因为那是**从后端容器内部**  
> 发起连接。判断依据始终是「谁在发起连接」：  
> · 后端容器 → MySQL：不能填 `127.0.0.1`（容器内它是自己）  
> · OpenResty(host 网络) → 后端：**就是要**填 `127.0.0.1:8000`（宿主机回环））

### 关于容器内路径的说明

日志里可能出现 `/app/app/core/config.py`、`/app/alembic/env.py` —— **这是正常的**。

1Panel 的 Python 镜像把**宿主项目目录挂到容器的 `/app`** 并以 `/app` 为工作目录，  
所以 `/app/...` 等价于宿主机 `/opt/qingci-web/backend/...`。  
**不要为了「消除」它去改「项目目录」字段。**

第 11 步的验证命令会顺带确认这一点。

## 第 11 步：确认容器起来了

```bash
docker restart qingci-web
docker logs -f --tail 100 qingci-web      # 看启动过程，Ctrl+C 退出
```

启动命令分三段（用 `&&` 串联）：**装依赖 → 跑迁移 → 起服务**。  
第一次启动要装几十个包，走清华源一般十几秒到一分钟。

看到 `Application startup complete` 就成功了。然后从**宿主机**确认端口在听：

```bash
curl -s http://127.0.0.1:8000/api/health          # 期望返回 {"code":0,...}
curl -s http://127.0.0.1:8000/api/health/db       # 期望 "database":"up"
```

**确认做对了**：两条 `curl` 都有正常 JSON 响应。

> 若第一条返回 `Connection refused`，说明**端口映射没加**（回第 10 步）。  
> 若第一条通、第二条 `database: down`，是数据库连不上（回第 8 步查主机位）。

## 第 12 步：设置开机自启

1Panel 容器列表里给 `qingci-web` 打开「开机自启」；  
或在「计划任务」里加一条开机执行 `docker start qingci-web`。

**确认做对了**：容器详情页的「开机自启」开关是打开的。

---

# 第六部分：反向代理

## 第 13 步：给 OpenResty 挂载目录、建站点、放配置

这一步分四小步，**顺序不能颠倒**：先让 OpenResty 容器能看见项目目录（13.1），  
再建站（13.2），再放 location 片段（13.3），最后申请证书（13.4）。

### 13.1 给 OpenResty 容器挂载项目目录

**这是最容易漏、漏了必然全站 404 的一步。** 1Panel 的 OpenResty 跑在**容器**里，  
容器内部看不到宿主机的 `/opt/qingci-web`。不挂载的话，后面所有  
`root /opt/qingci-web/frontend/dist` 全部 404。

> **为什么必须由 OpenResty 直接出前端？** 后端 `backend/app/main.py` 只提供  
> `/uploads` 静态目录和 `/api/health`，**不提供前端页面**。所以前端必须由  
> OpenResty 用 `root .../frontend/dist` 直服，不能「全部反代丢给后端」。

操作：1Panel「容器」→ 找到 OpenResty 的容器（名字形如 `1Panel-openresty-xxxx`，  
用 `docker ps` 确认）→ 点「编辑」→ 切到「挂载」标签 → 在最下面那条空行添加：

| 字段        | 填什么                                        |
| --------- | ------------------------------------------ |
| 类型        | **本机目录**（不是「挂载卷」，挂载卷是 Docker 托管卷，宿主机文件进不去） |
| 服务器路径（宿主） | `/opt/qingci-web`                          |
| 容器目录      | `/opt/qingci-web`                          |
| 权限        | **只读**（生产只读，避免容器误写项目文件）                    |
| 传播模式      | 保持默认 `递归私有`                                |

**填之前先确认宿主机目录真实存在**：

```bash
ls -ld /opt/qingci-web /opt/qingci-web/frontend/dist/index.html
```

- 两条都列出 → 直接用 `/opt/qingci-web`。
- 报 `No such file or directory` → 项目不在这个路径。此时**宿主路径填实际路径**，  
  但**容器路径仍填 `/opt/qingci-web`**（`qingci-locations.conf` 里的 `root`/`alias`  
  写死的是容器内路径，改容器侧才要动配置）。

保存后验证挂载生效（容器名替换成实际的）：

```bash
docker exec -it 1Panel-openresty-xxxx ls /opt/qingci-web/frontend/dist/index.html
```

列出文件才算成功，再往下做。

### 13.2 建站点（界面填代理地址）

1Panel「网站」→ 创建网站，类型选「**反向代理**」，目标填 `http://127.0.0.1:8000`  
（OpenResty 与后端在同一宿主机 host 网络下，`127.0.0.1:8000` 就是宿主机上的后端）。

| 域名                  | 类型   | 说明                              |
| ------------------- | ---- | ------------------------------- |
| `example.com`       | 重定向  | 301 → `https://www.example.com` |
| `www.example.com`   | 反向代理 | 首页                              |
| `blog.example.com`  | 反向代理 | 文章                              |
| `share.example.com` | 反向代理 | 动态                              |
| `admin.example.com` | 反向代理 | 后台（**也是 WebAuthn 的 RP 域名**）     |
| `exam.example.com`  | 反向代理 | 考生答题                            |

六个域名服务的是**同一份前端产物**：前端按 `window.location.hostname` 决定挂哪组路由  
（见 `frontend/src/router/index.ts`），**不需要为每个子域名单独构建**。

### 13.3 用项目片段替换 1Panel 生成的 `root.conf`

**先看清楚 1Panel 给了什么。** 建站后，1Panel 会在  
`/opt/1panel/www/sites/<域名>/proxy/root.conf` 自动生成一份默认反代规则，内容大致是：

```nginx
location ~ / {
    proxy_pass http://127.0.0.1:8000;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    ... (ssl / HSTS 等)
}
```

站点主配置里那行 `include /opt/1panel/www/sites/<域名>/proxy/*.conf;` 加载的就是它。

> ⚠️ **这段默认配置对你不适用**：它把**所有请求**都反代给后端 8000，而后端不提供  
> 前端页面（见 13.1 的说明），照用的话站点打开是空白/404。

> ⚠️ **必须「替换」而不是「新增」**：`location ~ /` 带正则修饰符 `~`，在 nginx 里  
> **优先于** `/api/`、`/assets/` 这类无修饰符的前缀 location。只要 `root.conf` 还在，  
> 项目片段里所有前缀规则**就全都不会生效**。所以不能额外放一个 `qingci.conf` 了事。

**操作**（`SITE` 换成实际域名，其余五个域名同样处理；根域名的 301 跳转站点不用换）：

```bash
SITE=/opt/1panel/www/sites/admin.luoqingciya.cn

# 1) 备份 1Panel 默认规则（保留 X-Real-IP 等，回滚时要用）
cp $SITE/proxy/root.conf $SITE/proxy/root.conf.bak

# 2) 用项目片段整体替换
cp /opt/qingci-web/deploy/openresty/qingci-locations.conf $SITE/proxy/root.conf
```

> 💡 片段里已经**自带** `X-Real-IP` / `X-Forwarded-For`（在 `/api/` 那个 location 里），  
> 所以替换掉默认 `root.conf` 不会丢这两行——第 14 步②那条依然满足。

> ⚠️ **片段不能含 `upstream`**：`upstream` 只能写在 `http` 块，而 1Panel 只给编辑  
> `server` 块。本项目的片段已改用 `proxy_pass http://127.0.0.1:8000;` 直写。

> ⚠️ **顺序很重要**：`/uploads/proctor/` 的拒绝规则必须排在 `/uploads` 静态目录**之前**，  
> 且 SPA 兜底 `location /` 必须**最后**。片段内部顺序已排好，不要调整。

放好后校验并重载：

```bash
docker exec -it 1Panel-openresty-xxxx nginx -t && \
docker exec -it 1Panel-openresty-xxxx nginx -s reload
```

**另一种做法**（不推荐）：也可以把片段内容直接粘进站点「配置文件」的 `server {}` 内部，  
但同时要把里面那条 `include .../proxy/*.conf;` 删掉或清空 `root.conf`，否则正则 `~ /` 依旧抢先。

### 13.4 申请证书

各站点申请 Let's Encrypt 证书（1Panel 一键申请 + 自动续期）。

**确认做对了**：浏览器打开 `https://admin.<你的域名>` 能加载出页面（此时会跳 `/setup`）。

## 第 14 步：检查三处漏了就出事的地方

### ① 抓拍拒绝规则（**最严重**）

```nginx
location ^~ /uploads/proctor/ { return 404; }
```

漏了这条，**考生的屏幕截图就是公开可下载的**。应用层虽然有拦截路由，  
但生产由 OpenResty 直服 `/uploads`，会绕过应用。

**验证（上线前必做）**：

```bash
# 先用后台登录态拿一张真实抓拍 id，再匿名请求
curl -o /dev/null -w '%{http_code}\n' https://admin.<域名>/uploads/proctor/1/1/x.webp
# 期望 404。若返回 200，立刻停下修配置。
```

### ② 真实客户端 IP

```nginx
proxy_set_header X-Real-IP       $remote_addr;
proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
```

少了这两行，**监考记录里的 IP 全是代理地址**（`127.0.0.1`），  
同一 IP 多学号的异常检测就完全失效了。

### ③ `index.html` 不缓存

```nginx
location = /index.html { add_header Cache-Control "no-cache, must-revalidate"; }
```

带哈希的 `/assets/` 可以永久缓存，但 `index.html` 一旦被缓存，  
发版后用户拿到的还是旧入口，会加载到已被删掉的旧 chunk，报错却看不出原因。

**确认做对了**：这三条都已在每个站点的 server 块里。

---

# 第七部分：初始化与验收

## 第 15 步：跑首次初始化引导

1. 打开 `https://admin.<你的域名>` → 应自动跳到 `/setup`
2. 创建账号：设置密码 → 绑定 Passkey → 绑定 TOTP → **保存恢复码**  
   （恢复码**只显示一次**，丢了就没了）
3. 进后台「站点设置」填站点名、备案号、导航等
4. 可选：若启用了 Meilisearch，跑一次全量重建：
   ```bash
   curl -X POST https://admin.<域名>/api/search/rebuild -H "Cookie: qingci_session=<管理员会话>"
   ```

**确认做对了**：能正常登录后台，且仪表盘能打开。

## 第 16 步：验收

按 `docs/launch-checklist.md` 逐项自检，重点包括：

- 本文第 14 步的三条安全检查；
- `GET /api/health` 与 `GET /api/health/db` 均正常；
- 五个域名都能打开；
- 发布一条动态、一篇文章，前台能立即看到；
- 上传一张图片，能正常访问。

**确认做对了**：`docs/launch-checklist.md` 全部勾选。

## 第 17 步：配置备份与清理

### 17.1 备份

登录 1Panel「计划任务」，建三条：

| 对象                 | 频率         | 保留   | 位置                   |
| ------------------ | ---------- | ---- | -------------------- |
| MySQL `qingci_web` | 每日 03:00   | 14 份 | `/www/backup/mysql/` |
| `backend/uploads/` | 每周一次       | 4 份  | 本地备份目录               |
| 站点/反代配置            | 随 MySQL 备份 | 14 份 | 同上                   |

另外：**`.env` 单独离线保管**（含密钥，不随常规备份流转）；  
**Meilisearch 索引不备份**（可从 MySQL 全量重建）。

详细策略见 `docs/backup-restore.md`。

### 17.2 清理

再建两条清理任务，命令都在**后端容器内**执行：

| 任务      | 频率    | 命令                                            |
| ------- | ----- | --------------------------------------------- |
| 抓拍保留期   | 每日一次  | `python -m app.cli purge-snapshots --days 30` |
| 孤儿文件巡检  | 每周一次  | `python -m app.cli purge-orphans --force`     |

在 1Panel「计划任务 → Shell 脚本」里，执行用户选 root，脚本内容形如：

```bash
docker exec qingci-web python -m app.cli purge-snapshots --days 30
```

两条各自的作用：

- **抓拍保留期**：兑现知情同意里对考生的承诺——「截屏考试结束后 30 天内自动删除」
  （规划书 11.11）。考试抓拍**不受**孤儿巡检管辖，它只认这条保留期。
- **孤儿文件巡检**：删掉 `uploads/` 下**没有任何地方引用**的图片（文章删了但图还留着、
  上传后没用上的等，规划书 196 行）。文章与动态删除时会即时清掉自己独占的图，
  这条是**兜底**，负责历史遗留与漏网。

> ⚠️ `purge-orphans` **第一次先不加 `--force`**：默认只列出待删文件、不真删。
> 核对一遍列表（确认没有「其实还在用、只是没扫到」的图片）之后再加 `--force`，
> 之后就可以放心按周自动跑了。
>
> 它**刻意不碰 `proctor/`**（考试抓拍），因为那边有自己的保留期策略，两套混在一起会打架。

**确认做对了**：计划任务列表里五条都在，且下一次执行时间正确。

### 17.3 开启 gzip（首次加载慢多半是它）

前端产物未压缩时入口 JS 有 **68KB**，gzip 后只有 **26KB**。OpenResty 若没开 gzip，
每次首访都要多传 2~3 倍的数据 —— 而**第二次打开快是因为浏览器缓存生效**，
很容易误判成「后端慢」。

**检查**（在服务器上执行）。⚠️ **不要测首页** —— `index.html` 只有 0.7KB，低于
`gzip_min_length 1k`，**本来就不会被压缩**，测它会得到「没开 gzip」的错误结论。
要测 JS / CSS 这类大资源：

```bash
# 从首页里取出一个 JS 资源名，再单独请求它
JS=$(curl -s https://admin.luoqingciya.cn/ | grep -o 'assets/[^"]*\.js' | head -1)
echo "测试资源：$JS"
curl -sI -H 'Accept-Encoding: gzip' "https://admin.luoqingciya.cn/$JS" \
  | grep -iE 'content-encoding|content-length'
```

有 `content-encoding: gzip` = 已生效；没有 = 没开。

**开启**：gzip 是 http / server 级指令，**不能写进 `qingci-locations.conf`**（那个片段
只能放 location / if）。在 1Panel「网站 → 网站设置 → 配置文件」里，于生成的
`server { ... }` 块**内部**加：

```nginx
gzip on;
gzip_min_length 1k;
gzip_comp_level 5;
gzip_types text/plain text/css application/javascript application/json
           image/svg+xml application/wasm;
gzip_vary on;
```

或直接改 OpenResty 全局 `nginx.conf` 的 `http { ... }` 块（对所有站点生效）。
改完 `nginx -t && nginx -s reload`。

> ⚠️ 别顺手把 `index.html` 也缓存了 —— 它必须 `no-cache`（本项目片段里已经这么配），
> 否则发新版后用户拿到旧 HTML、却引用到已删除的旧 hash 资源，会直接白屏。

---

# 第八部分：之后的每次发版

## 第 18 步：常规发版

**先判断这次改了什么，再选路径。** 纯前端改动不值得走完整的 `release.sh`——  
它的门禁要跑后端 pytest + 前端 type-check/test，实测十几分钟。

| 本次改了什么                               | 走哪条  | 耗时     |
| ------------------------------------ | ---- | ------ |
| 只有 `frontend/` 下的代码                  | 18.1 | 约 1 分钟 |
| `backend/`、`requirements.txt`、或新增了迁移 | 18.2 | 十几分钟   |

> **判断依据**：只要动了后端代码、依赖、或 alembic 迁移，就必须走 18.2——  
> 容器启动命令会跑 `pip install` → `alembic upgrade head` → `uvicorn`，这些都要重启才生效。

### 18.1 只改前端（约 1 分钟）

前端产物由 OpenResty **直服**（`root /opt/qingci-web/frontend/dist`），而 OpenResty  
容器把宿主 `/opt/qingci-web` 挂载为 bind mount——**换掉宿主上的 `dist` 即刻生效**。

因此这一路径：**不重启容器、不备份数据库、不 reload nginx**。

**开发机**：

```bash
cd /path/to/qingci-web/frontend
npm run build                                  # 产出 frontend/dist
cd dist && tar -czf /tmp/qingci-dist.tar.gz .  # 打包 dist 内容（不含 dist 目录本身）
scp /tmp/qingci-dist.tar.gz root@<服务器>:/tmp/
```

**服务器**：

```bash
cd /opt/qingci-web/frontend
mkdir -p dist.new && tar -xzf /tmp/qingci-dist.tar.gz -C dist.new
mv dist "dist.bak.$(date +%Y%m%d_%H%M%S)"      # 旧版留作回滚
mv dist.new dist
```

**验证**：

```bash
ls -l /opt/qingci-web/frontend/dist/index.html
docker exec -it 1Panel-openresty-xxxx ls /opt/qingci-web/frontend/dist/index.html
```

浏览器 **Ctrl+Shift+R** 强刷一次即可（`index.html` 已配 `no-cache`，`/assets/` 是带哈希  
文件名，不会命中旧缓存）。

**回滚**：把 `dist.bak.<时间戳>` 改回 `dist`，秒级完成。

> 两次 `mv` 之间 `dist` 会短暂不存在（毫秒级），实际影响可忽略。

### 18.2 改了后端或迁移


**开发机**：

```bash
cd /path/to/qingci-web
./release.sh
scp release/qingci-web-latest.tar.gz root@<服务器>:/tmp/
```

**服务器**：

```bash
cd /opt
tar -xzf /tmp/qingci-web-latest.tar.gz
NEW=$(ls -dt qingci-web-* | grep -v '^qingci-web-prev$' | head -1)

# 关键：这两样是发布包里没有的，必须先迁过去
cp -r qingci-web/.env             "$NEW/.env"
cp -r qingci-web/backend/uploads  "$NEW/backend/uploads"

# 旧版留作回滚，新版上位
mv qingci-web qingci-web-prev
mv "$NEW" qingci-web

cd qingci-web && ./deploy.sh        # 备份数据库 + 预检
docker restart qingci-web           # 重启即生效（挂载目录换了内容）
```

> `ls -dt qingci-web-*` 按修改时间**从新到旧**列出，`head -1` 即刚解出来的那个；  
> 用 `grep -v '^qingci-web-prev$'` 把上一版排除掉，避免误取。  
> **不要写成 `qingci-web-2*`**：版本号来自 `git describe`，可能是 `v1.2.0` 或提交哈希，不一定是数字开头。

> 建议把上面这段存成服务器上的 `upgrade.sh`，每次只改包名即可。

**确认做对了**：`curl -s http://127.0.0.1:8000/api/health` 返回 JSON，  
且 `docker logs --tail 20 qingci-web` 里有 `Application startup complete`。

### `deploy.sh` 的开关

| 开关             | 用途                               |
| -------------- | -------------------------------- |
| `--first-run`  | 首次部署：生成 `backend/.env` 模板后停下让你填写 |
| `--check-only` | 只读检查，不做任何变更                      |
| `--no-backup`  | 跳过迁移前自动备份（**不建议**）               |

> **没有** `--skip-deps` / `--skip-migrate` / `--no-restart`：装依赖、跑迁移、启停服务  
> 都不在这个脚本里做，而在**容器启动命令**中，由 `docker restart` 触发。

---

# 第九部分：回滚

出问题时按顺序处理，**不要先改代码**。

## 第 19 步：回滚代码（秒级）

```bash
cd /opt
mv qingci-web qingci-web-broken
mv qingci-web-prev qingci-web      # 或任何上一版目录
docker restart qingci-web
```

容器**不需要重建**：项目目录是宿主路径 `/opt/qingci-web/backend` 的挂载，  
换掉目录内容后同一个容器跑的就是旧代码。

**确认做对了**：`curl -s http://127.0.0.1:8000/api/health` 恢复响应。

## 第 20 步：若本次有数据库结构变更

```bash
docker stop qingci-web

# 法一：回退迁移（本项目 downgrade 只写 drop_table，已实测可用）
docker start qingci-web && docker exec qingci-web alembic downgrade -1 && docker stop qingci-web

# 法二：恢复迁移前的备份（deploy.sh 每次都会导出到 .backups/）
mysql -h 127.0.0.1 -u root -p -e "DROP DATABASE IF EXISTS qingci_web;
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
mysql -h 127.0.0.1 -u root -p qingci_web < /opt/qingci-web/.backups/qingci_web_YYYYMMDD_HHMMSS.sql

docker restart qingci-web
```

> 备份文件同样是「看 `Dump completed` 标记」而不是「看文件存不存在」。

## 第 21 步：回滚后自检

| 检查项   | 方式                                                 |
| ----- | -------------------------------------------------- |
| 服务存活  | `GET /api/health` 返回 `code: 0`                     |
| 数据库连通 | `GET /api/health/db` 返回 `database: up`             |
| 迁移版本  | `docker exec qingci-web alembic current` 与这版代码期望一致 |
| 后台可登录 | Passkey + TOTP 登录一次                                |
| 前台可打开 | 首页、一篇文章详情、一条动态                                     |
| 图片可访问 | 抽查一条文章的封面图 URL                                     |
| 搜索    | 若启用，重建一次索引后能搜到文章                                   |

详细步骤见 `docs/backup-restore.md`。

---

# 第十部分：日常运维

```bash
docker restart qingci-web                  # 重启 = 重跑「装依赖 → 迁移 → uvicorn」
docker stop qingci-web
docker logs -f --tail 100 qingci-web       # uvicorn stdout、未捕获的崩溃栈
docker ps --filter name=qingci-web --format '{{.Status}}\t{{.Ports}}'
```

日志分两处，**不要试图合并**：

| 位置                       | 内容                                     | 轮转           |
| ------------------------ | -------------------------------------- | ------------ |
| `docker logs qingci-web` | 进程 stdout/stderr（uvicorn 启动信息、未捕获的崩溃栈） | Docker 管理    |
| `backend/logs/app.log`   | 应用自身日志（loguru 写，在挂载目录里）                | 自动轮转，保留 30 天 |

启动是否真的成功，判据是 `/api/health` 返回了，而不是容器状态是 `Up`。  
配置错误、端口被占、迁移没跑都会让容器活着但不服务。  
容器启动失败时先用 `docker logs` 看启动命令在哪一步断的（装依赖 / 迁移 / uvicorn 三段，靠 `&&` 串联）。

> `backend/manager.sh` 在生产**不再需要**（容器取代了它的启停与健康检查），  
> 保留它只是为了本地开发。

---

# 附录 A：排障

## A.1 容器起不来 / 无限重启（crash-loop）

因为启动命令用 `&&` 串联，**任一环节失败 → 命令非 0 退出 → 容器退出 → 1Panel 按  
重启策略拉起 → 再失败**，于是反复重跑。日志里会看到同一段报错重复出现，  
并且**每轮都重装一遍依赖**（浪费时间，但不产生副作用 —— `pip install` 是幂等的）。

```bash
docker ps -a --filter name=qingci-web        # STATUS 若是 Restarting / 频繁变 Up，就是它
docker logs --tail 80 qingci-web             # 看最后一段真实报错
```

按报错内容定位：

| 报错关键行                               | 原因                   | 回哪一步        |
| ----------------------------------- | -------------------- | ----------- |
| `pip: command not found` / 半截 token | 启动命令被输入框截断           | 第 10 步，重贴命令 |
| `Can't connect to MySQL server`     | `DATABASE_URL` 主机位不对 | 第 8 步       |
| `pydantic ... ValidationError`      | `.env` 有问题           | 见 A.2       |
| `alembic` 报迁移错误                     | 迁移脚本 / 数据库版本不一致      | 第 20 步      |
| `Address already in use`            | 8000 端口被占            | 检查是否有重复容器   |

## A.2 报错是 `pydantic ... ValidationError for Settings`

说明 `.env` 有问题（没填 / 填错 / 必填项留空）。逐个字段看报错信息：  
`Field required` 就是该必填项没填。

> **留空的语义**（2026-10-13 修过一个相关缺陷）：  
> 非必填项写 `KEY=`（等号后什么都不写）是**合法**的，等于不设置、回落到默认值。  
> 可空开关 `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` 留空表示「跟随环境」，  
> `AI_*` 与 `SITE_URL` 留空表示「不启用」。**必填项留空等同于没填**，会报 `missing`。
>
> 早期版本没做这个归一化，`.env` 里写 `API_DOCS_ENABLED=` 会让 pydantic 拿  
> 空字符串去解析 bool，抛 `bool_parsing` 而整个应用起不来。现已修复并有回归测试  
> （`tests/test_config.py`）。

若报错是「`7 validation errors` / `Field required`」且 `input_value={}`，  
说明 pydantic **一个环境变量、一个 `.env` 都没读到** —— 最常见是 **`backend/.env` 还没建**：

```bash
ls -la /opt/qingci-web/backend/.env    # 文件在不在？
```

不在就执行 `./deploy.sh --first-run` 生成，按第 8 步填好再重启容器。  
在的话检查容器里的工作目录与文件位置：

```bash
docker exec qingci-web pwd
docker exec qingci-web ls -la .env app/core/config.py
# 期望 pwd 是 /app，且两个文件都在
```

> 📌 **容器内路径是 `/app/...` 是正常的**（见第 10 步说明），不要改「项目目录」字段。

## A.3 反代 502

| 现象                                                 | 原因                              | 处理                               |
| -------------------------------------------------- | ------------------------------- | -------------------------------- |
| 502 / `connect() failed (111: Connection refused)` | 后端容器**没做端口映射**                  | 回第 10 步加 `127.0.0.1:8000 → 8000` |
| 502，但宿主机 curl 通                                    | 反代目标地址写错                        | 应为 `http://127.0.0.1:8000`       |
| 504 超时                                             | 容器死循环 / 迁移卡住                    | `docker logs qingci-web`         |
| 反代正常但抓拍图能匿名下载                                      | `/uploads/proctor/` 拒绝规则漏了或位置不对 | 第 14 步 ①                         |

> host 网络下，反代访问的就是宿主机端口，因此**端口映射不能省**。

## A.4 站点打开是空白 / 404

```bash
ls /opt/qingci-web/frontend/dist/index.html    # 在不在？
```

- 不在 → 发布包里缺前端产物：开发机重跑 `./release.sh`（不要加 `--no-frontend`）。
- 在 → 检查站点根目录指向 `frontend/dist`，且 `index.html` 没有缓存（第 14 步 ③）。

## A.5 数据库连不上

回第 8 步确认 `DATABASE_URL` 主机位填的是 **MySQL 容器的 IP 或容器名**，  
不是 `127.0.0.1`、也不是 `host.docker.internal`。

容器内自测：

```bash
docker exec -it qingci-web sh
getent hosts 1Panel-mysql-xxxx        # 解析容器名
```

## A.6 `.env` 里的值改了但没生效

`.env` 由 pydantic-settings 在**进程启动时**读一次。改完必须重启容器：

```bash
docker restart qingci-web
```

改的是容器「环境变量」栏而不是 `.env`？本项目**不用**那一栏，所有配置只看 `backend/.env`。

---

# 附录 B：本地验证发布包（可选但推荐）

发布包最怕「传上去才发现解不开」。可以在开发机上先解开跑一遍：

```bash
./release.sh --no-frontend
mkdir -p /tmp/pkgtest && tar -xzf release/qingci-web-latest.tar.gz -C /tmp/pkgtest
cd /tmp/pkgtest/qingci-web-*
cp /path/to/qingci-web/backend/.env.dev backend/.env
./deploy.sh --check-only
```

`--check-only` 在开发机上会报告「宿主机没有可用的 Python」—— 这是**预期**的  
（容器方案下依赖装在容器里）。想在本地真的把服务跑起来，手动执行容器启动命令的三步：

```bash
cd backend
.venv/Scripts/python.exe -m pip install -r requirements.txt   # Windows；Linux 用 .venv/bin/python
.venv/Scripts/python.exe -m alembic upgrade head
.venv/Scripts/python.exe -m uvicorn app.main:app --host 127.0.0.1 --port 8000
curl -s http://127.0.0.1:8000/api/health
```

能跑通，服务器上就只剩「路径与域名不同」这一类差异了。

---

# 附录 C：部署脚本的设计取舍

理解这些取舍，遇到意外时能判断脚本**为什么**这么设计。

**任一环节失败立即中止。** 每个关键步骤都是 `|| fail`。带着半成品继续往后跑  
（尤其是还去重启服务）是部署脚本最危险的失误。

**迁移前自动备份，并校验备份完整性。** `mysqldump` 失败时会留下半截文件，  
所以判据不是「文件存在」，而是文件里有 `Dump completed` 标记。  
迁移现在由容器启动命令执行，宿主机无法预知它何时跑，所以**无条件备份**（很便宜）。

**用目录锁防并发。** 两次部署同时跑会让备份与解包撞车。`mkdir` 是原子的，  
比 `flock` 更可移植。锁目录 `.deploy.lock` 里记着持锁 PID，异常退出时可以直接删掉。

**`logs/` 与 `uploads/` 在部署时确保存在。** 发布包刻意排除了它们，  
而缺了目录 uvicorn 起不来、上传会 500。
