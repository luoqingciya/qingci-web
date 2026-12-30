<script setup lang="ts">
import { computed, ref } from 'vue'
import { ArchiveRestore, GitBranch, KeyRound } from '@lucide/vue'
import { gitBackup, type GitMode, type GitRepo } from '../../api/gitBackup'
import CopyCode from '../CopyCode.vue'
import AdminModal from '../AdminModal.vue'
import { modeNames, pushCommand, type RepoAction } from './model'

const props = defineProps<{ action: RepoAction; host: string; mode: GitMode }>()
const emit = defineEmits<{ close: []; update: [repo: GitRepo] }>()
const { kind, repo } = props.action
const slug = ref(repo?.slug ?? '')
const github = ref(repo?.github_repo ?? '')
const guide = ref(kind === 'guide' ? repo : undefined)
const token = ref('')
const busy = ref(false)
const error = ref('')
const unchanged = computed(() => kind === 'change' && github.value.toLowerCase() === repo?.github_repo.toLowerCase())
const title = computed(() => {
  if (guide.value) return `接入说明 · ${guide.value.slug}`
  if (kind === 'add') return '添加仓库'
  if (kind === 'change') return `绑定 GitHub 仓库 · ${slug.value}`
  if (kind === 'restore') return `恢复仓库 · ${slug.value}`
  return (repo?.has_token ? '重新生成凭据' : '生成凭据') + ' · ' + slug.value
})

async function issue() {
  if (unchanged.value || guide.value || kind === 'restore') return
  error.value = ''
  busy.value = true
  const source = { mode: props.mode, github_repo: props.mode === 'actions' ? github.value : '' }
  try {
    const result = kind === 'rotate' ? await gitBackup.rotate(slug.value)
      : kind === 'change' ? await gitBackup.changeSource(slug.value, source)
      : await gitBackup.add(slug.value, source)
    guide.value = result.repo
    token.value = result.token
    emit('update', result.repo)
  } catch (err) {
    error.value = err instanceof Error ? err.message : '生成凭据失败'
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <AdminModal :busy="busy" :title="title" @close="emit('close')" @submit="issue">
    <template #icon>
      <ArchiveRestore v-if="kind === 'restore'" />
      <KeyRound v-else-if="token || kind === 'rotate'" />
      <GitBranch v-else />
    </template>

    <template v-if="kind === 'restore' && repo?.last_key">
      <CopyCode title="最近备份的对象路径" :text="repo.last_key" />
      <p class="hint">从备份时的存储桶下载此文件，另存为 backup.bundle。先查看分支，再把示例中的 main 替换为要恢复的分支。</p>
      <CopyCode title="查看分支" text="git bundle list-heads ./backup.bundle" />
      <CopyCode title="克隆到新目录" text="git clone -b main ./backup.bundle restored" />
      <p class="hint">仓库历史随文件一起恢复。Git LFS 文件内容和子模块仓库需另行恢复。</p>
    </template>
    <template v-else-if="guide">
      <div v-if="token">
        <CopyCode secret title="推送凭据" :text="token" />
        <p class="hint warning">凭据只在本次显示，关闭前请复制并妥善保存。</p>
      </div>
      <p v-else class="hint">凭据不会再次显示。如已遗失，可在更多操作中重新生成。</p>
      <template v-if="guide.mode === 'actions'">
        <p class="hint">在 <strong>{{ guide.github_repo }}</strong> 的 Settings → Secrets and variables → Actions 中添加仓库密钥
          <code>GIT_BACKUP_TOKEN</code>，值为推送凭据。将以下工作流提交到仓库。</p>
        <CopyCode title=".github/workflows/git-backup.yml" :text="guide.workflow" />
      </template>
      <template v-else>
        <p class="hint">在本机仓库目录执行以下命令，推送所有本地分支和标签。用户名是 <code>git</code>，提示输入密码时粘贴推送凭据。</p>
        <CopyCode title="本机推送命令" :text="pushCommand(guide.local_url)" />
      </template>
      <p class="hint">首次推送前，请确认 {{ host }} 已解析到服务器且 HTTPS 可用。单次推送上限为 512 MiB，不含 Git LFS 文件内容和子模块仓库。</p>
    </template>
    <template v-else>
      <template v-if="kind !== 'rotate'">
        <label v-if="kind === 'add'" class="field">仓库标识
          <input v-model.trim="slug" class="input" required maxlength="63" pattern="[a-z0-9][a-z0-9_\-]{0,62}"
            autofocus autocapitalize="off" spellcheck="false" placeholder="my-project" />
          <span class="field__hint">以小写字母或数字开头，可包含下划线和连字符，最多 63 位。</span>
        </label>
        <label v-if="mode === 'actions'" class="field">GitHub 仓库
          <input v-model.trim="github" class="input" required placeholder="owner/repo" pattern="[a-zA-Z0-9\-]+\/[a-zA-Z0-9_.\-]+"
            autocapitalize="off" spellcheck="false" />
        </label>
        <p class="hint">全站仅接受 {{ modeNames[mode] }}。{{ mode === 'actions' ? '生成后，请将工作流和凭据添加到绑定的 GitHub 仓库。' : '生成后，请使用本机 Git 客户端推送到服务器。' }}</p>
      </template>
      <p v-if="kind !== 'add'" class="hint warning">
        {{ repo?.has_token ? '生成后原凭据立即失效，请同步更新推送端。' : '新凭据可恢复接收推送。' }}已暂存的代码和备份会保留。
        <template v-if="kind === 'change' && repo?.has_data">下次 Actions 推送会用新仓库的分支和标签覆盖暂存内容，建议提前备份。</template>
      </p>
      <p v-if="error" class="hint hint--error" role="alert">{{ error }}</p>
    </template>
    <template v-if="!guide && kind !== 'restore'" #actions>
      <button class="button button--primary" type="submit" :disabled="busy || unchanged">
        <KeyRound />{{ busy ? '正在生成…' : kind === 'change' ? '绑定并生成新凭据' : '生成推送凭据' }}
      </button>
    </template>
  </AdminModal>
</template>

<style scoped>
code { font-family:var(--font-mono); color:var(--color-text); }
</style>
