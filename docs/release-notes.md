## v1.3.30 · 2027 春节倒计时

- 首页入口和 `/2027` 同步切换到春节倒计时。所有时区的访客都在北京时间 2027 年 2 月 6 日零点迎接正月初一。初一当天首页显示春节祝福，初二零点收起入口，原链接仍可重温烟花。
- 湖畔夜景换上红金色灯笼和烟花，最后 10 秒显示「喜迎羊年」倒数表盘。优化窄屏布局，保留全屏、点击放烟花、默认静音和减少动态效果设置。
- 点击「春节预演」可以提前看倒数和零点光雨，结束后自动恢复实时时间。真正的倒数开始前会暂时收起预演入口。

## 升级注意

- 从 v1.3.29 升级无需修改数据库结构或环境变量。照常备份数据库、配置和数据卷，沿用原有密钥。外部 MySQL 请单独备份。
- 一键升级会在替换编排前创建快照，验证通过后默认保留当前版和上一版。设置 `QINGCI_AUTO_CLEANUP=0` 可暂缓清理。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.30-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.30-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.30/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.30/docs/backup-restore.md)。
