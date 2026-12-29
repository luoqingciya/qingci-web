<script setup lang="ts">
import { computed } from 'vue'
import type { RestoreEvent } from '../../api/backup'
import type { DeploymentInfo } from '../../api/system'
import { formatBytes, formatTime } from './format'

const props = defineProps<{
  view: 'deployment' | 'restores'
  deployment: DeploymentInfo | null
  restores: RestoreEvent[]
}>()

const labels: Record<string, string> = {
  upgrade: '升级', manual: '手动', rollback: '回滚', restore: '恢复',
  verified: '已校验', failed: '失败', unknown: '待校验', success: '成功', running: '进行中',
}

const snapshots = computed(() => [...(props.deployment?.snapshots ?? [])]
  .sort((a, b) => b.created_at.localeCompare(a.created_at)))
const total = computed(() => snapshots.value.reduce((sum, item) => sum + item.size_bytes, 0))
</script>

<template>
  <div class="activity">
    <template v-if="view === 'deployment'">
      <p v-if="!deployment" role="status">暂时无法读取部署状态，请稍后刷新。</p>
      <template v-else>
        <p class="summary">
          <span>运行中 <b>{{ deployment.current }}</b></span>
          <span v-if="deployment.previous">可回滚 <b>{{ deployment.previous }}</b></span>
          <span>本机快照 <b>{{ formatBytes(total) }}</b></span>
        </p>
        <p v-if="!snapshots.length">暂无部署快照。使用新版运维脚本完成备份后，刷新此页查看。</p>
        <ul v-else>
          <li v-for="item in snapshots" :key="item.id">
            <b>{{ item.version }} · {{ labels[item.kind] || item.kind }}</b>
            <span>{{ formatTime(item.created_at) }}</span>
            <span>{{ formatBytes(item.size_bytes) }}</span>
            <span :class="{ warning: item.integrity === 'failed' }">
              {{ item.integrity === 'failed' ? '校验失败' : labels[item.integrity] || '待校验' }}
              <template v-if="item.verified_at"> · {{ formatTime(item.verified_at) }}</template>
            </span>
            <code>{{ item.id }}</code>
          </li>
        </ul>
        <p>本机快照的恢复与回滚通过服务器上的 qingci.sh 执行。</p>
      </template>
    </template>
    <template v-else>
      <p v-if="deployment?.last_restore">
        最近一次本机{{ labels[deployment.last_restore.kind] || '恢复' }}
        <b>{{ deployment.last_restore.version }} · {{ labels[deployment.last_restore.status] }}</b>
        {{ formatTime(deployment.last_restore.at) }}
      </p>
      <p v-if="deployment?.last_drill">
        最近一次恢复演练
        <b>{{ deployment.last_drill.version }} · {{ labels[deployment.last_drill.status] }}</b>
        {{ formatTime(deployment.last_drill.at) }}
      </p>
      <p>{{ restores.length ? '最近 20 次 WebDAV 恢复操作' : '暂无 WebDAV 恢复记录。' }}</p>
      <ul v-if="restores.length">
        <li v-for="event in restores" :key="event.at">
          <b :class="{ warning: !event.success }">{{ event.success ? '恢复成功' : '恢复未完成' }}</b>
          <span>{{ formatTime(event.at) }}</span>
          <span>{{ [event.database && '数据库', event.uploads && '上传文件'].filter(Boolean).join('、') }}</span>
          <span v-if="event.preserve_security">保留本站账号与凭据</span>
          <code>{{ event.backup_id }}</code>
        </li>
      </ul>
    </template>
  </div>
</template>

<style scoped>
.activity { color: var(--color-text-muted); font-size: var(--text-sm); overflow-wrap: anywhere; }
.activity p { margin: .9rem 0 0; line-height: 1.6; }
.activity b { color: var(--color-text); font-weight: 600; }
.activity ul { list-style: none; padding: 0; margin: 1rem 0 0; }
.summary, li { display: flex; align-items: baseline; gap: .45rem 1rem; flex-wrap: wrap; }
li { border-top: 1px solid var(--color-border-soft); padding-block: .95rem; font-variant-numeric: tabular-nums; }
li code { flex-basis: 100%; min-width: 0; font-size: var(--text-xs); }
.activity .warning { color: var(--color-danger); }
</style>
