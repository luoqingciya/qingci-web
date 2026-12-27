## v1.3.13 · 魔方连续填色与触屏操作修复

在 `/cube` 选好颜色后，用鼠标或手指按住拖动，就能一次涂好多个格子。

- **九宫格和展开图**　快速划过时补齐中间格，展开图支持跨面连涂。中心块保持固定，同一笔反复划过也不会擦掉颜色。
- **立体预览**　默认拖动旋转视角。打开「拖动填色」后，拖动贴纸上色，拖动空白处仍可旋转。
- **撤销与重做**　松手后整笔保存，一次即可撤销或重做。单点同色格仍可擦除。系统中断手势时会放弃未完成的这一笔。
- **触屏操作**　修复快速滑动后紧接着点击撤销或切换模式偶尔无响应的问题。调整窄屏工具栏和提示，减少填色时的布局跳动。

## 升级注意

- 从 v1.3.12 升级无需新增配置或变更数据库结构，继续使用基线 `b92688773307`。尚未达到该基线的旧数据库请先通过 v1.3.9 完成迁移。
- 升级前备份数据库、配置、密钥和持久化文件。保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试。
- 详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.13/docs/deploy-guide.md)和[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.13/docs/database.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
