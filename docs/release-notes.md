## v1.3.22 · 升级回滚、增量备份与运维中心

- **升级与回滚**　统一使用 `./qingci.sh` 运维。升级先检查资源并保存原配置、内置数据库和业务文件，验证容器、数据卷、站点和接口后再创建新版快照。支持根域和 www 之间的首页跳转，避免将正常跳转误判为故障。
- **版本保留**　通过复核后，自动清理本部署过期的升级快照、安装包和闲置应用镜像，保留当前版和上一版。手动备份不参与轮换。支持预览清理、快照校验和隔离恢复演练。
- **运维中心**　后台展示运行与回滚版本、任务记录和本机快照。新增任务重试、服务告警和资源趋势，优化数据库维护查询与日志轮转。
- **WebDAV**　智能增量备份在数据无变化且依赖完整时跳过上传。可校验恢复点、查看凭据可读性及恢复记录。
- **前端性能**　静态资源预压缩并按文件指纹缓存，图表按需加载，旧页面遇到资源更新时会提示刷新。

## 升级注意

- 宿主机需安装 Docker Compose、Bash、`jq` 和 `flock`。从 v1.3.21 升级会补齐待办和会话索引，数据库版本仍为 `qc_20261228_01`。关闭自动迁移时请执行 `qingci-gateway migrate`。
- 沿用原部署目录、项目名、数据卷与密钥。容器重建时会短暂中断访问。外部 MySQL 需单独备份。恢复快照会覆盖快照时间之后的变更，请先保存新增数据。
- 若需暂缓清理，在升级命令前加 `QINGCI_AUTO_CLEANUP=0`，核验后可用 `./qingci.sh cleanup --dry-run` 预览，再执行 `./qingci.sh cleanup`。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.22-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.22-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.22/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.22/docs/backup-restore.md)。
