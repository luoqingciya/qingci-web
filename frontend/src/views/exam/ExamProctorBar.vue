<script setup lang="ts">
import { Maximize, ScreenShare, ShieldCheck, TriangleAlert } from '@lucide/vue'

import type { ScreenShareState } from '../../api/types'

defineProps<{
  screenShare: ScreenShareState | null
  screenShareLabel: string
  snapshotsUsed: number
  snapshotLimit: number
  tabHiddenCount: number
  windowBlurCount: number
  clientInfoSent: boolean
  duplicateTab: boolean
  fullscreen: boolean
  canRetryScreenShare: boolean
}>()

const emit = defineEmits<{
  retryScreenShare: []
  requestFullscreen: []
}>()
</script>

<template>
  <section class="proctor" :class="`proctor--${screenShare ?? 'pending'}`" aria-label="监考状态">
    <div class="proctor__row">
      <div class="proctor__status">
        <span class="proctor__title">
          <ShieldCheck :size="16" aria-hidden="true" />监考进行中
        </span>
        <span class="proctor__share" role="status" aria-atomic="true">
          {{ screenShare === 'granted' ? '屏幕共享中' : '屏幕共享' + screenShareLabel }}
        </span>
        <span>抓拍 {{ snapshotsUsed }} / {{ snapshotLimit }}</span>
      </div>
      <div v-if="tabHiddenCount || windowBlurCount" class="proctor__events" role="status" aria-atomic="true">
        <span v-if="tabHiddenCount > 0">切屏 {{ tabHiddenCount }} 次</span>
        <span v-if="windowBlurCount > 0">失焦 {{ windowBlurCount }} 次</span>
      </div>
      <div v-if="canRetryScreenShare || !fullscreen" class="proctor__actions">
        <button
          v-if="canRetryScreenShare"
          class="proctor__retry"
          type="button"
          aria-label="重新授权屏幕共享"
          @click="emit('retryScreenShare')"
        >
          <ScreenShare :size="16" aria-hidden="true" />重新授权
        </button>
        <button
          v-if="!fullscreen"
          type="button"
          title="进入全屏"
          aria-label="进入全屏"
          @click="emit('requestFullscreen')"
        >
          <Maximize :size="15" aria-hidden="true" /><span>进入全屏</span>
        </button>
      </div>
    </div>

    <div class="proctor__notes" role="status" aria-atomic="true">
      <span v-if="!clientInfoSent">环境信息上报中…</span>
      <span v-if="duplicateTab" class="proctor__warn proctor__duplicate">
        <TriangleAlert :size="15" aria-hidden="true" />
        其他标签页也打开了本场考试，请只保留一个答题页。
      </span>
    </div>
  </section>
</template>

<style scoped>
.proctor {
  container-type: inline-size;
  min-width: 0;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
  line-height: 1.5;
  font-variant-numeric: tabular-nums;
  border-block: 1px solid var(--color-border-soft);
}

.proctor__row,
.proctor__status,
.proctor__actions,
.proctor__events,
.proctor__notes {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.35rem 1rem;
}

.proctor__row {
  min-height: 44px;
  gap: 0 1rem;
}

.proctor__status {
  padding-block: 0.55rem;
}

.proctor__title,
.proctor__share,
.proctor button,
.proctor__duplicate {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
}

.proctor__title {
  color: var(--color-text);
  font-weight: 500;
}

.proctor__title svg,
.proctor--granted .proctor__share {
  color: var(--color-ok);
}

.proctor__warn,
.proctor__events,
.proctor--unsupported .proctor__share,
.proctor--denied .proctor__share,
.proctor--stopped .proctor__share {
  color: var(--color-warn);
}

.proctor__notes:not(:empty) {
  padding-block: 0.15rem 0.55rem;
}

.proctor__duplicate svg {
  flex: none;
}

.proctor__actions {
  margin-inline-start: auto;
  gap: 0.5rem;
}

.proctor button {
  justify-content: center;
  min-width: 44px;
  min-height: 44px;
  padding: 0.25rem 0.5rem;
  border: 0;
  background: transparent;
  color: var(--color-text);
  cursor: pointer;
  border-radius: var(--radius-sm);
  transition: background-color 160ms ease;
}

.proctor .proctor__retry {
  color: var(--color-accent);
}

.proctor button:is(:hover, :focus-visible) {
  background: var(--color-surface-soft);
}

.proctor button:active {
  background: var(--color-surface-strong);
}

@container (max-width: 28rem) {
  .proctor__row,
  .proctor__status,
  .proctor__events {
    gap: 0 0.55rem;
    font-size: 0.765rem;
  }

  .proctor__events {
    min-height: 2rem;
  }

  .proctor button {
    padding-inline: 0.25rem;
  }
}

@container (max-width: 20rem) {
  .proctor__retry svg,
  .proctor button span {
    display: none;
  }

  .proctor__title svg {
    display: none;
  }
}
</style>
