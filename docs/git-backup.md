# Git 仓库备份

在「后台 → 基础设施 → Git 备份」管理接收端、仓库凭据和上传计划。生产入口为 `https://admin.example.com/git-backup`，本地 Vite 入口为 `/admin/git-backup`。先按[部署指南](deploy-guide.md#git-host)配置独立子域和 HTTPS。

## 先选接收来源

**全站一次只接受一种来源**。默认选择 GitHub Actions。两种方式共用同一批仓库和定时计划。切换会立即作废全站的推送凭据，切回也不会恢复。切换本身保留暂存和对象存储里的文件。建议切换或重新绑定前先对有改动的仓库执行「立即备份」。

点「添加仓库」，填写仓库标识，例如 `my-project`。标识最多 63 位，使用小写字母、数字、短横线和下划线，以字母或数字开头。每个仓库有独立的推送凭据，**只显示一次**。服务器保存凭据摘要。遗失时在该仓库重新生成并更新推送端，也可单独撤销。撤销后已暂存的内容仍会按计划备份。

### GitHub Actions 主动推送

1. 添加仓库时绑定 GitHub 的 `owner/repo`。从本机模式切换过来时，先绑定或核对每个仓库，再生成凭据。
2. 在对应 GitHub 仓库的 Settings → Secrets and variables → Actions 中新建仓库 Secret，名称为 `GIT_BACKUP_TOKEN`，值为刚生成的凭据。请勿将凭据写入工作流。
3. 从「接入说明」复制该仓库的工作流并提交到 `.github/workflows/git-backup.yml`。推送后查看 Actions 执行结果，也可在默认分支上手动运行。回到后台刷新，确认已收到分支和标签。
4. 工作流用只读权限获取所有分支和标签，生成完整的 Git bundle，通过 HTTPS PUT 发到指定仓库。服务器核对凭据和 [GitHub Actions OIDC 身份](https://docs.github.com/en/actions/reference/security/oidc)，校验签名、仓库名、接收地址、事件和时间。仅接受 `push` 与 `workflow_dispatch`。需要允许工作流使用 `contents: read`、`id-token: write`，服务器需能通过 HTTPS 获取 `token.actions.githubusercontent.com` 的公钥并保持时钟准确。

每次成功接收会用这次快照同步暂存仓库的分支和标签，包括删除已不存在的引用。工作流发送完整历史，单次文件上限 512 MiB。服务器无需保存 GitHub 访问令牌或主动拉取源码。只给可信的仓库成员工作流修改和推送权限。

### 本机 Git 推送

切换到「本机 Git 推送」，在仓库目录运行「接入说明」中的命令。下面的示例会推送所有本地分支和标签，按提示输入该仓库的推送凭据。

```bash
git -c credential.useHttpPath=true push 'https://git@git.example.com/my-project.git' \
  'refs/heads/*:refs/heads/*' 'refs/tags/*:refs/tags/*'
```

用户名固定为 `git`。按路径区分 Git 凭据可避免多个仓库串用密码。只推某个分支时可将两个引用规则替换为 `main`。本机使用标准 Git HTTPS 推送，仅更新显式推送的引用。默认命令不会删除服务器上其他分支，也不强制覆盖历史。服务端拒绝克隆和拉取，单次推送上限 512 MiB。

## 存储与计划

可以先接收推送再配置存储。点「存储与计划」，填写 S3 兼容服务的 HTTPS 端点、区域、已存在的私有存储桶、对象前缀和访问密钥。端点只含协议、主机及可选端口，不含路径、桶名、查询参数和凭据。按供应商要求选择路径式访问或虚拟主机式访问。

| 项目 | 使用建议 |
| --- | --- |
| MinIO | 使用 S3 API 的 HTTPS 端点及实际区域。通常选路径式访问，避免填写控制台地址 |
| [Cloudflare R2](https://developers.cloudflare.com/r2/api/s3/api/) | 使用账户提供的 S3 API 端点，区域填 `auto`，选路径式访问 |
| 其他 S3 兼容服务 | 使用对应区域的直连端点和签名区域，支持 AWS Signature V4，上传响应应返回 ETag |
| 权限 | 仅授予目标前缀的 `PutObject` 即可上传。连接测试调用 [HeadBucket](https://docs.aws.amazon.com/AmazonS3/latest/API/API_HeadBucket.html)，服务可能另需 `ListBucket`。测试通过后仍应实际备份并恢复一次 |
| 凭据 | 两项密钥使用 `FERNET_KEY` 加密保存在私有卷。只改前缀或计划可留空保留原值，更换端点、区域、存储桶或访问风格需重新填写 |
| 保留 | 每次成功上传产生新对象。可在存储端设置版本控制、保留期和生命周期。服务不会自动删除旧对象 |

定时上传默认关闭，可设置 1 至 720 小时间隔，默认 24 小时。网关启动时检查一次，之后每轮完成后等待 60 秒。每个仓库从首次未备份的改动开始计时。同一周期内的多次推送合并成一份最新快照，后续推送不会推迟到期时间。

**到期时只上传有变化的仓库。** 服务比较当前分支、标签及其指向的 Git 对象与上次成功上传的快照。重复推送同一份代码、临时添加又删除标签、分支回到原提交且其他引用未变，都会跳过打包和上传。只要有一个分支或标签最终不同，就会上传该仓库的完整快照。

首次有内容或者切换存储目标、对象前缀后，需要在目标位置建立一份备份。仅修改间隔、开关或更新同一目标的凭据不会触发重复上传。上传失败会保留暂存和上次成功记录，对已到期的改动等待至少 15 分钟再重试。手动点击「立即备份」可强制上传，即使计划已关闭或内容没有变化。

每次每仓库只上传一个独立文件，例如 `git-backups/my-project/20261227T120000Z-abcdef123456.bundle`。文件名使用 UTC 时间和随机后缀。打包和上传逐仓库执行。上传期间可继续推送，新改动会保留待备份状态。归档采用单次 PUT，应用上限为 5 GiB，还需满足供应商限制。临时归档完成后清理，服务器保留裸仓库以便后续增量推送。请预留裸仓库、推送临时文件和归档的空间。

## 从单个文件恢复

在仓库操作中查看最近对象路径，从备份时使用的存储桶下载对应文件，另存为 `backup.bundle`。先查看分支，再将下方的 `main` 换成实际分支名。

```bash
git bundle list-heads ./backup.bundle
git clone -b main ./backup.bundle restored
git -C restored fsck --full
git -C restored branch -a
git -C restored tag
```

要保留全部分支和标签用于迁移，可执行 `git clone --mirror ./backup.bundle restored.git`。参见 [Git bundle 格式与恢复命令](https://git-scm.com/docs/git-bundle)。备份包含分支、标签及其可达的 Git 历史。Git LFS 只含指针，子模块只含引用。LFS 实体、子模块仓库、未提交文件、Issues、PR 和 Actions 产物需单独备份。文件内含完整源码和历史，应限制桶访问权限。

## 排障

- 健康检查不通时，先核对 DNS、证书覆盖、代理传递的 Host、HTTPS 协议和可信代理地址。访问子域根路径返回 404 属于预期。
- 401 时核对全站来源、仓库标识和凭据，检查客户端缓存。Actions 返回 403 时核对绑定仓库、工作流权限、目标 URL、系统时间及代理是否传递 `X-GitHub-OIDC`。
- 413 时核对外层代理限制及实际推送大小。遇到仓库忙或并发任务繁忙时，稍后重新推送或手动重跑工作流。
- 上传失败时在仓库行查看最近错误。检查桶、区域、权限和可用空间。更换上传目标后可手动归档已有仓库，已上传的旧文件仍在原桶。
- 迁机时还需保留[私有暂存卷及原密钥](backup-restore.md#一先明确备份范围)。站点 WebDAV 恢复不会修改 Git 备份配置。若从旧的整卷快照恢复，请重新签发推送凭据，避免沿用快照中的旧授权。
