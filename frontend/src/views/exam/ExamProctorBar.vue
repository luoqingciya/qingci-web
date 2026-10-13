<script setup lang="ts">
/**
 * 考生端「监考进行中」状态条（纯展示）。
 *
 * 从 `ExamPanel.vue` 抽出来的：它原来夹在 900 多行的答题面板中间，但本身**没有任何
 * 状态**——输入全是监考 composable 的只读值，输出只有两个「重试」动作。
 * 抽出来之后这部分可以独立审阅，也免得答题面板再长下去。
 */
import type { ScreenShareState } from '../../api/types'

defineProps<{
  /** 屏幕共享状态；null = 还没拿到结果 */
  screenShare: ScreenShareState | null
  /** 屏幕共享的中文标签（由调用方翻译，本组件只管展示） */
  screenShareLabel: string
  snapshotsUsed: number
  snapshotLimit: number
  tabHiddenCount: number
  windowBlurCount: number
  clientInfoSent: boolean
  /** 是否检测到同一 token 在别的标签页打开 */
  duplicateTab: boolean
  /** 是否处于全屏 */
  fullscreen: boolean
  /** 屏幕共享被拒/停止，可重新授权 */
  canRetryScreenShare: boolean
}>()

const emit = defineEmits<{
  retryScreenShare: []
  requestFullscreen: []
}>()
</script>

<template>
  <p class="proctor" :class="`proctor--${screenShare ?? 'pending'}`">
    <span class="proctor__dot" aria-hidden="true"></span>
    <span>监考进行中</span>
    <span class="proctor__sep">·</span>
    <span>屏幕共享：{{ screenShareLabel }}</span>
    <span class="proctor__sep">·</span>
    <span>抓拍 {{ snapshotsUsed }} / {{ snapshotLimit }}</span>
    <template v-if="tabHiddenCount > 0">
      <span class="proctor__sep">·</span>
      <span class="proctor__warn">切屏 {{ tabHiddenCount }} 次</span>
    </template>
    <template v-if="windowBlurCount > 0">
      <span class="proctor__sep">·</span>
      <span class="proctor__warn">失焦 {{ windowBlurCount }} 次</span>
    </template>
    <template v-if="duplicateTab">
      <span class="proctor__sep">·</span>
      <span class="proctor__warn">本场考试在另一个标签页也被打开了</span>
    </template>
    <template v-if="!clientInfoSent">
      <span class="proctor__sep">·</span>
      <span>环境信息上报中…</span>
    </template>
    <!-- 全屏是「尽量争取」的约束：自动请求多半不在用户手势里会被浏览器拒掉，
         所以给考生一个自己点的入口 -->
    <button
      v-if="!fullscreen"
      class="link proctor__retry"
      type="button"
      @click="emit('requestFullscreen')"
    >
      进入全屏
    </button>
    <button
      v-if="canRetryScreenShare"
      class="link proctor__retry"
      type="button"
      @click="emit('retryScreenShare')"
    >
      重新授权屏幕共享
    </button>
  </p>
</template>

<style scoped>
.proctor {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
  margin: 0 0 0.9rem;
  padding: 0.4rem 0.7rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  font-size: 0.75rem;
  color: var(--color-text-muted);
}

.proctor__dot {
  width: 0.45rem;
  height: 0.45rem;
  border-radius: 50%;
  background: var(--color-text-muted);
}

.proctor--granted .proctor__dot {
  background: var(--color-ok);
}

.proctor--denied .proctor__dot,
.proctor--stopped .proctor__dot {
  background: var(--color-danger);
}

.proctor--unsupported .proctor__dot {
  background: var(--color-warn);
}

.proctor__sep {
  opacity: 0.5;
}

.proctor__warn {
  color: var(--color-warn);
}

.proctor__retry {
  margin-left: auto;
}

/* 与答题面板里同名的工具类一致：无边框、主色的文字按钮 */
.link {
  padding: 0;
  border: none;
  background: none;
  font-size: 0.8125rem;
  color: var(--color-accent);
  cursor: pointer;
}
</style>
