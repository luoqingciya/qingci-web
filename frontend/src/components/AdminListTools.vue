<script setup lang="ts">
import SelectField from './SelectField.vue'
import AdminDisclosure from './AdminDisclosure.vue'
import { computed, ref, watch } from 'vue'
import { useDialog } from '../composables/useDialog'
import { useToast } from '../composables/useToast'

const props = defineProps<{
  ids: number[]
  columns: string[]
  sorts: string[]
  actions: string[]
  apply: (id: number, action: string) => Promise<unknown>
}>()
const emit = defineEmits<{ reload: [] }>()
const sort = defineModel<string>('sort', { required:true })
const hidden = defineModel<string[]>('hidden', { required:true })
const selected = defineModel<number[]>('selected', { required:true })
const all = computed(() => !!props.ids.length && props.ids.every(id => selected.value.includes(id)))
const busy = ref(false)
const dialog = useDialog()
const toast = useToast()
watch(() => props.ids, ids => {
  if (selected.value.some(id => !ids.includes(id))) selected.value = selected.value.filter(id => ids.includes(id))
})
async function run(action: string) {
  if (busy.value || !selected.value.length) return
  const ids = selected.value.slice()
  const ok = await dialog.confirm({
    title: '批量' + action,
    message: '确认将选中的 ' + ids.length + ' 项批量' + action + '吗？更改将立即生效。',
    confirmText: '确认' + action,
    tone: 'danger',
  })
  if (!ok) return
  busy.value = true
  const failed: number[] = []
  try {
    for (const id of ids) {
      try { await props.apply(id, action) } catch { failed.push(id) }
    }
    selected.value = failed
    if (failed.length) toast.error(failed.length + ' 项未成功，已保留选择，请核对后重试')
    else toast.success('已' + action + ' ' + ids.length + ' 项')
    emit('reload')
  } finally { busy.value = false }
}
</script>
<template>
  <div class="tools">
    <label><input type="checkbox" :checked="all" :indeterminate="!!selected.length && !all" :disabled="busy || !ids.length"
      @change="selected = all ? [] : ids.slice()" /> 本页全选</label>
    <template v-if="selected.length">
      <span>已选 {{ selected.length }}</span>
      <button v-for="a in actions" :key="a" type="button" class="link" :disabled="busy" @click="run(a)">批量{{ a }}</button>
    </template>
    <div class="preferences">
      <SelectField v-model="sort" aria-label="排序方式" :disabled="busy"
        :options="sorts.map(label => ({ label, value:label }))" />
      <AdminDisclosure label="显示列">
        <label v-for="c in columns" :key="c">
          <input type="checkbox" :checked="!hidden.includes(c)" @change="hidden = hidden.includes(c) ? hidden.filter(x => x !== c) : [...hidden,c]" />
          {{ c }}
        </label>
      </AdminDisclosure>
    </div>
  </div>
</template>
<style scoped>
.tools { display:flex; flex-wrap:wrap; align-items:center; gap:.75rem; margin:1rem 0; color:var(--color-text-muted); font-size:var(--text-sm); }
label { display:inline-flex; align-items:center; gap:.45rem; cursor:pointer; white-space:nowrap; min-height:2.25rem; }
.preferences { display:flex; align-items:center; gap:.6rem; margin-left:auto; }
.preferences :deep(.select__trigger) { font-size:var(--text-sm); min-height:2.35rem; padding:.4rem .65rem; }
@media(max-width:60rem) {
  .tools { gap:.35rem; }
  label, .preferences :deep(.select__trigger) { min-height:44px; }
  .preferences { gap:.35rem; }
}
</style>
