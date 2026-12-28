<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { fetchMaintenanceStatus, runMaintenanceNow, type MaintenanceStatus } from '../../api/workspace'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import SearchMaintenance from '../../components/settings/SearchMaintenance.vue'
import { useDialog } from '../../composables/useDialog'
import { setPageMeta } from '../../composables/usePageMeta'
import { useToast } from '../../composables/useToast'

const toast = useToast()
const dialog = useDialog()
const error = ref(false)
const maintenance = ref<MaintenanceStatus | null>(null)
const runningMaintenance = ref(false)

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

async function loadMaintenance(): Promise<void> {
  error.value = false
  try {
    maintenance.value = await fetchMaintenanceStatus()
  } catch {
    error.value = true
  }
}

async function triggerMaintenance(): Promise<void> {
  if (!await dialog.confirm({ title:'运行数据库规整', message:'将清理过期会话、过期快照与孤立文件，已清理的内容无法撤销。', tone:'danger', confirmText:'开始规整' })) return
  runningMaintenance.value = true
  try {
    const res = await runMaintenanceNow()
    if (res.skipped) {
      toast.success(res.reason || '已有规整任务正在运行')
    } else {
      const cleaned =
        (res.expired_sessions ?? 0) +
        (res.expired_pending_tokens ?? 0) +
        (res.expired_passkey_challenges ?? 0) +
        (res.purged_snapshots ?? 0) +
        (res.purged_orphan_files ?? 0)
      toast.success(
        `数据库规整完成：清理 ${cleaned} 项过期/孤儿数据，刷新 ${res.analyzed_tables ?? 0} 张表索引统计`,
      )
    }
    await loadMaintenance()
  } catch (err) {
    toast.error(err instanceof Error ? err.message : '数据库规整失败')
  } finally {
    runningMaintenance.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '系统维护' })
  void loadMaintenance()
})
</script>

<template>
  <ContentPage area="admin">
    <PageHeader title="系统维护" />
    <SearchMaintenance class="search-status" />
    <PageState v-if="error" kind="error" title="数据库状态加载失败" action-label="重试" @action="loadMaintenance" />
    <section v-else-if="maintenance" class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">数据库自我规整</h2>
          <p class="st-card__desc">
            {{
              maintenance.enabled
                ? `每 ${maintenance.interval_hours} 小时清理过期会话、令牌、验证挑战、过期抓拍和孤立文件，并更新索引统计。`
                : '自动规整已关闭，可手动清理过期数据和孤立文件。'
            }}
          </p>
        </div>
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="runningMaintenance"
          @click="triggerMaintenance"
        >
          {{ runningMaintenance ? '规整中…' : '立即规整' }}
        </button>
      </div>

      <div class="maint-stats">
        <div class="maint-stat">
          <span class="maint-val">{{ maintenance.table_count }}</span>
          <span class="maint-label">数据表</span>
        </div>
        <div class="maint-stat">
          <span class="maint-val">{{ maintenance.total_rows }}</span>
          <span class="maint-label">估算行数</span>
        </div>
        <div class="maint-stat">
          <span class="maint-val">{{ formatBytes(maintenance.data_bytes + maintenance.index_bytes) }}</span>
          <span class="maint-label">数据 + 索引</span>
        </div>
        <div class="maint-stat">
          <span class="maint-val">{{ formatBytes(maintenance.free_bytes) }}</span>
          <span class="maint-label">可复用空洞</span>
        </div>
      </div>

      <p v-if="maintenance.last_run && !maintenance.last_run.skipped" class="st-hint">
        最近一次规整（{{ maintenance.last_run.trigger === 'manual' ? '手动' : '自动' }}）：
        清理过期会话 {{ maintenance.last_run.expired_sessions ?? 0 }}、2FA 令牌
        {{ maintenance.last_run.expired_pending_tokens ?? 0 }}、Passkey 挑战
        {{ maintenance.last_run.expired_passkey_challenges ?? 0 }}、抓拍
        {{ maintenance.last_run.purged_snapshots ?? 0 }}、孤儿文件
        {{ maintenance.last_run.purged_orphan_files ?? 0 }}，刷新
        {{ maintenance.last_run.analyzed_tables ?? 0 }} 张表统计。
      </p>
    </section>
    <PageState v-else kind="loading" title="正在加载数据库状态" />
  </ContentPage>
</template>

<style scoped src="../../components/settings/settings-shared.css"></style>
<style scoped>
.search-status { margin-bottom: 1.15rem; }
@media (max-width: 34rem) {
  .st-card__head { flex-direction: column; }
}

.maint-stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 0.75rem;
}

.maint-stat {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.8rem 0.95rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
}

.maint-val {
  font-family: var(--font-mono);
  font-size: 1.15rem;
  overflow-wrap: anywhere;
  font-weight: 600;
  color: var(--color-text);
  font-variant-numeric: tabular-nums;
}

.maint-label {
  font-size: 0.72rem;
  color: var(--color-text-dim);
}

@media (max-width: 48rem) {
  .maint-stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
