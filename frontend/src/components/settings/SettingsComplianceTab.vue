<script setup lang="ts">
import SearchMaintenance from './SearchMaintenance.vue'
import type { MaintenanceStatus } from '../../api/workspace'
import FileUploader from '../FileUploader.vue'

defineProps<{
  active: boolean
  icp: { enabled: boolean; number: string; link: string }
  police: { enabled: boolean; number: string; link: string; icon: string }
  iconUploading: boolean
  iconError: boolean
  maintenance: MaintenanceStatus | null
  runningMaintenance: boolean
}>()

const emit = defineEmits<{
  mark: [field: string]
  uploadPoliceIcon: [files: File[]]
  policeIconInput: []
  policeIconError: []
  triggerMaintenance: []
}>()

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}
</script>

<template>
  <div class="st-stack">
    <div class="st-grid-2">
      <!-- ICP 备案 -->
      <section class="st-card">
        <div class="st-card__head">
          <div class="st-card__head-info">
            <h2 class="st-card__title">ICP 备案</h2>
            <p class="st-card__desc">仅展示在全局页脚，关闭时保留已填写内容。</p>
          </div>
          <label class="st-switch">
            <input
              v-model="icp.enabled"
              class="st-switch__input"
              type="checkbox"
              aria-label="显示 ICP 备案号"
              @change="emit('mark', 'icp')"
            />
            <span class="st-switch__track"><span class="st-switch__thumb" /></span>
          </label>
        </div>

        <div class="beian-body" :class="{ 'is-dimmed': !icp.enabled }">
          <label class="st-field">
            <span class="st-label">备案号</span>
            <input
              v-model="icp.number"
              class="field__input"
              type="text"
              placeholder="京ICP备00000000号"
              @input="emit('mark', 'icp')"
            />
          </label>
          <label class="st-field">
            <span class="st-label">查询链接</span>
            <input
              v-model="icp.link"
              class="field__input"
              type="text"
              placeholder="https://beian.miit.gov.cn/"
              @input="emit('mark', 'icp')"
            />
            <span class="st-hint">留空则默认跳转工信部备案系统首页。</span>
          </label>
        </div>
      </section>

      <!-- 公安备案 -->
      <section class="st-card">
        <div class="st-card__head">
          <div class="st-card__head-info">
            <h2 class="st-card__title">公安备案</h2>
            <p class="st-card__desc">与 ICP 备案独立开关，支持上传官方 PNG / SVG 图标。</p>
          </div>
          <label class="st-switch">
            <input
              v-model="police.enabled"
              class="st-switch__input"
              type="checkbox"
              aria-label="显示公安备案"
              @change="emit('mark', 'police')"
            />
            <span class="st-switch__track"><span class="st-switch__thumb" /></span>
          </label>
        </div>

        <div class="beian-body" :class="{ 'is-dimmed': !police.enabled }">
          <label class="st-field">
            <span class="st-label">备案号</span>
            <input
              v-model="police.number"
              class="field__input"
              type="text"
              placeholder="京公网安备00000000号"
              @input="emit('mark', 'police')"
            />
          </label>
          <label class="st-field">
            <span class="st-label">查询链接</span>
            <input
              v-model="police.link"
              class="field__input"
              type="text"
              placeholder="https://beian.mps.gov.cn/#/query/webSearch?code=…"
              @input="emit('mark', 'police')"
            />
          </label>
          <div class="st-field">
            <span class="st-label">备案图标</span>
            <div class="st-icon-row">
              <span class="st-icon-preview">
                <img
                  v-if="police.icon"
                  :src="police.icon"
                  alt="备案图标预览"
                  @error="emit('policeIconError')"
                />
                <span v-else>无</span>
              </span>
              <input
                v-model="police.icon"
                class="field__input st-icon-input"
                type="text"
                placeholder="留空则不显示图标"
                @input="emit('policeIconInput')"
              />
              <FileUploader
                accept="image/png,image/gif,image/webp,image/svg+xml"
                :disabled="iconUploading"
                :label="iconUploading ? '上传中…' : '上传图标'"
                compact
                @select="emit('uploadPoliceIcon', $event)"
              />
            </div>
            <p v-if="iconError" class="st-hint st-hint--error">
              图片加载失败，请检查地址是否可公开访问。
            </p>
            <details class="hint-details">
              <summary>图标填写说明</summary>
              <p class="st-hint">
                支持以 <code>http</code> 开头的公开图片 URL 或上传后的 <code>/uploads/…</code> 路径。建议 32×32 或 64×64 透明底 PNG / SVG（原样保存不转 WebP）。
              </p>
            </details>
          </div>
        </div>
      </section>
    </div>

    <SearchMaintenance :active="active" />
    <!-- 数据库自我规整 -->
    <section v-if="maintenance" class="st-card">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title">数据库自我规整</h2>
          <p class="st-card__desc">
            {{
              maintenance.enabled
                ? `内置调度已启用（每 ${maintenance.interval_hours} 小时自动运行），自动清理过期会话/令牌/挑战、过期抓拍与孤儿文件并刷新 InnoDB 统计。`
                : '内置自动巡检已关闭（DB_MAINTENANCE_INTERVAL_HOURS=0），仍可随时手动触发。'
            }}
          </p>
        </div>
        <button
          class="button button--sm button--primary"
          type="button"
          :disabled="runningMaintenance"
          @click="emit('triggerMaintenance')"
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
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.beian-body {
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
  transition: opacity 0.2s ease;
}

.beian-body.is-dimmed {
  opacity: 0.48;
}

.hint-details {
  font-size: 0.75rem;
  color: var(--color-text-dim);
}

.hint-details summary {
  cursor: pointer;
  color: var(--color-text-muted);
  user-select: none;
}

.hint-details p {
  margin-top: 0.35rem;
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
