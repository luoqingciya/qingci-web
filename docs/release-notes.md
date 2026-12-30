## v1.3.27 · 集成 Rust AI 网关，统一模型接入、密钥管理与对话

- **后台**　在「基础设施 → AI 网关」管理上游、模型别名、默认路由和设备密钥。支持 OpenAI 兼容服务、Gemini Interactions 和 Claude Messages，可按设备限制模型和每分钟调用次数。
- **对话**　主站 `/chat` 使用设备密钥或临时密钥连接。支持流式回答、多轮对话、粘贴截图、图片、PDF 和音频输入，具体能力取决于上游模型。后台可直接试用模型。
- **客户端**　OpenAI 兼容 Base URL 为 `https://www.example.com/api/v1/ai`。另提供纯文本 `/ask` 接口和 Rust 命令行客户端，支持管道、附件、续聊和更新。客户端安装需要 Cargo 和依赖源，网站离线运行无需安装 Rust 或 Python。
- **数据与权限**　上游密钥加密保存，设备密钥只显示一次，可随时停用或撤销。临时密钥绑定来源 IP 和管理会话，最多有效 24 小时。调用日志记录模型、耗时、用量和状态，不记录对话正文。

## 升级注意

- 从 v1.3.26 升级时，Rust 服务启动会自动创建四张独立表。升级前请备份数据库、数据卷和环境配置，保留原有 `FERNET_KEY`。外部 MySQL 需要单独备份。WebDAV 恢复时选择「保留本机安全设置」会保留当前网关配置和凭据。
- 升级不会导入其他项目的数据库或凭据。默认沿用现有站内助手配置。要改用网关，请先配置可用的默认路由，再在「AI 网关 → 设置」中启用接管。
- 一体化与分容器镜像已包含流式代理配置。独立反代请同步更新站点片段，核对响应缓冲和读超时。详见 [AI 网关与客户端指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.27/docs/ai-gateway.md)。
- 一键升级会在替换编排前创建快照，验证通过后默认保留当前版和上一版。设置 `QINGCI_AUTO_CLEANUP=0` 可暂缓清理。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.27-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.27-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.27/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.27/docs/backup-restore.md)。
