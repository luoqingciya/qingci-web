<script setup lang="ts">
/** 归档（规划书 8.3：按年份归档）。同时处理 /archive 与 /archive/:year。 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { fetchArchive, fetchArchiveYear } from '../../api/blog'
import type { ArchiveYear, PostBrief } from '../../api/types'
import ContentPage from '../../components/ContentPage.vue'
import { setPageMeta } from '../../composables/usePageMeta'
import { formatDate } from '../../utils/format'
import { areaPath } from '../../utils/nav'

const route = useRoute()
const router = useRouter()

const years = ref<ArchiveYear[]>([])
const posts = ref<PostBrief[]>([])
const loading = ref(true)

const activeYear = computed(() => {
  const raw = route.params.year
  return raw ? Number(raw) : null
})

function postPath(slug: string): string {
  return areaPath('blog', `/${slug}`)
}

function selectYear(year: number | null): void {
  void router.push(year ? areaPath('blog', `/archive/${year}`) : areaPath('blog', '/archive'))
}

async function load(): Promise<void> {
  loading.value = true
  try {
    years.value = await fetchArchive()
    posts.value = activeYear.value
      ? await fetchArchiveYear(activeYear.value)
      : []
  } catch {
    years.value = []
    posts.value = []
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  setPageMeta({ title: '归档', description: '按年份浏览全部文章。' })
  void load()
})

watch(() => route.params.year, load)
</script>

<template>
  <ContentPage>
    <h1 class="title">归档</h1>

    <p v-if="loading" class="hint">加载中…</p>
    <p v-else-if="!years.length" class="hint">还没有已发布的文章。</p>

    <template v-else>
      <div class="years">
        <button
          v-for="item in years"
          :key="item.year"
          class="year"
          :class="{ 'is-active': activeYear === item.year }"
          type="button"
          @click="selectYear(activeYear === item.year ? null : item.year)"
        >
          {{ item.year }}
          <span class="year__count">{{ item.total }}</span>
        </button>
      </div>

      <ul v-if="activeYear && posts.length" class="list">
        <li v-for="post in posts" :key="post.id" class="item">
          <RouterLink class="item__link" :to="postPath(post.slug)">
            <span class="item__date">{{ formatDate(post.published_at) }}</span>
            <span class="item__title">{{ post.title }}</span>
          </RouterLink>
        </li>
      </ul>
    </template>
  </ContentPage>
</template>

<style scoped>
.title {
  margin: 0 0 1.5rem;
  font-size: 1.5rem;
  font-weight: 600;
}

.hint {
  color: var(--color-text-muted);
}

.years {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  margin-bottom: 1.75rem;
}

.year {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.35rem 0.9rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-pill);
  background: transparent;
  font-size: 0.875rem;
  color: var(--color-text-muted);
  cursor: pointer;
  transition:
    color 0.2s ease,
    border-color 0.2s ease;
}

.year:hover {
  color: var(--color-text);
}

.year.is-active {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.year__count {
  font-size: 0.75rem;
  opacity: 0.7;
}

.list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item + .item {
  margin-top: 0.25rem;
}

.item__link {
  display: flex;
  gap: 1rem;
  padding: 0.6rem 0.75rem;
  border-radius: var(--radius-sm);
  transition: background 0.2s ease;
}

.item__link:hover {
  background: var(--color-surface);
}

.item__date {
  flex-shrink: 0;
  font-size: 0.8125rem;
  color: var(--color-text-muted);
  font-variant-numeric: tabular-nums;
}

.item__title {
  font-size: 0.9375rem;
}
</style>
