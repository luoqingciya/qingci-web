## v1.3.12 · 三阶魔方复原与移动端导航优化

前台导航新增「魔方」，手机上从「更多」进入。打开 `/cube` 就能用示例试转，也可以照着手里的魔方逐面填色。

- **实物复原**　以白顶、绿前、红右为准，按提示录入 48 格。自动检查颜色数量、重复块、棱块翻转、角块扭转和位置冲突。
- **分步演示**　可拖动立体魔方、切换展开图，跟着高亮层和中文说明单步操作，也可调速播放、回退或复制公式。
- **本地求解**　支持随机打乱和输入打乱公式。浏览器在独立线程中求解并核验结果，颜色和进度保存在当前浏览器，刷新后可继续。
- **入口与布局**　调整窄屏导航和填色操作区，补充全站搜索和后台入口。导航、页面和站点地图均跟随「个人工具箱」开关。

## 升级注意

- 从 v1.3.11 升级无需新增配置或变更数据库结构，继续使用基线 `b92688773307`。尚未达到该基线的旧数据库请先通过 v1.3.9 完成迁移。
- 升级前备份数据库、配置、密钥和持久化文件。保留原部署目录、环境文件、Compose 项目名和数据卷。重建容器会短暂中断访问及终端连接，请避开正在进行的考试。
- 详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.12/docs/deploy-guide.md)和[数据库说明](https://github.com/luoqingciya/qingci-web/blob/v1.3.12/docs/database.md)。

## 选取附件

从同一版本下载 `SHA256SUMS`、文件名以 `-deploy.tar.gz` 结尾的部署工具包，以及一个 Linux amd64 镜像包。

| 文件名后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

使用 `SHA256SUMS` 校验下载的两个包，再解压部署工具包。镜像包保持压缩状态，放在同一目录。首次部署运行 `bash install-offline.sh allinone init` 或 `bash install-offline.sh compose init`。升级在原部署目录运行 `bash install-offline.sh allinone upgrade` 或 `bash install-offline.sh compose upgrade`。详细操作见包内 `docs/deploy-guide.md`。
