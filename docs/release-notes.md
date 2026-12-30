## v1.3.26 · 修复移动端布局与错题本，统一网关配置并新增性能监控

- **前台加载**　博客分类和标签加载时预留位置，减少列表跳动。窄屏和节流模式优先加载较小的 WebP 或 AVIF 背景，考试页跳过全局背景。修复部分 HTTP 环境下错题本白屏的问题。
- **公开页面**　Rust 生成公开页面元数据、文章纯文本预览和结构化数据，保留旧网址跳转和分享卡片。后台与考试入口增加禁止索引的响应头。
- **网关和后台**　保留 Nginx，统一证书、托管、代理和重定向的配置发布与失败回退。图片上传分块暂存，限制并发解码和探活请求。短链支持服务端分页，部分管理表单增加离开提醒。
- **性能监控**　在「后台 → 运维中心 → 性能监控」查看请求趋势、延迟、错误、数据库连接池、缓存、搜索和封禁。公开页面匿名上报加载与交互体验指标，尊重浏览器的 Do Not Track 设置。监控窗口保存在进程内，重启后重新累计。
- **一体化部署**　新增 small、standard 和 performance 三档资源预设。默认使用 standard，保留原有的 MySQL 缓冲池显式设置。

## 升级注意

- 从 v1.3.25 升级无需变更数据库结构。使用同版部署包和镜像，保留原部署目录、项目名、数据卷和密钥。升级会短暂重建容器。外部 MySQL 需另行备份。
- 镜像内已包含新版 Nginx 配置。独立 OpenResty 直服前端时，请同步更新站点片段和完整前端构建目录，保留域名、证书和相机权限设置。确认已启用 HTTP SSI，并保留内部资源文件 `qc-entry.html`。
- 一键升级在替换编排前创建快照，验证通过后默认保留当前版和上一版。需要暂缓轮转时可设置 `QINGCI_AUTO_CLEANUP=0`，核验后用 `./qingci.sh cleanup --dry-run` 查看清理范围。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.26-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.26-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.26/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.26/docs/backup-restore.md)。
