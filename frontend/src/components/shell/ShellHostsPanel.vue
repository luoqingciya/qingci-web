<script setup lang="ts">
import { Server } from '@lucide/vue'
import type { SshHost } from '../../api/shell'
import type { useShellHosts } from './useShellHosts'

const props = defineProps<{ sidebar: ReturnType<typeof useShellHosts>['sidebar'] }>()
const emit = defineEmits<{ connect: [host: SshHost] }>()
const {
  hosts, hostSearch, activeHostGroup, hostError, loadingHosts, savingHost, deletingHostId,
  selectedHostId, hostGroups, visibleHosts, loadHosts, chooseHost, resetForm, removeBookmark,
} = props.sidebar
</script>

<template>
  <aside :inert="savingHost" class="hosts" aria-label="常用主机">
    <div class="hosts__head">
      <h2 class="hosts__title"><Server :size="15" /> 常用主机</h2>
      <button class="link" type="button" @click="resetForm">＋ 新建</button>
    </div>

    <input
      v-if="hosts.length"
      v-model="hostSearch"
      class="field__input host-filter"
      type="search"
      aria-label="搜索主机"
      placeholder="备注、分组、地址或用户名"
    />
    <div v-if="hostGroups.length > 2" class="host-groups" role="group" aria-label="主机分组筛选">
      <button
        v-for="grp in hostGroups"
        :key="grp"
        type="button"
        class="host-group-chip"
        :class="{ 'is-active': activeHostGroup === grp }"
        @click="activeHostGroup = grp"
      >
        {{ grp }}
      </button>
    </div>
    <p v-if="hostError" class="hosts__empty" role="alert">
      {{ hostError }} <button type="button" class="link" @click="loadHosts()">重试</button>
    </p>
    <p v-if="loadingHosts" class="hosts__empty">加载中…</p>
    <p v-else-if="!hosts.length && !hostError" class="hosts__empty">
      填写连接信息后，可将主机保存到这里。
    </p>
    <p v-else-if="hostSearch && !visibleHosts.length" class="hosts__empty">
      没有匹配的主机 <button class="link" type="button" @click="hostSearch = ''">清除搜索</button>
    </p>
    <ul v-else class="hosts__list">
      <li
        v-for="item in visibleHosts"
        :key="item.id"
        class="host-card"
        :class="{ 'is-active': selectedHostId === item.id }"
      >
        <button
          class="host-card__select"
          type="button"
          title="单击编辑配置，双击一键直连"
          @click="chooseHost(item)"
          @dblclick="emit('connect', item)"
        >
          <span class="host-card__name">{{ item.name }}</span>
          <span class="host-card__addr mono">
            {{ item.username }}@{{ item.host }}:{{ item.port }}
          </span>
          <span class="host-card__tag">
            <template v-if="item.group_name && item.group_name !== '默认'">[{{ item.group_name }}] · </template>
            {{ item.auth_type === 'key' ? '私钥' : '密码' }}
            {{ item.has_secret ? '· 已存' : '· 手填' }}
            {{ item.host_key_fingerprint ? '· 指纹' : '' }}
          </span>
        </button>
        <div class="host-card__ops">
          <button
            class="link host-card__go"
            type="button"
            :aria-label="'直连 ' + item.name"
            title="在新标签或当前空闲标签连接"
            @click="emit('connect', item)"
          >
            直连
          </button>
          <button
            class="host-card__del link link--danger"
            type="button"
            :aria-label="'删除书签 ' + item.name"
            :disabled="deletingHostId === item.id"
            @click="removeBookmark(item)"
          >
            {{ deletingHostId === item.id ? '…' : '删除' }}
          </button>
        </div>
      </li>
    </ul>
  </aside>
</template>

<style scoped>
.host-filter { margin-block: 0.5rem; width: 100%; }
.hosts {
  padding: var(--space-4);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-card);
}
.hosts__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 0.6rem;
}
.hosts__title { margin: 0; font-size: var(--text-sm); font-weight: 600; }
.hosts__empty { margin: 0; font-size: var(--text-xs); line-height: 1.6; color: var(--color-text-dim); }
.hosts__list {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  margin: 0;
  padding: 0;
  list-style: none;
}
.host-card {
  display: flex;
  align-items: flex-start;
  gap: 0.35rem;
  padding: 0.55rem 0.65rem;
  border: 1px solid var(--color-border-soft);
  border-radius: var(--radius-sm);
  background: var(--color-input);
}
.host-card:hover { border-color: var(--color-border-strong); }
.host-card.is-active { border-color: var(--color-accent-border); background: var(--color-accent-soft); }
.host-card__select {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.host-card__name {
  font-size: var(--text-sm);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.host-card__addr {
  font-size: 0.72rem;
  color: var(--color-text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.host-card__tag { font-size: 0.68rem; color: var(--color-text-dim); }
.host-card__ops {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 0.25rem;
  flex-shrink: 0;
}
.host-card__go { font-size: 0.72rem; font-weight: 600; color: var(--color-accent); }
.host-card__del { font-size: 0.72rem; }

.host-groups {
  display: flex;
  flex-wrap: wrap;
  gap: 0.3rem;
  margin-bottom: 0.5rem;
}
.host-group-chip {
  padding: 0.15rem 0.5rem;
  border-radius: 999px;
  border: 1px solid var(--color-border-soft);
  background: transparent;
  color: var(--color-text-muted);
  font-size: 0.7rem;
  cursor: pointer;
}
.host-group-chip.is-active {
  border-color: var(--color-accent-border);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}
.hosts {overflow:auto;min-width:0;max-height:max(32rem,calc(100dvh - 11rem))}
.hosts__title {display:flex;gap:.45rem;align-items:center}
.field__input {
  width: 100%;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-input);
  color: var(--color-text);
  font-size: var(--text-sm);
}
.field__input:focus { outline: none; border-color: var(--color-accent-border); }
@media (max-width: 64rem) {
  .hosts {max-height:min(38dvh,22rem)}
  .host-card__ops button {min-height:2.5rem}
}
</style>
