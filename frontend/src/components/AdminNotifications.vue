<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { Bell } from '@lucide/vue'
import { useAdminPreference } from '../composables/useAdminPreference'
import { useAdminHealth } from '../stores/adminHealth'
import { areaPath } from '../utils/nav'
import { formatDateTime } from '../utils/format'

const health = useAdminHealth()
const modal = ref<HTMLDialogElement>()
const read = useAdminPreference<string[]>('read', [])
const ignored = useAdminPreference<string[]>('ignored', [])
const archived = ref(false)
const active = computed(() => health.notices.filter(n => !ignored.value.includes(n.id)))
const unread = computed(() => active.value.filter(n => !read.value.includes(n.id)))
const visible = computed(() => archived.value ? health.notices.filter(n => ignored.value.includes(n.id)) : active.value)
function mark(ids: string[]) {
  read.value = [...new Set([...ids, ...read.value])].slice(0, 500)
}
function toggle(id: string) {
  ignored.value = archived.value ? ignored.value.filter(i => i !== id) : [id, ...ignored.value].slice(0, 500)
}
function open() {
  archived.value = false
  modal.value?.showModal()
  void health.refresh(true)
}
const route = useRoute()
watch(() => route.path, () => {
  modal.value?.close()
  void health.refresh()
}, { immediate: true })
</script>

<template>
  <button class="bell" type="button" :aria-label="'通知中心，未读 ' + unread.length" title="通知中心" @click="open">
    <Bell :size="17" /><span v-if="unread.length" />
  </button>
  <Teleport to="body">
    <dialog ref="modal" class="admin-modal" aria-label="通知中心">
      <header><strong>通知中心 · {{ unread.length }} 未读</strong><button class="link" @click="modal?.close()">关闭</button></header>
      <header>
        <button class="link" @click="archived = !archived">{{ archived ? '返回通知' : '查看已忽略' }}</button>
        <button v-if="!archived" class="link" :disabled="!unread.length" @click="mark(unread.map(i => i.id))">全部已读</button>
      </header>
      <p v-if="health.loading" class="muted">正在刷新…</p>
      <p v-else-if="health.failed" role="status">部分通知源暂不可用。</p>
      <p v-else-if="!visible.length" class="muted">{{ archived ? '没有已忽略的通知' : '暂无通知' }}</p>
      <article v-for="n in visible" :key="n.id">
        <RouterLink :to="areaPath('admin', n.path)" :class="{ fresh: !read.includes(n.id) }" @click="mark([n.id]); modal?.close()">
          {{ n.text }}<small>{{ n.date ? formatDateTime(n.date) : '当前异常' }}</small>
        </RouterLink>
        <button v-if="!archived && !read.includes(n.id)" class="link" @click="mark([n.id])">已读</button>
        <button class="link" @click="toggle(n.id)">{{ archived ? '恢复' : '忽略' }}</button>
      </article>
    </dialog>
  </Teleport>
</template>

<style scoped>
.bell:hover { background:var(--color-hover); color:var(--color-text); }
.bell { border:0; background:transparent; border-radius:var(--radius-sm); cursor:pointer; position: relative; padding: .55rem; display: flex; align-items:center; color: var(--color-text-muted); }
.bell span { position: absolute; top: .3rem; right: .3rem; width: .45rem; height: .45rem; border-radius: 50%; background: var(--color-danger); }
header,article { display:flex; align-items:center; justify-content:space-between; gap:.75rem; padding:.7rem 0; }
article { border-top:1px solid var(--color-border-soft); font-size:.9rem; }
article a { flex:1; }
.fresh { color:var(--color-accent); }
small { display:block; color:var(--color-text-muted); }
</style>
