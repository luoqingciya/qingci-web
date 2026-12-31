## v1.3.28 · 2027 跨年倒计时

- 首页新增实时倒计时，点击可打开主站 `/2027`。所有访客都按北京时间 2027 年 1 月 1 日零点跨年，剩余时间根据设备时钟计算。
- 独立页面沿用湖畔星夜背景，支持全屏、点击放烟花和暂停动效。最后 10 秒放大数字，零点自动切换新年祝福。系统开启减少动态效果时，默认展示静态烟花。
- 页面转入后台时暂停刷新，重新打开时按当前时间校准。元旦当天首页显示祝福入口，1 月 2 日零点自动收起。直接访问 `/2027` 仍可查看祝福。

## 升级注意

- 从 v1.3.27 升级无需修改数据库结构或环境变量。照常备份数据库、配置和数据卷，沿用原有密钥。外部 MySQL 请单独备份。
- 一键升级会在替换编排前创建快照，验证通过后默认保留当前版和上一版。设置 `QINGCI_AUTO_CLEANUP=0` 可暂缓清理。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.28-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.28-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.28/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.28/docs/backup-restore.md)。
