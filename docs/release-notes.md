## v1.3.14 · 魔方多方案求解与拍照识别

在前台打开 `/cube`，选择「图像识别」即可逐面录入实物。手动填色、拖动连涂和已有复原进度仍可使用。

- **多方案求解**　合并多余转动，缩短收尾步骤。最多展示三套经过重放验证的方案，按步数、起手和半圈次数比较。推荐方案取候选中步数最少的解，简单状态可能只有一套。切换方案会回到原始状态。
- **本地识别（试用）**　可以逐面选择照片或打开相机。将整面贴合九宫格，按提示核对朝向和标有问号的颜色。支持拖动、缩放、旋转和手动校色，每面确认后可撤销。照片仅在设备上处理，反光和偏色可能影响识别。
- **相机权限**　HTTPS 前台主站允许同源页面请求摄像头，用户点击「打开相机」后才会发起请求。麦克风仍禁用。摄像头不可用时可选择照片。

## 升级注意

- 从 v1.3.13 升级无需变更数据库结构，继续使用基线 `b92688773307`。尚未达到该基线的旧数据库请先通过 v1.3.9 完成迁移。
- 升级前备份数据库、配置、密钥和持久化文件。保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试。
- 分容器部署请同步更新 Compose 配置并重建 `web`。独立 OpenResty 部署请同步整个 `deploy/openresty/` 目录，更新各站 location 片段和前台主机名。升级后刷新页面，详见[相机权限说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.14/docs/deploy-guide.md#魔方工具的相机权限)和[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.14/docs/database.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
