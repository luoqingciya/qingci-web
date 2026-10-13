# 部署指南（上传文件到服务器）

对应 `docs/plan.md` 第十四章。本指南的起点是 **开发机上跑通的代码**，  
终点是 **服务器上稳定提供服务的站点**。

> **为什么不是「git clone 再 pull」**
>
> 这台服务器上没有 Git，也不该有。生产的发布物是**一个自包含的压缩包**：  
> 里面带着已经构建好的前端产物，服务器上不需要 Node，不需要 npm，  
> 也不需要 Python —— 后端跑在 1Panel 的 Python 运行环境**容器**里，  
> 解释器由镜像提供，依赖由容器启动命令安装。这样做的两个直接好处：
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
                                          tar -xzf ... -C /opt/
scp 上传 ───────────────────────────────▶
                                          备份 .env 与 uploads/
                                          解包覆盖（项目目录是挂载的）
                                          ./deploy.sh --packages-only
                                            ├─ 备份数据库
                                            └─ 预检（.env / 前端产物 / 目录）
                                          重启容器（1Panel 点一下，或 docker restart）
                                            └─ 容器启动命令自动：
                                               装依赖 → alembic upgrade head → uvicorn
                                          （/api/health 通过才算成功）
```

**两个关键前提**，理解它们后面就都顺了：

1. **后端跑在 1Panel 的 Python 容器里**，不是宿主机上直接跑。  
   Python 解释器与依赖都由容器提供，服务器上**不需要装 Python、不需要建 venv**。
2. **容器的「项目目录」指向宿主机 `/opt/qingci-web/backend`**，  
   所以代码、`.env`、`uploads/` 都在宿主机上，容器重建不丢，  
   升级就是「解包覆盖 + 重启容器」。

首次部署多几步：建数据库、建容器、填 `.env`、配反向代理、跑初始化引导。下面按顺序讲。

---

## 二、准备开发机（本地构建环境）

开发机上需要：

| 工具                   | 用途              | 检查                  |
| -------------------- | --------------- | ------------------- |
| Node 20+ / npm       | 构建前端            | `node --version`    |
| Python 3.11+         | 跑打包前的后端测试       | `python3 --version` |
| bash                 | 执行 `release.sh` | Windows 用 Git Bash  |
| `scp` 或 1Panel 文件管理器 | 上传              | —                   |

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
注意上面的 venv 只服务于**开发机上的打包前测试**；服务器上既不需要 Python，
也不需要建虚拟环境（后端跑在 1Panel 的 Python 容器里，见 3.3）。

---

## 三、准备服务器

### 3.1 装什么

在 1Panel 里：

1. **MySQL 8.0+**（应用商店安装）
2. **OpenResty**（网站功能）
3. 可选：**Meilisearch**（不装则 `MEILI_ENABLED=false`，其余功能不受影响）

> 服务器上**不需要 Node**：前端在开发机构建好随包带上来。
>
> **也不需要手动装 Python、不需要建 venv。** 后端跑在 1Panel 的  
> **Python 运行环境容器**里，Python 解释器由容器镜像提供，依赖由启动命令安装。  
> 见 3.3。

### 3.2 建数据库

1Panel「数据库」→ 新建：

- 数据库名：`qingci_web`
- 字符集：`utf8mb4`
- 排序规则：`utf8mb4_unicode_ci`

记下用户名与密码，下一步要写进 `.env`。

> ⚠️ **`DATABASE_URL` 的主机位填什么？——填 MySQL 容器的 IP**
>
> 这台服务器上 MySQL 也是 1Panel 装的**容器**（不是宿主机进程）。后端容器要连它，
> 必须用 **MySQL 容器在 docker 网络里的 IP**，形如 `172.18.0.2`。
>
> **去哪看这个 IP**：1Panel「容器」列表里找 MySQL 那一行（`1Panel-mysql-xxxx`），
> 「IP 地址」列就是。本文档按实测环境写 `172.18.0.2`，你的机器上可能不同，
> **以面板里显示的为准**。
>
> 各种写法的对错：
>
> | 写法 | 结果 |
> | --- | --- |
> | **MySQL 容器的 IP（如 `172.18.0.2`）** | ✅ **正确**。同一 docker 网络内直连，最稳 |
> | **MySQL 容器名（如 `1Panel-mysql-xxUh`）** | ✅ 也对，且容器重建后名字不变，比记 IP 可靠 |
> | `127.0.0.1` / `localhost` | ❌ 容器里指的是**后端容器自己**，连不到 MySQL |
> | `host.docker.internal` | ❌ 面向 Docker Desktop；1Panel 的 Linux 环境没有内置解析 |
> | `172.17.0.1`（默认 bridge 网关） | ❌ 1Panel 的 MySQL 也在容器里，网关不对 |
>
> **怎么确认一定对**：进后端容器终端执行
>
> ```bash
> getent hosts 1Panel-mysql-xxxx      # 解析容器名（推荐）
> mysql -h 172.18.0.2 -u qingci_web -p -e 'SELECT 1'
> ```
>
> 3.4 有一条实测命令可以一次确认通不通。

也可以在服务器上手工建库（在 MySQL 容器里执行）：

```sql
CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
```

### 3.3 创建 Python 运行环境容器（关键步骤）

1Panel「运行环境」→「Python」→ 右上角「创建」，按下面填：

| 字段       | 填什么                               |
| -------- | --------------------------------- |
| 名称       | `qingci-web`（容器列表里显示的名字，随便取）      |
| **项目目录** | `/opt/qingci-web/backend`（**别填错**，见下方要点 5） |
| **启动命令** | 见下方（**一行粘完，别被输入框截断**）            |
| 应用       | `Python`                          |
| 版本       | **`3.11` 或更高**（实测 3.14.7 全部依赖可装可导入，截图里的 3.14 没问题）     |
| 容器名称     | `qingci-web`（Docker 容器名，反代要用到它）    |
| 端口       | **留空**（推荐）。要走宿主回环再加 `127.0.0.1:8000 → 8000` |

**启动命令**（一行，直接粘）：

```bash
pip install --no-cache-dir -i https://pypi.tuna.tsinghua.edu.cn/simple -r requirements.txt && alembic upgrade head && uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers 2
```

> ⚠️ **粘完检查末尾**：1Panel 的输入框较窄，长命令容易被**截断显示**。  
> 保存前确认末尾是完整的 `--workers 2`，而不是停在 `u` 或 `uvicorn app.main:app --host 0.0.0.0 --port 8000 --workers`。  
> 截断的启动命令会因为半截 token 不是合法命令而立即退出 → crash-loop。  
> 建议点一下输入框、按 `End` 键确认光标在末尾。

五个要点，前两个最容易被忽略：

1. **`pip install … && alembic upgrade head && uvicorn …`** 用 `&&` 串起来。  
   容器每次启动都会重新装依赖「依赖在启动命令里自动装」，  
   装完顺手把迁移跑到 head，最后才起服务。任一环节失败就整个不启动——  
   比「起来了但表结构是旧的」好排查得多。
2. **`-i https://pypi.tuna.tsinghua.edu.cn/simple`** 走清华 TUNA 镜像源。  
   容器里默认从 `pypi.org` 拉包，国内常常几十 KB/s，几十个依赖要等好几分钟甚至超时；  
   换源后一般十几秒装完。**只影响装依赖的速度，不影响正确性。**  
   其他可用源（挑一个顺手的）：

   | 源 | 地址 |
   | --- | --- |
   | 清华 TUNA | `https://pypi.tuna.tsinghua.edu.cn/simple` |
   | 阿里云 | `https://mirrors.aliyun.com/pypi/simple/` |
   | 腾讯云 | `https://mirrors.cloud.tencent.com/pypi/simple/` |
   | 中科大 | `https://pypi.mirrors.ustc.edu.cn/simple/` |

   > 阿里云源建议再加 `--trusted-host mirrors.aliyun.com`（老镜像证书链偶有问题）；  
   > 清华源不需要。某个包镜像上还没同步时，临时去掉 `-i …` 走官方源即可。

3. **`--host 0.0.0.0`**，不能是 `127.0.0.1`。容器里的 `127.0.0.1` 只绑容器自己，  
   宿主机上的 OpenResty 转发不进来。原来 `manager.sh` 用 `127.0.0.1` 是宿主机直接跑的场景。
4. **`--workers 2`** 与原来一致。Passkey 挑战已用 `StatelessChallengeStore`  
   （HMAC 签名、无服务端状态），多 worker 下不会随机失败。
5. **「项目目录」必须是 `/opt/qingci-web/backend`**。  
   填错的典型症状：`docker logs` 里路径显示为 `/app/app/core/config.py`、  
   `/app/alembic/env.py`——那是**镜像自带的 `/app`**，说明容器用的是镜像层里的代码，  
   而不是你挂载的宿主目录。`.env` 也会去 `/app/.env` 找，于是必填项全部报缺失。  
   改这个字段需要保存并**重建容器**，之后再 `docker logs` 应看到  
   `/opt/qingci-web/backend/...`。（排障细节见 3.4「容器起不来？」③）

> **为什么不再需要 `manager.sh`？**  
> 宿主机直接跑时，得有个脚本管 PID、轮询健康检查、分离两个日志文件。  
> 换成容器后这些全部由 1Panel / Docker 承担：启停、重启、开机自启、日志查看  
> 都在面板里点。`manager.sh` 留在包里不影响（本地开发仍可用），  
> 但生产不再调用它。**日志也随之变化**：不再有 `logs/manager.log`  
> （那是 shell 重定向出来的），应用日志仍在 `backend/logs/app.log`，  
> 容器的 stdout 在 1Panel「容器 → 日志」里看。

### 3.4 端口与环境变量

容器创建界面下部的「端口」「环境变量」「挂载」「主机映射」四栏：

**端口**：**推荐留空**。让容器只在内网可达，由 OpenResty 通过 Docker 网络
用**容器名**访问（见 6.1 做法 A）。后端完全不暴露在宿主机网络上，攻击面最小。

若确实要走宿主机回环（6.1 做法 B），就加一条映射，**绑定地址必须填 `127.0.0.1`**：

```
容器端口 8000  →  主机端口 8000（绑定地址填 127.0.0.1）
```

> ⚠️ **不要映射成 `0.0.0.0:8000`**。那等于把后端 API 直接暴露到公网，  
> 绕过 OpenResty 的所有规则——包括 `/uploads/proctor/` 的抓拍拒绝规则  
> （第 6.3 节）。考生的屏幕截图会变成公开可下载。
>
> ⚠️ 端口**留空**时，OpenResty 的反代目标就**不能**填 `http://127.0.0.1:8000`  
> （容器里没有这个东西，必然 502）。填**容器名** `http://qingci-web:8000`。  
> 详见 6.1 的对照表。

**挂载**：一般**不需要**额外挂载。项目目录已经是宿主目录  
（3.3 填的 `/opt/qingci-web/backend`），代码、`.env`、`uploads/`、  
`logs/` 都天然落在宿主机上，容器重建不丢。

> 这就是「项目目录挂载宿主目录」的效果：升级时在宿主机解包覆盖，  
> 重启容器即生效，容器本身不需要重建。

**环境变量**：本项目**不用**在这里配。所有配置都在 `backend/.env` 里  
（它就在挂载出来的项目目录中），保持单一来源。  
在这里重复配一遍只会制造「两处不一致、不知道哪边生效」的问题。

建完容器，进容器的「终端」执行下面这条，**一次确认三件事**  
（依赖装上了 / 数据库通 / 项目目录挂对了）：

```bash
python -c "import fastapi, sqlalchemy, asyncmy, alembic; print('依赖 OK')" \
  && python -c "
from app.core.config import settings
from sqlalchemy.engine import make_url
u = make_url(settings.DATABASE_URL)
print('尝试连接', u.host, u.port, u.database)
" \
  && curl -sS http://127.0.0.1:8000/api/health || echo '服务未起（正常，还没建 .env）'
```

数据库连不上时，报错通常是 `Can't connect to MySQL server on '...'`。  
按 3.2 确认主机位填的是 **MySQL 容器的 IP**（不是 `127.0.0.1`、  
也不是 `host.docker.internal`）。

#### 容器起不来？先看这三件事

**① 容器在「无限重启」（crash-loop）。**

因为启动命令用 `&&` 串联，**任一环节失败 → 命令非 0 退出 → 容器退出 → 1Panel 按
重启策略拉起 → 再失败**，于是反复重跑。日志里会看到同一段报错重复出现，
并且**每轮都重装一遍依赖**（浪费时间，但不产生副作用——`pip install` 是幂等的）。

判断方法：

```bash
docker ps -a --filter name=qingci-web        # STATUS 列若是 Restarting / 频繁变 Up，就是它
docker logs --tail 80 qingci-web             # 看最后一段真实报错
```

**② 报错里出现 `pydantic ... ValidationError for Settings`。**

说明 `.env` 有问题（没填 / 填错 / 必填项留空）。逐个字段看报错信息即可，
`Field required` 就是该必填项没填。

> **留空的语义**（2026-10-13 修过一个相关缺陷）：
> 非必填项写 `KEY=`（等号后什么都不写）是**合法**的，等于不设置、回落到默认值。
> 可空开关 `EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` 留空表示「跟随环境」，
> `AI_*` 与 `SITE_URL` 留空表示「不启用」。
> **必填项留空等同于没填**，会报 `missing`。
>
> 早期版本没做这个归一化，`.env` 里写 `API_DOCS_ENABLED=` 会让 pydantic 拿
> 空字符串去解析 bool，抛 `bool_parsing` 而整个应用起不来。现已修复并有回归测试
> （`tests/test_config.py`）。

**③ 日志里的路径是 `/app/...` 而不是 `/opt/qingci-web/backend/...`。**

说明容器**没挂到宿主项目目录**，用的是镜像自带的 `/app`：

```
/app/app/core/config.py      ← 镜像层里的代码
/app/alembic/env.py
```

（`.env` 也会去 `/app/.env` 找，而你的 `.env` 在
`/opt/qingci-web/backend/.env`，自然找不到 → 报必填项缺失。）

回到容器**编辑**界面，确认「**项目目录**」填的是 `/opt/qingci-web/backend`。
改完保存会重建容器，之后再 `docker logs` 应该看到的是
`/opt/qingci-web/backend/...` 路径。

在容器终端里可以直接确认：

```bash
pwd && ls -la .env app/core/config.py
# 期望：/opt/qingci-web/backend 且两个文件都在
```

### 3.5 规划目录

```
/opt/qingci-web/          ← 当前版本（发布包解压到这里）
├── backend/                     ← **容器的「项目目录」指向这里**
│   ├── app/
│   ├── alembic/
│   ├── .env                     ← 部署脚本生成，手工填写
│   ├── logs/                    ← 应用日志（loguru）
│   ├── uploads/                 ← 用户上传（含考试抓拍，必须纳入备份）
│   ├── requirements.txt
│   └── manager.sh               ← 保留备用（本地开发），生产由容器接管
├── frontend/
│   └── dist/                    ← 开发机构建好，随包带上来
├── deploy/openresty/            ← 站点配置模板
├── docs/
├── deploy.sh
└── release.sh
```

> **没有 `.venv/`**：容器里由启动命令装依赖，装到镜像的 site-packages 里，  
> 不落在项目目录。所以发布包不带 `.venv`、宿主机也不需要建。

保留上一版用于快速回滚：

```
/opt/qingci-web-20261013_120000/    ← 旧版本目录，原样留着
/opt/qingci-web                     ← 当前版本
```

> **`uploads/` 是用户数据，不属于发布包**。发布包里刻意排除了它。  
> 因为项目目录是挂载的，升级时**先备份 `uploads/` 与 `.env`**，  
> 再解包覆盖。见 5.4。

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

| 包含                                                              | 排除                                           |
| --------------------------------------------------------------- | -------------------------------------------- |
| `backend/app`、`backend/alembic`、`requirements.txt`、`manager.sh` | `.venv/`（服务器上不需要）                            |
| `frontend/dist`（**已构建**）                                        | `frontend/src`、`node_modules`、`package.json` |
| `deploy/`、`docs/`、`README.md`                                   | `.git/`                                      |
| `deploy.sh`、`release.sh`、`BUILD-INFO.txt`                       | **`.env`、`logs/`、`uploads/`、`.backups/`**    |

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
cd /opt
tar -xzf /tmp/qingci-web-latest.tar.gz
# 解出来是 qingci-web-<版本>-<时间戳>/，改名成固定路径
mv qingci-web-* qingci-web
cd qingci-web
chmod +x deploy.sh release.sh

# 2. 生成 .env（脚本会停下并提示要填什么）
./deploy.sh --first-run

# 3. 按提示填 backend/.env（见下一节）

# 4. 在 1Panel 创建 Python 运行环境容器（见 3.3），然后：
docker restart qingci-web
```

`--first-run` 做了两件事：从 `.env.example` 生成 `backend/.env`（权限 600）、  
然后**故意停下**让你确认必填项。填完 `.env`、建好容器再 `docker restart` 即可。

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
4. **非必填项可以留空**（写 `KEY=`，等号后什么都不写）。留空 = 不设置，回落到  
   代码默认值：`EXPOSE_ERROR_DETAIL` / `API_DOCS_ENABLED` 留空表示「跟随环境」，  
   `AI_*` 与 `SITE_URL` 留空表示「不启用」。**但必填项留空等同于没填**，  
   启动时报 `missing`（见 `.env.example` 顶部与 3.4 的排障小节）。

完整变量清单见 `backend/.env.example` 的注释与 `docs/launch-checklist.md` 第一节。

### 5.4 之后的每次发版

```bash
# 开发机
./release.sh
scp release/qingci-web-latest.tar.gz root@<服务器>:/tmp/

# 服务器
cd /opt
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

| 开关             | 用途                                            |
| -------------- | --------------------------------------------- |
| `--first-run`  | 首次部署：生成 `backend/.env` 模板后停下让你填写               |
| `--no-backup`  | 跳过迁移前自动备份（**不建议**）                            |
| `--check-only` | 只读检查，不做任何变更                                   |

> **没有** `--skip-deps` / `--skip-migrate` / `--no-restart`：装依赖、迁移、启停服务
> 都不在这个脚本里做，而在容器启动命令中，由 `docker restart qingci-web` 触发。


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

在 1Panel「网站」里为每个域名建站：

| 域名                  | 类型   | 说明                              |
| ------------------- | ---- | ------------------------------- |
| `example.com`       | 重定向  | 301 → `https://www.example.com` |
| `www.example.com`   | 反向代理 | 首页                              |
| `blog.example.com`  | 反向代理 | 文章                              |
| `share.example.com` | 反向代理 | 动态                              |
| `admin.example.com` | 反向代理 | 后台（**也是 WebAuthn 的 RP 域名**）     |
| `exam.example.com`  | 反向代理 | 考生答题                            |

六个域名服务的是**同一份前端产物**：前端按 `window.location.hostname` 决定挂哪组路由  
（见 `frontend/src/router/index.ts`），因此不需要为每个子域名单独构建。

#### ⚠️ 反代目标**不能**填 `http://127.0.0.1:8000`

**1Panel 的反向代理是 OpenResty 做的，而 OpenResty 也是容器**。  
容器里的 `127.0.0.1` 指向**容器自己**，不是宿主机，更不是后端容器 ——  
填了它，请求会打到 OpenResty 自己身上，报 `502 Bad Gateway`。  
这与 `.env` 里 `DATABASE_URL` 不能填 `127.0.0.1` 是**同一个原因**（见 3.2）。

两种正确做法，**任选一种**：

**做法 A（推荐）：反代目标填后端容器名**

```
http://qingci-web:8000
```

两个容器同在一个 Docker 网络里，容器名就是可解析的主机名。  
**后端「端口」栏可以留空**（不必映射到宿主机），更安全 ——  
后端完全不暴露在宿主机网络上。

> 这样做的前提是两个容器在**同一个 Docker 网络**。1Panel 创建的应用容器默认都在
> `1panel-network` 里，一般无需额外操作。验证方法（在 OpenResty 容器终端里跑）：
>
> ```bash
> getent hosts qingci-web          # 能解析出 IP 即可
> curl -s http://qingci-web:8000/api/health
> ```

**做法 B：给后端容器映射宿主端口，反代填 `127.0.0.1:8000`**

在容器「端口」栏加一条 `127.0.0.1:8000 → 8000`（**绑定地址必须是 `127.0.0.1`**），  
反代目标填 `http://127.0.0.1:8000`。此时走的是宿主机回环，与容器网络无关。

| 做法 | 后端「端口」栏 | 反代目标 | 说明 |
| --- | --- | --- | --- |
| **A（推荐）** | 留空 | `http://qingci-web:8000` | 后端不暴露到宿主，攻击面最小 |
| B | 加 `127.0.0.1:8000 → 8000` | `http://127.0.0.1:8000` | 走宿主回环，直观但多一跳 |
| ❌ | 留空 | `http://127.0.0.1:8000` | **必然 502**：OpenResty 容器里没有这个东西 |
| ❌ | 留空 | `http://localhost:8000` | 同上 |

> ⚠️ 做法 B 里端口**不能**绑成 `0.0.0.0:8000`。那等于把后端直接暴露到公网，  
> 绕过 OpenResty 的全部规则——包括 `/uploads/proctor/` 的抓拍拒绝规则（6.3 ①）。  
> 考生的屏幕截图会变成公开可下载。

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
cd /opt
mv qingci-web qingci-web-broken
mv qingci-web-prev qingci-web      # 或任何上一版目录
docker restart qingci-web          # 容器挂载的宿主路径没变，重启即可跑新代码
```

容器**不需要重建**：项目目录是宿主路径 `/opt/qingci-web/backend` 的挂载，
换掉目录内容后同一个容器就是新代码。

### 8.2 若本次有数据库结构变更

```bash
docker stop qingci-web

# 法一：回退迁移（只写 drop_table 的 downgrade，本项目已实测可用）
docker exec qingci-web alembic downgrade -1

# 法二：恢复迁移前的备份（deploy.sh 已导出到 .backups/）
mysql -h 127.0.0.1 -u root -p -e "DROP DATABASE IF EXISTS qingci_web;
  CREATE DATABASE qingci_web DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
mysql -h 127.0.0.1 -u root -p qingci_web < /opt/qingci-web/.backups/qingci_web_YYYYMMDD_HHMMSS.sql

# 法一需要容器在跑才能 exec，可先 docker start 再执行、再重启
docker start qingci-web
```

> 备份文件同样是「看 `Dump completed` 标记」而不是「看文件存不存在」。

### 8.3 回滚后自检

| 检查项   | 方式                                     |
| ----- | -------------------------------------- |
| 服务存活  | `GET /api/health` 返回 `code: 0`         |
| 数据库连通 | `GET /api/health/db` 返回 `database: up` |
| 迁移版本  | `alembic current` 与这版代码期望一致            |
| 后台可登录 | Passkey + TOTP 登录一次                    |
| 前台可打开 | 首页、一篇文章详情、一条动态                         |
| 图片可访问 | 抽查一条文章的封面图 URL                         |
| 搜索    | 若启用，重建一次索引后能搜到文章                       |

详细步骤见 `docs/backup-restore.md`。

---

## 九、日常运维

```bash
docker restart qingci-web                  # 重启 = 重跑「装依赖 → 迁移 → uvicorn」
docker stop qingci-web
docker logs -f --tail 100 qingci-web       # uvicorn stdout、未捕获的崩溃栈
docker ps --filter name=qingci-web --format '{{.Status}}\t{{.Ports}}'
```

日志分两处，**不要试图合并**：

| 位置                              | 内容                                     | 轮转           |
| ------------------------------- | -------------------------------------- | ------------ |
| `docker logs qingci-web`        | 进程 stdout/stderr（uvicorn 启动信息、未捕获的崩溃栈） | Docker 管理    |
| `backend/logs/app.log`          | 应用自身日志（loguru 写，在挂载目录里）                 | 自动轮转，保留 30 天 |

启动是否真的成功，判据是 `/api/health` 返回了，而不是容器状态是 `Up`。  
配置错误、端口被占、迁移没跑都会让容器活着但不服务。容器启动失败时先用  
`docker logs` 看启动命令在哪一步断的（装依赖 / 迁移 / uvicorn 三段，靠 `&&` 串联）。

开机自启：1Panel 容器列表里给 `qingci-web` 打开「开机自启」，或在  
「计划任务」里加一条开机执行 `docker start qingci-web`。

> `backend/manager.sh` 在生产**不再需要**（容器取代了它的启停与健康检查），  
> 保留它只是为了本地开发。

### 备份

全部由 1Panel 计划任务承担，不在应用内实现。详细策略见 `docs/backup-restore.md`。

| 对象 | 频率 | 保留 | 位置 |
| -- | -- | -- | -- |

| MySQL `qingci_web` | 每日 03:00 | 14 份 | `/www/backup/mysql/` |  
| `backend/uploads/` | 每周一次 | 4 份 | 本地备份目录 |  
| 站点/反代配置 | 随 MySQL 备份 | 14 份 | 同上 |  
| Meilisearch 索引 | **不备份** | — | 可从 MySQL 全量重建 |  
| `.env` | **单独离线保管** | — | 不随常规备份流转 |

---

## 十、本地验证发布包（可选但推荐）

发布包最怕「传上去才发现解不开」。可以在开发机上先把包解开、用本地数据库跑一遍：

```bash
# 开发机上
./release.sh --no-frontend
mkdir -p /tmp/pkgtest && tar -xzf release/qingci-web-latest.tar.gz -C /tmp/pkgtest
cd /tmp/pkgtest/qingci-web-*
cp /path/to/qingci-web/backend/.env.dev backend/.env
./deploy.sh --check-only       # 只读检查：目录、前端产物、.env、数据库目标
```

`--check-only` 在开发机上会报告「宿主机没有可用的 Python」——这是**预期**的，
容器方案下依赖装在容器里。想在本地真的把服务跑起来，直接手动执行容器启动命令的三步：

```bash
cd backend
.venv/Scripts/python.exe -m pip install -r requirements.txt   # Windows；Linux 用 .venv/bin/python
.venv/Scripts/python.exe -m alembic upgrade head
.venv/Scripts/python.exe -m uvicorn app.main:app --host 127.0.0.1 --port 8000
curl -s http://127.0.0.1:8000/api/health
```

能跑通，服务器上就只剩「路径与域名不同」这一类差异了。
