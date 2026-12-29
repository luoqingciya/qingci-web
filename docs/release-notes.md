## v1.3.24 · 公开网址与分享预览修复

- **文章网址**　新文章按标题生成的地址最长 48 个字符，优先保留完整的拼音音节和单词，重名时自动加序号。已有文章改标题、清空网址字段或恢复历史版本都会保留原网址。更改已保存的网址需手动确认保存。
- **跨域链接**　修复后台复制的剪贴板、文件分享链接误指向管理域名，以及在博客或生活分享页搜索服务时打开错误子域的问题。旧版管理域名下的剪贴板和文件分享地址自动转到主站。导航同步按托管站点实际开放的域名和子路径生成入口。
- **打开与复制**　统一文章、考试、工具箱、导航和静态托管的地址展示。移动端长链接可换行，浏览器不允许写入剪贴板时可手动复制。正文中的跨站链接增加箭头提示。
- **分享卡片**　公开页面支持预览标题、摘要和封面，并可使用设备的系统分享。兼容旧版文章分享地址。支持常见分享服务直接抓取公开网址，过滤跟踪参数，抓取不增加文章阅读数。草稿、定时未发布文章、后台和令牌页不生成专属卡片。

## 升级注意

- 从 v1.3.23 升级无需变更数据库结构，版本仍为 `qc_20261228_01`。使用同一版本的部署包和镜像，沿用原部署目录、项目名、数据卷与密钥。重建容器期间访问会短暂中断。外部 MySQL 需单独备份。
- 内置 Nginx 已包含预览分流。使用独立 OpenResty 直服前端的站点请同步合并新版 `deploy/openresty/qingci-locations.conf`，保留现有域名与证书配置。外层代理应保留 `Host` 和 `User-Agent`，缓存需遵守 `Vary` 与 `Cache-Control`。
- 升级验证通过后默认保留当前版和上一版。若需暂缓清理，在升级命令前加 `QINGCI_AUTO_CLEANUP=0`，核验后可用 `./qingci.sh cleanup --dry-run` 预览，再执行 `./qingci.sh cleanup`。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.24-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.24-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.24/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.24/docs/backup-restore.md)。
