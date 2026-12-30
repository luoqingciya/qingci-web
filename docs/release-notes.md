## v1.3.25 · 修复文章改址与短链计数，新增链接中心

- **文章网址**　升级后，已发布文章改址会保留旧网址并直接 301 跳转到当前地址。连续改名或改回原名不会产生跳转链。撤回文章后停止跳转。
- **短链计数**　HEAD、已识别的分享预览和预取不再消耗访问次数。并发请求不能超出次数上限，计数写入失败时不会跳转。
- **链接中心**　在「后台 → 服务托管 → 链接中心」管理短链、重定向、历史网址和分享模板。可检查站内链接与上传图片，查看近 30 天的短链来源、失效原因和流量变化。原有后台入口仍可用。
- **前台分享**　新增章节链接、单条动态地址、网址与 Markdown 等三种复制格式，以及在浏览器内生成的二维码和海报。优化微信和 QQ 等分享预览，统一抓取规则，公开内容变更后更新卡片缓存。
- **升级验证**　一键升级会检查已启用的博客与生活分享子域、入口资源和分享卡片，验证通过后再轮转备份和离线包。

## 升级注意

- 从 v1.3.24 升级时自动增建 `post_aliases` 和 `link_stats` 两张表，保留原有文章和短链累计点击数。历史网址和分类统计从升级后开始记录。数据库基线仍为 `qc_20261228_01`。使用同版部署包和镜像，保留原部署目录、项目名、数据卷与密钥。重建容器会短暂中断访问，外部 MySQL 需另行备份。
- 内置 Nginx 已包含历史网址查询和预览分流。使用独立 OpenResty 直服前端的站点请同步合并新版 `deploy/openresty/qingci-locations.conf`，保留现有域名与证书配置。外层代理应保留 `Host` 和 `User-Agent`，缓存需遵守 `Vary` 与 `Cache-Control`。
- 升级验证通过后默认保留当前版和上一版。若需暂缓清理，在升级命令前加 `QINGCI_AUTO_CLEANUP=0`，核验后可用 `./qingci.sh cleanup --dry-run` 预览，再执行 `./qingci.sh cleanup`。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.25-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.25-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.25/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.25/docs/backup-restore.md)。
