<script setup lang="ts">
import { computed } from 'vue'
import { Check, CircleMinus, X } from '@lucide/vue'
import type { QuestionOption } from '../../api/types'
import { optionKey, solutionKeys } from './questionState'

const props = defineProps<{
  options: QuestionOption[]
  type: number
  selected: string[]
  disabled?: boolean
  solution?: string | null
}>()
defineEmits<{ pick: [key: string] }>()

const choices = computed(() => {
  const keys = solutionKeys(props.type, props.solution)
  const selected = new Set(props.selected.map(k => optionKey(props.type, k)))
  return props.options.map(option => {
    const key = optionKey(props.type, option.key)
    const picked = selected.has(key)
    const correct = keys.has(key)
    const wrong = keys.size > 0 && picked && !correct
    const missed = correct && !picked && props.type === 2
    return { ...option, picked, correct, wrong, missed }
  })
})
</script>

<template>
  <div class="options" role="group" :aria-label="type === 2 ? '多选题选项' : '单选题选项'">
    <button
      v-for="choice in choices" :key="choice.key" type="button" class="option"
      :class="{ 'is-picked': choice.picked, 'is-correct': choice.correct, 'is-wrong': choice.wrong }"
      :aria-pressed="choice.picked" :disabled="disabled" @click="$emit('pick', choice.key)"
    >
      <span class="option__key" :class="{ square: type === 2 }">{{ choice.key }}</span>
      <span class="option__text">{{ choice.text }}</span>
      <span v-if="choice.missed" class="indicator"><CircleMinus :size="16"/>漏选</span>
      <span v-else-if="choice.wrong" class="indicator"><X :size="17"/>错选</span>
      <span v-else-if="choice.correct" class="indicator"><Check :size="17"/>正确</span>
      <Check v-else-if="choice.picked" class="indicator" :size="19" aria-hidden="true" />
    </button>
  </div>
</template>

<style scoped>
.options {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: .7rem;
}
.option {
  --tone: var(--color-text-muted);
  --edge: var(--color-border);
  --fill: var(--color-surface-soft);
  display: flex;
  gap: .9rem;
  align-items: center;
  padding: .72rem 1rem;
  min-height: 3.55rem;
  border: 1px solid var(--edge);
  border-radius: .85rem;
  background: var(--fill);
  cursor: pointer;
  text-align: left;
  line-height: 1.65;
  color: var(--color-text);
  font-size: var(--text-base);
  transition: background .17s, border-color .17s, transform .17s;
}
.option__key {
  display: grid;
  place-items: center;
  flex: none;
  min-width: 1.9rem;
  height: 1.9rem;
  padding-inline: .28rem;
  border: 1px solid var(--color-border-strong);
  background: var(--color-surface);
  border-radius: 50%;
  font-size: .86rem;
  font-weight: 600;
  color: var(--tone);
  transition: color .17s, background .17s;
}
.option__key.square { border-radius: .5rem; }
.option__text { white-space: pre-wrap; overflow-wrap: anywhere; min-width: 0; }
.option.is-picked {
  --tone: var(--color-accent);
  --edge: var(--color-accent-border);
  --fill: var(--color-accent-soft);
}
.option.is-correct {
  --tone: var(--color-ok);
  --edge: var(--color-ok-soft);
  --fill: var(--color-ok-bg);
}
.option.is-wrong {
  --tone: var(--color-danger);
  --edge: var(--color-danger-soft);
  --fill: var(--color-danger-bg);
}
.option:is(.is-picked,.is-correct) .option__key {
  background: var(--tone);
  border-color: transparent;
  color: var(--color-on-accent);
}
.option:is(.is-correct,.is-wrong) .option__key { color: var(--color-bg-deep); }
.indicator {
  display: inline-flex;
  align-items: center;
  gap: .18rem;
  flex: none;
  margin-left: auto;
  color: var(--tone);
  font-size: var(--text-sm);
}
.option:disabled { cursor: default; opacity: 1; }
@media (hover: hover) {
  .option:not(:disabled):not(.is-picked):hover {
    --edge: var(--color-accent-border);
    --tone: var(--color-accent);
    --fill: var(--color-surface-strong);
  }
}
@media (prefers-reduced-motion: no-preference) {
  .option:active:not(:disabled) { transform: scale(.994); }
  .indicator { animation: select .18s var(--ease-out); }
}
@keyframes select { from { opacity: 0; transform: scale(.8); } }
@media (max-width: 40rem) {
  .option { min-height: 3.25rem; padding: .6rem .72rem; gap: .62rem; }
  .option__key { min-width: 1.72rem; height: 1.72rem; }
}
</style>
