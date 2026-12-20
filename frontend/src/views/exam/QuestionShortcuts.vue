<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  questions: { id: number }[]
  index: number
  marked: Set<number>
  answers: Record<number, string>
  results?: Record<number, { correct: boolean | null }>
}>()
const emit = defineEmits<{ jump: [index: number] }>()
const groups = computed(() => {
  const positions = props.questions.map((_, i) => i)
  const matches = (match: (id: number) => boolean) =>
    positions.filter(i => match(props.questions[i]!.id))
  const list = [
    { label: '未答', items: matches(id => !props.answers[id]?.trim() && !props.results?.[id]) },
    { label: '标记', items: matches(id => props.marked.has(id)) },
  ]
  if (props.results) list.push({ label: '错题', items: matches(id => props.results?.[id]?.correct === false) })
  return list
})

function next(items: number[]) {
  const target = items.find(i => i > props.index) ?? items[0]
  if (target !== undefined) emit('jump', target)
}
</script>

<template>
  <div class="shortcuts">
    <button v-for="group in groups" :key="group.label" type="button" class="button button--sm"
      :disabled="!group.items.some(i => i !== index)" @click="next(group.items)">
      下一题 · {{ group.label }} ({{ group.items.length }})
    </button>
  </div>
</template>

<style scoped>
.shortcuts { display: flex; gap: .5rem; flex-wrap: wrap; margin-block: .6rem; }
</style>
