## v1.3.8 · 修复全局背景不显示和固定开关失效

- 修复前台底色遮住全局背景图的问题。原图仍可访问时，升级后刷新页面即可看到已保存的背景，无需重新上传。首页首屏仍优先显示轮播图。
- 桌面和手机端都支持固定背景。关闭固定后，图片随正文滚动，长页面按屏幕尺寸纵向平铺。
- 后台“站点设置 → 外观与主题”与前台共用背景渲染逻辑，模糊和遮罩参数保持一致。图片加载失败时，后台显示提示，前台恢复默认夜景。

## 升级注意

从 v1.3.7 升级无需修改数据库结构，迁移版本仍为 `b92688773307`。升级前备份数据库、密钥、配置和持久化文件，保留原部署目录、Compose 项目名和数据卷。重建一体化容器会短暂中断访问及终端连接。

分容器部署请同步更新 Web 和 API 镜像。从 v1.3.6 或更早版本升级且由自建 Nginx 或 OpenResty 直接代理后端时，请同步[本版路由规则](https://github.com/luoqingciya/qingci-web/blob/v1.3.8/deploy/openresty/qingci-locations.conf)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Web、API 和网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
