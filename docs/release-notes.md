## v1.3.29 · 2027 跨年烟花秀

- 从首页进入 `/2027`，可以在星空、远山和湖面倒影中观看烟花升空、绽放。最后 10 秒切换到金色倒数表盘，两岸烟花交替升空，北京时间零点迎来金色光雨和新年祝福。
- 点击「跨年预演」可提前体验最后 10 秒和零点祝福。预演结束后恢复实时时间，临近零点时自动为正式倒数留出时间。元旦后可点击「重温跨年」再次观看。
- 倒数和烟花音效默认关闭，点右上角扬声器开启。保留全屏、暂停动效和点击放烟花，支持系统的减少动态效果设置。调整窄屏祝福文字的间距，避免换行。

## 升级注意

- 从 v1.3.28 升级无需修改数据库结构或环境变量。照常备份数据库、配置和数据卷，沿用原有密钥。外部 MySQL 请单独备份。
- 一键升级会在替换编排前创建快照，验证通过后默认保留当前版和上一版。设置 `QINGCI_AUTO_CLEANUP=0` 可暂缓清理。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.29-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.29-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.29/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.29/docs/backup-restore.md)。
