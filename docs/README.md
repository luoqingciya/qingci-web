# 文档索引

## 活跃文档（以现行代码为准）

| 文档 | 用途 | 阅读时机 |
| --- | --- | --- |
| [`dev-guide.md`](dev-guide.md) | 后端架构、认证安全、各业务模块关键实现约定、前端与测试规范 | 动手改代码前 |
| [`database.md`](database.md) | 20 个 Alembic 迁移链索引、表结构说明、外键与索引约定 | 改模型或写迁移时 |
| [`deploy-guide.md`](deploy-guide.md) | 打包、1Panel Python 容器、OpenResty、计划任务、常规发版、回滚与排障 | 部署、升级或排障时 |
| [`backup-restore.md`](backup-restore.md) | MySQL 与上传目录备份策略、恢复步骤、恢复验证口径 | 配备份或灾备恢复时 |
| [`launch-checklist.md`](launch-checklist.md) | 发布包、环境变量、迁移、OpenResty 与功能上线/升级核对清单 | 每次正式上线前 |

## 历史归档（仅作背景参考）

| 文档 | 说明 |
| --- | --- |
| [`plan.md`](plan.md) | 项目初始规划书与架构决策记录（附录 A `D` 编号） |
| [`review-2026-11.md`](review-2026-11.md) | 2026-11 审阅报告与逐轮整改台账快照（升级核对已合入 `launch-checklist.md`） |

## 维护约定

1. **一处事实只写一次**：表结构与迁移进 `database.md`，部署/回滚命令进 `deploy-guide.md`，其余文档引用而不复述。
2. **用现在时写规则**：只记录当前代码遵循的架构约束、边界条件与操作步骤，不留「待补」占位或阶段流水账。
3. **代码与文档同步**：新增环境变量、迁移脚本、CLI 命令或 OpenResty 模板时同步更新对应活跃文档。
