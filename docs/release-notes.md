## v1.3.15 · 魔方实物取色修复

在前台 `/cube` 的「图像识别」中，拍摄或导入照片时使用新的颜色判定和格缝定位。

- **冷光与荧光贴纸**　修复偏青的白块容易识别成蓝色、荧光黄容易识别成绿色的问题，调整红橙交界处的判断。
- **取景偏移**　根据两条相邻格缝推算贴纸中心，补偿小幅偏移。格缝不明显时按取景框采样，请尽量正对魔方。
- **局部反光**　降低小面积高光对识别置信度的影响。暗光、混色或遮挡严重时仍会标记问号，请核对后填入。照片仅在浏览器本地处理。

## 升级注意

- 从 v1.3.14 升级无需更改配置或数据库结构，继续使用基线 `b92688773307`。尚未达到该基线的旧数据库请先通过 v1.3.9 完成迁移。
- 升级前备份数据库、配置、密钥和持久化文件。保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试。
- 升级后刷新已打开的网页。如需使用相机，请查看[相机权限说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.15/docs/deploy-guide.md#魔方工具的相机权限)。使用旧版数据库时，请先查阅[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.15/docs/database.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
