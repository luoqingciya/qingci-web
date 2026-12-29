## v1.3.23 · 后台任务、备份恢复与部署可靠性

- **后台调度**　统一管理巡检、证书续签、数据库维护、WebDAV 和 Git 归档。手动与自动任务互斥，避免重复执行。停机时先停止派发，等待正在提交的写入。
- **HTTP 定时任务**　同一任务运行时禁止重复执行、编辑和删除。工具箱与运维中心同步显示状态和日志，中断后结果未知的请求需要核对后再重试。
- **备份与静态站点**　修复 Git 上传期间继续推送时的状态误报，改进 WebDAV 文件恢复与数据库提交顺序。托管站点按站点串行发布，拒绝损坏或路径重复的归档，发布失败时回退目录。
- **终端与证书**　优化标签页连接释放、SFTP 分块上传和目录切换，拆分证书编辑与校验，减少后台状态查询和重复轮询。
- **升级验证**　检查前后台真实入口脚本、预加载资源和样式，拦截文件缺失、空响应和返回 HTML 的错误配置。保留当前版与上一版作为回滚点。

## 升级注意

- 从 v1.3.22 升级无需变更数据库结构，版本仍为 `qc_20261228_01`。建议使用配套部署包更新编排和运维脚本。升级前等待长任务结束，保存终端工作。网关最多等待 10 秒处理在途任务。
- 若上传目录残留 `.qc-restore-*`，包含文件的备份与恢复会暂停。保留现场，先核对数据库与文件所处的恢复点，详见文末恢复指南。
- 沿用原部署目录、项目名、数据卷与密钥。容器重建时会短暂中断访问。外部 MySQL 需单独备份。恢复快照会覆盖快照时间之后的变更，请先保存新增数据。
- 若需暂缓清理，在升级命令前加 `QINGCI_AUTO_CLEANUP=0`，核验后可用 `./qingci.sh cleanup --dry-run` 预览，再执行 `./qingci.sh cleanup`。

## 离线附件

下载同一版本的 `SHA256SUMS`、`qingci-web-v1.3.23-deploy.tar.gz` 和一种 Linux amd64 镜像包。

| 镜像包后缀 | 适用场景 |
| --- | --- |
| `-allinone.tar.gz` | 单容器，含 MySQL、Meilisearch、Nginx 和 Rust 网关 |
| `-compose.tar.gz` | 分容器，含 Web、API、MySQL 和 Meilisearch 镜像 |

校验两个压缩包后，首次安装解压部署包，执行 `./qingci.sh install --offline` 或 `./qingci.sh --mode compose install --offline`。镜像包保持压缩状态。

旧版首次升级时，在原部署目录放好三个文件，先仅提取运维脚本，保留原编排供升级前备份。

```bash
pack=qingci-web-v1.3.23-deploy.tar.gz
tar -xzf "$pack" ./qingci.sh ./deploy/{compose-files,ops,recovery,upgrade}.sh
./qingci.sh check
./qingci.sh upgrade --bundle "$pack"
./qingci.sh verify
```

详见[部署指南](https://github.com/luoqingciya/qingci-web/blob/v1.3.23/docs/deploy-guide.md)和[备份与恢复](https://github.com/luoqingciya/qingci-web/blob/v1.3.23/docs/backup-restore.md)。
