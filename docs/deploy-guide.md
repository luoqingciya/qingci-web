# 部署、升级与发布

## 一、选部署方式

| 方式 | 适用场景 | 配置与数据 |
| --- | --- | --- |
| All-in-One | 单机，想用一条命令安装 | `.env.allinone`，一个持久卷 `qingci_data` 挂到 `/data`。内含 Nginx、MySQL 8.4、Meilisearch 1.12.8、Rust 网关 |
| 分容器 Compose | 已有数据库、搜索服务、反向代理或外部 Docker 网络 | `.env`，`api` 与 `web`，可选 `db` 和 `search` 两个 profile。数据库服务名是 `mysql` |

正式镜像和离线包面向 **Linux amd64**。宿主机需预装 Docker Engine、Docker Compose v2.20.2 或更高版本、Bash、tar、gzip、sha256sum、jq、flock（util-linux）及 GNU coreutils。配置向导从系统随机源生成密钥，建议安装 OpenSSL。为镜像导入、MySQL、搜索索引及备份留出磁盘空间。两种方式择一，固定部署目录和 Compose 项目名，以免升级时挂到新的空卷。

### 网关与后端健康检查

网站接口统一使用 `/api/v1/`。容器内用 `http://127.0.0.1:8001/api/v1/health` 检查 Rust 服务，用 `/api/v1/health/db` 验证数据库。独立的进程探针位于 `/api/v1/gateway/health`。

**从无版本接口升级时**，先更新部署包中的 Compose 模板，让健康检查继承镜像的命令。分容器同时更新同一版本的 `api` 和 `web`。自建反向代理需要保留完整路径，同步更新登录限流、SSO 子请求和 `/api/v1/shell/ws` 的 WebSocket 规则。检查外部监控、定时任务和自写脚本中的旧地址。升级后刷新已经打开的网页，旧接口和未知版本返回 404。

公开文件 `/uploads/`、短链接 `/go/`、托管站点 `/s/`、RSS 和站点地图沿用原地址。Git 子域的推送、Actions 工作流地址和 `/healthz` 保持不变。

使用自建 OpenResty 直接代理 API 容器时，参考 [location 配置](../deploy/openresty/qingci-locations.conf)。宿主机网络模式下将 8001 绑定到宿主机回环地址。若外层代理指向内置 Nginx，继续转发到原有 HTTP 或 HTTPS 入口，无需对外开放网关端口。保留原始 Host、端口、协议和 WebSocket 升级头。具体路由见[开发指南](dev-guide.md#rust-routes)。

升级后将以下域名换成自己的后台域名，检查两次响应是否都包含 `X-Qingci-Runtime: rust`。不携带 Cookie 时，初始化状态应返回 200，工作台仪表盘应返回 401。若仪表盘返回 404，请核对代理配置与容器版本。

```bash
curl -sS -D - -o /dev/null https://admin.example.com/api/v1/auth/setup/status | grep -Ei '^(HTTP/|x-qingci-runtime:)'
curl -sS -D - -o /dev/null https://admin.example.com/api/v1/ws/dashboard | grep -Ei '^(HTTP/|x-qingci-runtime:)'
```

## 二、联网安装

获取正式版本代码或解开同版本部署包。在专用目录内执行以下任一命令。

```bash
# All-in-One
bash allinone-manage.sh init

# 或分容器模式
bash docker-setup.sh --up
```

- 一体化向导会询问根域名、HTTP/HTTPS 端口、MySQL 缓冲池及是否启用搜索，保存 `.env.allinone`。首启生成密钥并写入卷内 `/data/secrets.env`。初始化失败后保留配置，用 `bash allinone-manage.sh start` 重试。
- 分容器向导支持接入外部网络或数据库。不带 `--up` 只写配置并校验。再次运行会备份旧 `.env`。若手工配置，从 `.env.example` 复制，设置站点域名、数据库 URL、随机 `SECRET_KEY`、`FERNET_KEY`、`SETUP_TOKEN` 和 Passkey 参数。使用内嵌服务时让 `COMPOSE_PROFILES=db,search`，数据库 URL 使用 `mysql:3306` 并与 `MYSQL_*` 一致。
- 两份环境文件均须限制读取权限。切勿使用开发密钥。首次打开 `https://admin.example.com/setup` 建立账号并绑定 Passkey。请先配置 HTTPS。完成后清空配置中的 `SETUP_TOKEN`，按下面的重新创建命令应用设置。

## 三、离线安装

在可联网机器打开 [GitHub Releases](https://github.com/luoqingciya/qingci-web/releases)，下载同一版本的三个文件。以下示例使用 v1.3.27。请将命令中的版本号换成实际下载的标签。

| 附件 | 用途 |
| --- | --- |
| `SHA256SUMS` | 校验工具包和镜像包 |
| `qingci-web-v1.3.27-deploy.tar.gz` | 必需。含安装、升级脚本，Compose 配置、文档、许可、版本和镜像校验清单 |
| `qingci-web-v1.3.27-linux-amd64-allinone.tar.gz` | 推荐。单镜像，内置数据库与搜索 |
| `qingci-web-v1.3.27-linux-amd64-compose.tar.gz` | 与上一项二选一。含 API、Web、`mysql:8.4` 和 `getmeili/meilisearch:v1.12.8` |

将文件放进同一目录。在首次安装的空目录运行以下命令。镜像包由 Docker 直接读取，无需手动解压。GitHub 的 Source code 压缩包不包含镜像。

```bash
set -e
version=v1.3.27
mode=allinone   # 分容器改为 compose
tools="qingci-web-$version-deploy.tar.gz"
image="qingci-web-$version-linux-amd64-$mode.tar.gz"
for file in "$tools" "$image"; do
  awk -v f="$file" '$2 == f {print}' SHA256SUMS | sha256sum -c -
done
tar -xzf "$tools"
bash install-offline.sh "$mode" init
```

脚本再次校验镜像包、检查 Docker 服务端架构并执行 `docker load`，启动时强制 `--pull never --no-build`。只导入不启动可把 `init` 换成 `load`。离线包不包含 Docker 安装程序、业务数据或密钥。AI、SMTP、WebDAV、公网证书签发等外部功能仍需相应网络。内网可使用自有 DNS 和受信任的 TLS 证书。

## 四、域名、端口和搜索

主站、博客、动态、管理和考试分别使用 `www`、`blog`、`share`、`admin`、`exam` 子域名。生产后台路径为 `/setup` 与 `/login`，Vite 本地开发才使用 `/admin/setup`。Passkey 的 RP ID 只填主机名，RP Origin 要完整匹配浏览器的协议、域名和非默认端口。已有部署不要随意修改 RP ID。

### 首次配置 HTTPS

一体化默认映射 80 和 443。健康检查只验证 HTTP 和 API，内置 Nginx 收到证书后才监听 443。首次安装时，联网和离线向导均可填写服务器上的证书绝对路径。证书须覆盖 `admin.example.com`，可使用包含该域名的多域名证书或 `*.example.com`。仅含 `example.com` 的证书无法用于后台。

如果已启动，可在原部署目录任选一种方式补装，无需重装镜像或删除卷。请使用与运行镜像同版的工具包。

```bash
# ZIP 根目录包含 fullchain.pem 和 privkey.pem
bash allinone-manage.sh https /root/certs/admin.zip

# 或分别指定完整 PEM 证书链与无口令私钥
bash allinone-manage.sh https /root/certs/fullchain.pem /root/certs/privkey.pem
```

使用新版离线工具包也可执行 `bash install-offline.sh allinone https /root/certs/admin.zip`。此操作只访问正在运行的一体化容器，无需再次加载镜像。迁移旧站请先阅读[备份与恢复](backup-restore.md)，在决定使用的密钥后再导入证书。

自动安装可设置 `QINGCI_CERT_FILE` 指向 ZIP，或同时设置 `QINGCI_CERT_FILE` 和 `QINGCI_KEY_FILE` 指向两个 PEM 文件。将私钥和压缩包保存在仅部署用户可读的目录，放在代码库之外。导入时会检查容器信任链、域名、有效期和私钥配对，使用后台证书服务加密入库并部署到数据卷。脚本会检查内置 HTTPS 的实际证书与 `/setup` 响应，拒绝覆盖已有同名目录或记录。手动导入的证书需在到期前更新，后续请在后台「证书」页管理。其他子域也要有对应证书，全部准备好后再开启全站强制 HTTPS。

执行 `bash allinone-manage.sh status` 检查容器内的 HTTPS，再从外部浏览器打开 `https://admin.example.com/setup`，使用非标准端口时带上端口并匹配 `RP_ORIGIN`。在服务器私下查看 `.env.allinone` 中的 `SETUP_TOKEN`。如口令泄露且尚未建号，先用 `openssl rand -hex 24` 生成新值并替换原值，按第五节命令重建容器后再初始化。

### 外部反向代理

若由外部反代处理 HTTPS，可在向导中跳过证书导入，内部端口改用回环地址和空闲端口，`RP_ORIGIN` 使用浏览器看到的公网地址。此时内置 HTTPS 未启用属于预期。分容器 Web 默认绑定 `127.0.0.1:8080`。用 Caddy 可以这样配置。

```caddyfile
example.com {
    redir https://www.example.com{uri} permanent
}
www.example.com, blog.example.com, share.example.com, admin.example.com, exam.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

外部 Nginx 应保留 `Host` 和 WebSocket 升级头，按连接实际协议重写 `X-Forwarded-Proto`，请求体限制与内部配置协调。仅对可信反向代理开放内部监听端口。

### 分享卡片

一体化和分容器镜像已包含分享预览规则。使用自管 OpenResty 直服前端时，升级时请同步合并 `deploy/openresty/qingci-locations.conf` 的预览规则并保留本机域名和证书配置。外层代理要保留原始 `Host` 和 `User-Agent`，缓存需遵守 `Vary: User-Agent` 和 `Cache-Control: no-store`，防止普通访问收到预览专用 HTML。

生产环境下，普通浏览器访问公开页时，Nginx 通过内部路径 `/social-card/_/page` 取回带元数据的 HTML，并用 SSI 插入 `/qc-entry.html` 中的版本化脚本和样式。请将前端构建目录、网关和代理片段作为一套更新，检查 Nginx 已启用 HTTP SSI 模块。外部请求直接访问这两个内部路径都应得到 404。管理员和考试子域的入口返回 `X-Robots-Tag: noindex, nofollow`。

已发布文章的历史网址直接跳转到现用网址。无法匹配的普通页面由 `X-Accel-Redirect` 返回前端入口。分享抓取使用 `/social-card/_/meta`，旧的 `/social-card/_/resolve` 仍兼容先前的代理配置。自建代理要保留 `internal`、原始请求头覆盖和 `X-Accel-Redirect` 处理。

单条动态的正式地址为 `https://share.example.com/moment/123`。通过微信或 QQ 内置浏览器打开时仍可交互。支持识别明确的分享预览代理，包括 `WeChatShare` 和 `QQShare`。不同平台可能自行缓存或选择不展示预览。需要生成海报时，建议使用站内上传的封面，外部图片需允许跨域读取。

用公开文章的真实地址替换下方示例。第一条应能看到标题、封面和规范地址，第二条应返回前端应用入口。若网址的协议、主域或端口有误，检查网关的 `SITE_DOMAIN` 和 `SITE_URL`。预览封面需要允许访客直接读取。

```bash
url='https://blog.example.com/my-post'
curl -fsSL -A TelegramBot "$url" | grep -E 'og:(title|image|url)'
curl -fsSL -A 'Mozilla/5.0' "$url" | grep 'id="app"'
```

<a id="git-host"></a>

### Git 仓库备份子域

`git.<根域>` 是独立的 HTTPS 推送入口，随网关启动时的 `SITE_DOMAIN` 生成。升级前若该子域已有静态站点、反向代理或重定向，请先迁移到其他地址。修改根域后需同步重建网关和代理。无须使用 Git 功能时可不配置 DNS，无需开通额外端口。

1. 将 `git.example.com` 解析到对外提供 HTTPS 的服务器。GitHub Actions 需要能从运行器访问此地址。
2. 一体化自动选择已落盘且覆盖该域名的证书，支持独立证书、多域名 SAN 和通配符。若未覆盖，在后台「证书与反代」上传 PEM 完整证书链和私钥，或申请新证书，勾选自动落盘和重载。已有证书可在「更多」选择「落盘」。仅覆盖 Git 子域的证书无需使用后台首次安装命令。
3. 分容器及外层代理需独立配置 HTTPS，并将 Git 子域转发给内层 Nginx。保留 Host、Authorization 和 X-GitHub-OIDC，覆盖 X-Forwarded-Proto 为实际协议。在 `TRUSTED_PROXY_CIDRS` 只填写实际代理地址，限制内层端口的访问。允许 512 MiB 请求，建议关闭请求缓冲，支持 32 KiB 请求头和 600 秒传输超时。后台的 `/api/v1/git-backup/repos/<标识>/run` 需允许最长 3600 秒响应时间。
4. 裸机部署需安装 Git，确保服务用户可以执行，并将 `GIT_BACKUP_DIR` 指向持久、独立、仅服务用户可读写的目录，默认是工作目录下的 `git-backups`。避免挂载进静态站点或文件浏览。参照 [OpenResty 示例](../deploy/openresty/qingci-web.conf.example) 末尾的专用站点及 [Git 路由](../deploy/openresty/qingci-git-locations.conf)。
5. 执行 `curl -fsS https://git.example.com/healthz` 应返回 `ok`。进入后台「基础设施 → Git 备份」按[接入与恢复指南](git-backup.md)配置推送凭据和 S3。此子域仅提供健康检查与推送，拒绝明文公网访问、拉取和管理请求。

### 魔方工具的相机权限

在 HTTPS 主站打开 `/cube` 时，浏览器会在用户启动相机后请求授权。单页应用沿用初次加载的响应头，因此主站首页、`/portal` 和 `/cube` 的 HTML 都应返回 `camera=(self)`。后台、其他子域和托管站应返回 `camera=()`，各站均保留 `microphone=()`。

- Docker 部署请同步升级镜像和 Compose 文件。若 `SITE_DOMAIN=example.com`，主站可使用根域名及 `www.example.com`。若填 `www.example.com`，仅匹配该主机名。分容器部署需重建 `web`，让它读取 `SITE_DOMAIN`。
- 自建 OpenResty 直接提供前端文件时，同步更新整个 `deploy/openresty/` 目录，包括[基础响应头](../deploy/openresty/qingci-base-headers.conf)、[安全响应头](../deploy/openresty/qingci-security-headers.conf) 和各站的 [location 片段](../deploy/openresty/qingci-locations.conf)。在前台主站的 `location = /index.html` 和 `location = /social-card/_/page` 中把 `www.example.com` 换成实际主机名，再执行 `nginx -t && nginx -s reload`。外层反向代理应透传 `Permissions-Policy`，避免额外追加 `camera=()`。

用 `curl -sSI https://www.example.com/cube | grep -i '^permissions-policy:'` 检查响应头。升级后请刷新已经打开的首页，再跳转到魔方工具验证。

<a id="redirect-rules"></a>
### 域名和路径重定向

在「服务托管 → 链接中心 → 重定向」新增、编辑、暂停或删除规则。先将来源域名解析到当前服务器，使用 HTTPS 时还需为来源域名配置有效证书。建议先用 302 测试，浏览器可能缓存 301，暂停规则不会清除已有缓存。

| 来源域名 | 匹配范围 | 目标地址 | 结果 |
| --- | --- | --- | --- |
| `old.example.com` | 精确路径 `/guide` | `https://docs.example.com/start?from=old` | 仅命中该路径，保留目标自带的查询参数 |
| `old.example.com` | 整域名 | `https://www.example.com/` | 其他非保留路径统一跳到该地址 |

- 同域名先检查精确路径，再匹配整域名。路径区分大小写，`/` 只代表首页。匹配忽略来源查询参数，跳转不会把来源路径或参数自动附加到目标。
- 精确路径可使用以单个 `/` 开头的站内目标。整域名必须跳到其他域名。请勿配置循环、重复启用同一来源，或覆盖管理登录与核心入口。`/api`、`/.well-known`、`/nginx-health`、`/_qingci_auth` 及其子路径保留给系统。
- 一体化镜像会校验并热重载 Nginx。开启强制 HTTPS 时，已有证书的来源可先升级到 HTTPS。仅用于跳转的域名未命中规则时返回 404。站点原有路径保持原处理方式。
- 分容器或自建反代需自行接入规则文件 `CERT_DIR/.redirects.tsv` 和重载钩子。未配置 `CERT_RELOAD_CMD` 时后台会提示已保存但未重载。无论部署方式，都应通过实际请求检查响应状态与 `Location`。例如运行 `curl -sSI 'https://old.example.com/guide?test=1'`。

### 登录 IP 与防护

- **公网直连**时保持 `TRUSTED_PROXY_CIDRS` 为空。内置 Nginx 覆写传给应用的来源头，登录设备记录服务器所见的网络出口。安全页分别展示登录地址与发生变化的当前地址。旧会话无法追溯丢失的来源。
- **接入反向代理**时，在一体化的 `.env.allinone` 或分容器的 `.env` 中填写 Nginx 实际看到的可信上游地址，例如 `TRUSTED_PROXY_CIDRS=192.0.2.10,2001:db8::10`，然后重建容器。最外层入口须用 `proxy_set_header X-Forwarded-For $remote_addr;` 覆写访客传来的头。仅在上游隔离可靠时才信任代理，切勿信任所有来源或将后端 API 直接暴露公网。多层代理请按[官方 realip 文档](https://nginx.org/en/docs/http/ngx_http_realip_module.html)配置完整可信链。
- **双栈直连**时，IPv6 请求转交纯 IPv4 容器可能只显示 Docker 网关地址。宿主机、Docker 和防火墙支持双栈时，设置 `QINGCI_IPV6=true`。使用支持自动分配 IPv6 子网的 Docker Engine 27 或更高版本。已有一体化实例建议先按原网络升级，确认正常并完成备份，再修改配置，在维护窗口执行下列命令重建项目网络。会短暂断连，请勿添加 `-v`。若 Docker 不支持，恢复为 `false` 后再次启动。分容器如使用外部网络，应由网络维护者配置双栈。详见 [Docker 端口映射](https://docs.docker.com/engine/network/port-publishing/)。
- **登录限流**可在「运维 → 登录保护」修改。密码、Passkey 开始和完成、动态码及恢复码验证按 IP 共享额度。默认平均每分钟 20 次，允许额外突发 10 次。超额返回 429，额度随时间恢复。支持每分钟 2–120 次、突发 2–30 次。保存新速率会重置限流计数。内置 Nginx 另设每分钟 240 次、突发 60 次的入口上限。外部代理仍可能提前限流，请检查自己的代理配置。
- **密码计算并发**每个网关进程最多同时执行 4 个密码计算任务。名额用尽时会返回 HTTP 429 和「身份验证繁忙」，请稍后重试。这类请求仍占用 IP 请求额度，但不会累计为密码错误。
- **自动临时封禁**默认从首次失败起 10 分钟内输错密码、动态码或恢复码累计 5 次，暂停该 IP 的密码登录 15 分钟。可设置统计窗口 1–1440 分钟、失败阈值 2–30 次、封禁时长 1–10080 分钟。修改窗口或阈值将清零未封禁的失败计数。已有封禁保留原到期时间。账号连续失败 5 次起另有 30 秒至 15 分钟的指数退避，可能先于自定义阈值生效。Passkey 可用于恢复，仍受限流。
- **查看和解除**在同一页按 IP 或原因搜索。自动封禁显示剩余时间，手动添加的 IP 或 CIDR 网段由 Nginx 持续拦截。解封只解除选中的条目，账号等待、限流和其他重叠网段仍有效。一体化部署自动重载 Nginx。外部代理需自行接入黑名单文件并重载。变更记录可在「运维 → 操作审计」查询。

```bash
docker compose --env-file .env.allinone -f docker-compose.allinone.yml down
docker compose --env-file .env.allinone -f docker-compose.allinone.yml up -d --no-build --pull never --wait --wait-timeout 240
```

「运维 → 运行日志」可查看应用、Rust 网关、Nginx 错误及访问日志。按来源读取最近 100–1000 行，最多扫描文件末尾 2 MiB。输入关键词、IP 或路径并选择级别可缩小范围。访问日志将 4xx 标为警告、5xx 标为错误，点击精简行可展开完整内容。「操作审计」支持按当前筛选导出本页记录。开启实时跟随后每 3 秒刷新，上滚暂停，浏览器标签页隐藏期间暂停轮询。筛选导出沿用预览中的常见敏感字段遮盖。

两种镜像内置的 Nginx 访问日志保留客户端地址、时间、方法、路径、协议、状态和响应体大小。查询串、来源页、用户名、用户代理和原始转发头不写入访问日志。考试、快传、粘贴和短链等私密路径会遮盖标识。历史文件不会被重写，错误日志和下载原件仍可能含敏感信息，分享前请审核。

外层反向代理需单独配置。使用 OpenResty 时，可在 `http` 块中引入一次 [qingci-access-log.conf](../deploy/openresty/qingci-access-log.conf)，将对应站点的访问日志改为 `access_log /var/log/nginx/access.log qingci_access;`，按实际情况替换路径。检查是否还有其他记录完整请求的日志指令，配置检查通过后重载。

「终端 → 会话日志」按标签或异常筛选本页最近 300 条事件，支持逐行 JSON 导出，离开页面后清空。事件不包含凭据、命令或终端输出。「导出终端输出」会另外保存当前缓冲区，请注意敏感数据。

终端仅支持直连。旧中转书签不会自动连接，核对直连地址后更新书签。旧密钥丢失时请重新填写 SSH 密码或私钥。

<a id="request-protection"></a>
### 反爬与高频请求限制

在「后台 → 基础设施 → 运维 → 访问防护」修改规则。默认启用已知采集器拦截，保存后当前网关立即生效。登录失败封禁和 Nginx 手动黑名单继续在「登录保护」中管理。

| 同一来源 IP 的请求 | 默认速率 | 突发容量 |
| --- | --- | --- |
| 文章、归档、动态、服务导航、关于、RSS、站点地图、分享图等公开内容 | 每分钟 180 次 | 30 次 |
| 站内搜索及文章、动态列表的非空 `keyword` 查询 | 每分钟 30 次，同时消耗公开内容额度 | 6 次 |
| 其他常规网关接口、短链接、子路径托管和直连网关的上传资源 | 每秒 30 次 | 每秒速率的 3 倍 |
| 站点外观和模块配置 | 每秒 120 次 | 480 次 |

各组额度随时间连续恢复。普通请求超限返回 HTTP 429 和 `Retry-After` 等待秒数。公开内容和搜索从第一次超限起 60 秒内合计超限 12 次，暂停该 IP 的内容和搜索访问 5 分钟。等待期间重复请求不会延长暂停时间。可按 IP 搜索，查看原因、剩余时间并手动解除。访问防护只显示当前 Rust 进程的统计，Nginx 提前拒绝的请求不计入。后台修改及手动解除写入操作审计。

开启采集器拦截时，`robots.txt` 声明拒绝名单中的采集器，网关对匹配其 User-Agent 的公开内容和搜索请求返回 403。后台列出完整名单。普通搜索引擎仍受相同频率限制。请求标识可以伪装，低速分布式抓取和大规模流量攻击还需在上游 CDN 或防火墙处理。

一体化和分容器 Web 的内置 Nginx 另设入口上限，每 IP 每秒 120 次、额外突发 480 次。`/assets/` 和 `/uploads/` 使用每秒 300 次、额外突发 2000 次的独立额度。原有登录和终端连接入口仍有专用规则。考生作答与上报路径 `/api/v1/exam/take/`、独立 Git 推送和服务探活不占用上述普通接口额度。共享公网出口的用户共用 IP 额度，部署前请按上节核对可信代理和真实 IP。

规则保存在 `ops_kv_state`。请求计数和临时限制仅存内存，重启后清空。网关最多独立跟踪 16,384 个地址，到达上限时新地址共享备用额度，不对备用额度自动封禁。多实例部署需在各网关重启加载相同配置，计数和解除操作仅作用于当前实例。

<a id="host-files"></a>
### 在后台浏览上传文件、托管站点和宿主机目录

管理员登录后进入「基础设施 → 文件浏览」（后台路径 `/files`）。默认可只读浏览上传目录和托管站点目录，支持预览与下载。后台不会自动取得宿主机文件系统的访问权。若要临时查看远端服务器文件，可通过「终端」的 SFTP 使用已有 SSH 权限。

要显示常用的宿主机目录，请先在宿主机准备一个专用目录，确保容器运行用户有读取权限。只挂载需要共享的普通文件，避免包含私钥、配置、备份或其他机密文件。请勿挂载根目录、用户主目录或 Docker 套接字。以下命令在原部署目录执行，沿用原项目名、镜像标签和数据卷。根据部署方式任选一组，容器可能短暂重建。

```bash
# 一体化
FILE_BROWSER_SOURCE=/srv/共享目录 docker compose --env-file .env.allinone \
  -f docker-compose.allinone.yml -f docker-compose.files.yml \
  up -d --no-build --pull never qingci

# 分容器
FILE_BROWSER_SOURCE=/srv/共享目录 docker compose \
  -f docker-compose.yml -f docker-compose.files-api.yml \
  up -d --no-build --pull never api
```

`FILE_BROWSER_SOURCE` 必须是 Docker 主机上已存在的绝对路径。也可将该变量写入对应环境文件。设置 `FILE_BROWSER_SOURCE` 后，安装与升级脚本自动追加只读覆盖文件。手动运行 `docker compose` 时仍须使用对应的 `-f` 参数，自建网络也要显式传入网络覆盖文件，例如 `-f docker-compose.qingci-network.yml`。撤销共享时，先清除该变量，再移除文件浏览覆盖文件并按原网络编排重建对应服务。直接使用 Docker 时，等效的只读挂载为 `-v /srv/共享目录:/mnt/host-files:ro`。

镜像中 `FILE_BROWSER_HOST_DIR` 默认指向 `/mnt/host-files`。在本机直接运行网关时，可将此变量指向专用目录的绝对路径。重启后从「宿主机目录」核对能否列出预期文件。隐藏文件、符号链接等不会显示。宿主机共享目录请独立备份。

### 内存与备份空间

一体化使用 `.env.allinone`，分容器使用 `.env`。修改后按第五节用原项目和数据卷重建相关容器。使用 `docker stats --no-stream` 在相近负载下对比，结合运维页的 MySQL 缓冲池命中率、慢查询和接口延迟判断。

| 参数 | 默认值与取舍 |
| --- | --- |
| `QINGCI_PROFILE` | 一体化安装时可输入 `small`、`standard`（默认）或 `performance`。三个档位的 MySQL 缓冲池分别为 64、128、256 MiB，最大连接分别为 80、150、200，Rust 连接池上限分别为 8、16、24 |
| `MYSQL_BUFFER_POOL_SIZE` | 仅内置 MySQL 生效。显式容量优先于预设，旧版升级会保留已有的值。希望随预设切换时将此项留空。修改后重建容器，观察内存峰值、缓冲池命中率和慢查询 |
| `MYSQL_PERFORMANCE_SCHEMA` | 内置 MySQL 默认 `OFF`。后台仍通过 `SHOW GLOBAL STATUS` 读取连接数、慢查询和缓冲池命中率等指标。需要分析具体 SQL，或外部监控依赖 `performance_schema`、`sys` 诊断视图时，请在升级或重建前显式设为 `ON` |
| `MALLOC_ARENA_MAX` | 默认 2，限制 glibc 分配区数量。高并发时可按实测调整 |

升级时未设置 `MYSQL_PERFORMANCE_SCHEMA` 的内置实例也采用新默认值。InnoDB 日志缓冲区仍为 16 MiB，MyISAM 键缓存为 1 MiB，TempTable 共享内存预算为 128 MiB。大型临时表可能增加磁盘读写。连接外部 MySQL 时，部署脚本不会修改该实例。

文件中转和静态站点上传会在目标数据卷分块暂存文件。请为并发上传、解压及站点回滚副本预留磁盘空间。单个中转文件和部署包的上限均为 200 MiB，站点单文件为 50 MiB，以上上传表单中的每个文本字段最多 64 KiB。

本地导出和 WebDAV 备份把压缩后的表暂存到容器临时目录，再生成归档。请为两者同时存在预留磁盘空间。恢复时还会暂存解压的表。如将临时目录挂载为 tmpfs，这部分会占用内存。

### 全文搜索

| 开关 | 行为 |
| --- | --- |
| `MEILI_ENABLED=true` | 一体化与新向导默认启用。设为 `false` 后仅保留 SQL 文章检索，分容器可一并移除 `search` profile |
| `MEILI_URL=http://127.0.0.1:7700` | 一体化内置引擎，只绑定容器回环。索引在 `/data/meili`，密钥 `EMBEDDED_SEARCH_KEY` 在 `/data/secrets.env` |
| `MEILI_URL=http://meilisearch:7700` | 分容器使用 `search` profile，索引在 `meili_data`，API 和引擎共享 `MEILI_MASTER_KEY` |
| 自定义 `MEILI_URL` | 指向独立外部实例，配置与实例一致的强随机 `MEILI_MASTER_KEY`。不启用内置服务，不自动清空外部索引 |
| `MEILI_MAX_INDEXING_MEMORY`、`MEILI_MAX_INDEXING_THREADS` | 内置服务索引作业默认 `128MiB` 和 1 线程。内存紧张时可关闭搜索。这是建索引预算，并非容器内存硬上限 |
| `SEARCH_INDEX_SHARES=false` | 默认不检索动态。改为 true 后重建。题库按考试令牌和开放状态隔离 |

不要对公网暴露 7700，也不要将主密钥下发给浏览器。项目自带实例在首次缺少索引时运行 `rebuild-search --if-missing`。日常发布、编辑和删除由后台任务同步。迁移、恢复、启用外部引擎、变更动态开关或同步异常时，在**系统管理 → 系统维护 → 全文搜索**刷新状态，必要时重建。重建会清空并重写项目索引，请用专用实例，在低峰期执行。命令行任选一种方式。

```bash
bash allinone-manage.sh reindex
# 或分容器
docker compose exec -T api qingci-gateway rebuild-search
```

访问 `/api/v1/search?q=关键词&type=post`。`data.degraded=false` 表示引擎完成查询。若返回 true，检查服务健康、密钥、日志和索引。内置进程异常退出时文章搜索会降级。修复后重启并视情况重建索引。

## 五、升级和回退

升级前在[运维中心](ops-center.md#定时任务)确认长任务已结束，保存终端中的工作。收到停止信号后，网关最多等待 10 秒让在途请求和后台写入完成。一体化编排给整个容器预留 30 秒，包含 Nginx、搜索服务和数据库的退出时间。分离部署给 API 容器预留 20 秒。更新已有部署时请使用配套编排文件，以应用这些等待时间。

### 统一运维命令

在原部署目录执行 `./qingci.sh help`。脚本根据 `.env.allinone` 或 `.env` 选择实例。两个文件都存在时显式指定，例如 `./qingci.sh --mode compose status`。安装和运维请使用同一个有 Docker 权限的账号。命令共用目录锁，升级、清理、恢复和演练不能同时执行。

| 命令 | 用途 |
| --- | --- |
| `./qingci.sh install` | 首次安装。默认一体化，可加 `--offline` |
| `./qingci.sh status`、`./qingci.sh logs` | 查看容器及实时日志。用 `logs --upgrade` 查看最近 100 行运维记录 |
| `./qingci.sh check` | 预检可用内存和部署盘空间，校验 Docker、运行版本、数据库、前后台页面及其脚本与样式、已启用的博客与动态子域、分享预览、文章、搜索及 Git 服务 |
| `./qingci.sh upgrade` | 按当前工具包版本在线升级，也可追加正式版标签指定镜像。编排变化时使用配套部署包 |
| `./qingci.sh upgrade --bundle <部署包.tar.gz>` | 同目录准备新版工具包、镜像包及 `SHA256SUMS`，校验后先保存原配置和编排再解包升级 |
| `./qingci.sh upgrade --offline` | 使用已解开的同版本工具包和镜像包。提前解包会覆盖原编排，先独立备份 |
| `./qingci.sh backup`、`./qingci.sh list` | 创建手动快照、查看快照 ID 和校验状态。独立于卷内的手动数据库备份 |
| `./qingci.sh verify [快照ID]` | 校验本机快照，省略 ID 时检查全部 |
| `./qingci.sh cleanup --dry-run` | 查看候选文件、字节数及镜像逻辑大小，共享层可能使实际释放空间较少。确认后用 `./qingci.sh cleanup` |
| `./qingci.sh drill [快照ID]` | 选定快照或最近快照进行隔离还原，核对表数和数据库版本，结束后释放临时资源 |
| `./qingci.sh drill --schedule weekly` | 通过当前用户的 crontab 每周日 03:20 演练，使用宿主机时区。需要 cron 和能访问 Docker 的运行环境。改为 `off` 取消 |
| `./qingci.sh rollback --yes` | 切换到升级前的镜像、环境、文件和数据库 |
| `./qingci.sh restore <快照ID> --yes` | 切换到指定本机快照，恢复前检查本地镜像 ID |
| `./qingci.sh reindex`、`./qingci.sh https <证书包>` | 一体化重建搜索索引、导入 HTTPS 证书 |

部署账号需可写 `.backups/<模式>/` 和 `.qingci-ops/<模式>/`。后者仅通过只读挂载提供脱敏状态文件，详见[运维中心](ops-center.md)。脚本在每次执行前将运维日志裁至最近 500 行。业务日志轮转和浏览器缓存见[性能与日志](performance-logs.md)。

默认预检为快照预留约两份业务文件和内置 MySQL 目录的大小，另计两倍离线镜像包和 512 MiB 余量，要求可用内存至少 128 MiB。可在命令前设置 `QINGCI_MIN_FREE_MB` 和 `QINGCI_MIN_MEMORY_MB` 调整余量。Docker 存储在其他分区时请另查对应空间。HTTPS 检查自动读取一体化证书覆盖的域名。首页可在根域和 www 之间跳转一次，文章和搜索会使用跳转后的主站域名。检查拒绝外部跳转和 HTTPS 降级。外部代理可在命令前设置 `QINGCI_HTTPS_HOSTS="example.com admin.example.com git.example.com"` 指定需通过 HTTPS 验证的已启用域名。未配置 Git 证书时只检查内部 Git 路由。公网 DNS、防火墙和证书链另从外网核验。

### 升级准备

升级前备份旧数据库。当前网关执行 `migrate` 时从 `b92688773307` 自动增量升级到 `qc_20261228_01`，创建留言和浏览统计表。更早的库需先用 v1.3.9 升级至 `b92688773307` 并核验。回退到只识别旧结构的版本需同步恢复升级前数据库快照。保留原 `SECRET_KEY`、`FERNET_KEY`、RP 配置和数据卷。详细步骤见[数据库说明](database.md)。

1. 核对 [上线清单](launch-checklist.md)，保存当前镜像版本和完整数据备份。**沿用原部署目录、配置文件、项目名和卷**。先核对编排差异，保留自定义网络、端口和覆盖文件。勿执行 `down -v`。
2. 确保原服务正在运行，预留新镜像和升级前后两份快照所需的空间。外部 MySQL 请自行备份。保留原配置的 `IMAGE_TAG`，脚本验证通过后会更新它。
3. 离线升级推荐把完整附件放在原部署目录，直接运行上述 `upgrade --bundle`。首次从没有统一入口的旧版迁移时，先单独解包到临时目录，仅复制 `qingci.sh` 和 `deploy/{compose-files,ops,recovery,upgrade}.sh` 到原目录，再调用 `upgrade --bundle`，以保留旧编排。也可按第三节校验并解开新版工具包，保留镜像包，执行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。
4. 在线升级先更新脚本与编排（含 `qingci.sh` 与 `deploy/` 下配套脚本）。以下两组命令按部署方式选一组。

```bash
# 一体化。也可通过 QINGCI_RELEASE_TAG 指定目标版本
bash allinone-manage.sh upgrade
bash allinone-manage.sh status

# 分容器。同样支持 QINGCI_RELEASE_TAG
bash docker-setup.sh --upgrade
docker compose ps
```

### 自动保留两个版本

在线和离线入口都以原容器实际使用的镜像为回滚基线。跨版本升级时，例如从 `v1.3.18` 直接升级到 `v1.3.21`，回滚版本是 `v1.3.18`。脚本先保存升级前快照，再更新容器。确认目标版本、镜像 ID、容器健康、原业务卷和数据库探活后写回配置。两份[升级快照](backup-restore.md#升级快照)校验通过、服务复检正常且上一版镜像仍可用，才会自动清理。

- 清理本部署的旧升级快照、部署目录内过期的 `-deploy.tar.gz` 和本模式的 `-linux-amd64-*.tar.gz`，以及本模式未被容器使用的旧版官方应用镜像。只保留当前和上一版已有的安装包，在线升级不会额外下载离线包。
- 保留手动备份、其他部署模式的镜像包、预下载的更新版本、数据库和搜索镜像、数据卷及无法确认归属的文件。其他容器共用同一应用镜像仓库时，跳过该仓库的清理。
- 已运行相同健康正式版时不重复升级。降级、版本不明确、升级失败或快照复核失败时跳过清理。升级前备份失败会中止升级。升级后备份或清理失败会告警，保持已验证的新服务运行。
- 临时跳过清理可在命令前加 `QINGCI_AUTO_CLEANUP=0`，例如 `QINGCI_AUTO_CLEANUP=0 bash install-offline.sh allinone upgrade`。直接执行 `docker compose up` 不会触发脚本的备份与清理。

### 回退与手动更新

**恢复会中断服务，并回到快照创建时的数据。** 暂停写入、导出新增数据、核对备份时间和镜像后再加 `--yes`。升级失败且旧容器仍可识别时，回滚命令优先使用本次升级前的快照。原服务可用时会额外保留一份安全快照。服务已停止时跳过这次额外备份，原卷依然保留。

自动恢复面向官方稳定版、一体化或分容器内置 MySQL 和标准命名卷。需要使用新版脚本生成的完整快照。手动快照可能比保留的镜像更早，需先导入匹配镜像。外部数据库、非标准挂载和自定义编排路径请按原存储方案手动恢复。演练和恢复先在新的隔离卷解包业务文件，离线导入 SQL，核对表数和迁移版本。演练不切换容器。恢复会核对项目和实际卷映射后重建容器，验证失败尝试切回原配置和原卷。

恢复后保留 `docker-compose.qingci-restore-<模式>.yml`，后续使用统一入口，它会自动加载这个卷映射。手动执行 Compose 时需同时用 `-f` 加载该文件，否则可能重新挂回原卷。确认数据、登录和搜索正常，必要时重建索引，再恢复流量。旧卷与手动快照均不参与自动清理，请按自己的灾备策略保管。

手动更新使用[文件浏览挂载](#host-files)或自定义网络的站点时，还需带上原有的 `-f` 覆盖文件。默认编排下仅调整配置时，执行 `docker compose --env-file .env.allinone -f docker-compose.allinone.yml up -d --pull never --no-build` 或 `docker compose up -d --pull never --no-build`。单纯 restart 不会更新环境变量。确认服务健康，检查数据库、文章搜索、上传文件和登录。新装或升级时等待健康检查通过再切流量。

如果新容器启动或验证失败，一体化脚本尝试回退应用镜像。自动回退不恢复数据或旧编排。手动回退时从保留的上一版工具包取回原编排，核对并恢复原配置和镜像标签，确认本地存在对应镜像。分容器默认编排可执行 `docker compose up -d --pull never --no-build --wait`。如涉及不兼容迁移，请先停止写入，按[备份与恢复](backup-restore.md)恢复匹配版本的数据。

## 六、运维与排障

| 现象 | 排查方式 |
| --- | --- |
| 后台能预览背景图，前台仍是黑底或默认夜景 | 更新到目标版本并刷新前台。在“站点设置 → 外观与主题”确认已保存，检查前台域名下的图片地址能否打开。首页首屏优先显示轮播图，可在关于页核对全局背景 |
| 保存 Nginx 设置后 Passkey 登录和添加设备报错 500 | 更新配套代理配置。保留原 RP ID，核对 RP_ORIGIN 与后台地址。以新装为例，SITE_DOMAIN 填 `example.com`，RP_ID 填 `admin.example.com`，RP_ORIGIN 填 `https://admin.example.com`。无需删除设备 |
| 容器启动失败 | 一体化运行 `bash allinone-manage.sh logs`，分容器运行 `docker compose logs --tail 100 api web`。核对密钥、数据库和迁移 |
| 容器 healthy，后台提示 ERR_CONNECTION_CLOSED | 参考[首次配置 HTTPS](#首次配置-https) 检查证书。内置 HTTPS 验证通过后仍无法访问时，核对 DNS、映射端口、防火墙与外部反代 |
| 搜索无结果 | 检查一体化 `/data/logs/meili.log` 或 `docker compose logs meilisearch`。确认已发布、分词命中和索引文档数 |
| 升级后看似空站 | 检查 Compose 项目名、卷名和目标数据库，定位原数据再操作，避免重复初始化 |
| 离线时要求拉取镜像 | 核对 VERSION、IMAGE_TAG、镜像架构及配置中服务标签。用 `docker image ls` 和 `docker compose config --images` 比较 |
| 外部代理上传 413 或写入 403 | 核对请求体大小、站点 Origin、Host 与转发协议。WebSSH 还要支持 WebSocket |

分容器可在宿主机用 `docker compose exec -T api qingci-gateway` 调用 `purge-sessions`、`purge-snapshots --days 30`、`notify-todo-due --tz-offset-minutes -480`。按需安排定时任务并监控执行结果。

## 七、维护者发版

统一项目版本、Cargo 和 npm 锁文件、脚本默认版本与 [发行说明](release-notes.md)。先推送 main 并等待 CI 成功，再推送带注释的 `vX.Y.Z` 标签。Docker Publish 校验编排，构建并推送 GHCR 的 `qingci-web-api`、`qingci-web-web` 和 `qingci-web-allinone`。正式标签还会更新 latest，生成两种 Linux amd64 镜像包、部署包和校验清单并附加到 GitHub Release。手动从分支触发构建不会创建正式附件。

安装包由 `deploy/package-offline.sh` 生成。重试失败的发布任务时核对同一标签，上传前检查既有附件。源码构建可在仓库根目录执行 `docker build -f Dockerfile.allinone -t qingci-web-allinone:local .`。
