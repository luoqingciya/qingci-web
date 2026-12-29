# 文档索引

## 活跃文档（以现行代码为准）

| 文档 | 用途 | 阅读时机 |
| --- | --- | --- |
| [`dev-guide.md`](dev-guide.md) | 后端架构、Rust `qingci-gateway` 平台模块、认证安全、SSO `auth_request` 与前端规范 | 动手改代码前 |
| [`database.md`](database.md) | Rust 数据库基线、旧版迁移链索引、表结构说明、外键与索引约定 | 改模型或写迁移时 |
| [`deploy-guide.md`](deploy-guide.md) | All-in-One 单镜像（Nginx + MySQL 8.4 + Meilisearch + Rust 后端）、Docker Compose、离线安装、只读挂载宿主机目录、发版回滚与排障 | 部署、升级或排障时 |
| [`git-backup.md`](git-backup.md) | GitHub Actions 或本机推送、S3 上传计划、单仓库恢复 | 配置 Git 备份时 |
| [`backup-restore.md`](backup-restore.md) | MySQL 与上传目录备份策略、恢复步骤、恢复验证口径 | 配备份或灾备恢复时 |
| [运维中心](ops-center.md) | 版本、定时任务、告警和数据库趋势 | 日常巡检与排障 |
| [增量备份](incremental-backup.md) | 归档依赖、无变更跳过、恢复检查 | 设置 WebDAV 时 |
| [性能与日志](performance-logs.md) | 静态资源缓存、按需加载和日志轮转 | 调整代理、存储与保留期限时 |
| [`launch-checklist.md`](launch-checklist.md) | 发布包、环境变量、迁移、OpenResty 与功能上线/升级核对清单 | 每次正式上线前 |

- [发行说明](release-notes.md)列出随包资源与升级注意事项。
- [AGPLv3 许可全文](../LICENSE)与[第三方组件说明](third-party.md)随部署包分发。

## 历史归档（仅作背景参考）

| 文档 | 说明 |
| --- | --- |
| [`plan.md`](plan.md) | 项目初始规划书与架构决策记录（附录 A `D` 编号） |
| [`review-2026-11.md`](review-2026-11.md) | 2026-11 审阅报告与逐轮整改台账快照（升级核对已合入 `launch-checklist.md`） |

## 维护约定

1. **一处事实只写一次**：表结构与迁移进 `database.md`，部署/回滚命令进 `deploy-guide.md`，其余文档引用而不复述。
2. **用现在时写规则**：只记录当前代码遵循的架构约束、边界条件与操作步骤，不留「待补」占位或阶段流水账。
3. **代码与文档同步**：新增环境变量、迁移脚本、CLI 命令或 OpenResty 模板时同步更新对应活跃文档。
