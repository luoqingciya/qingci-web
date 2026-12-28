<script setup lang="ts">
import { computed, ref } from 'vue'
import { Eye, PenLine, BookOpen } from '@lucide/vue'
import { renderMarkdown } from '../../composables/useMarkdown'

const props = defineProps<{ form: { about_content: string } }>()
const emit = defineEmits<{ mark: [field: string] }>()
const preview = ref(false)
const aboutHtml = computed(() => renderMarkdown(props.form.about_content))
const aboutLength = computed(() => props.form.about_content.length)
</script>

<template>
  <div class="st-stack">
    <section class="st-card about">
      <div class="st-card__head">
        <div class="st-card__head-info">
          <h2 class="st-card__title"><BookOpen :size="18" aria-hidden="true" /> 关于页</h2>
          <p class="st-card__desc">使用 Markdown 编辑主站的「关于」页面。</p>
        </div>
        <button class="button button--sm" type="button" :aria-pressed="preview" @click="preview = !preview">
          <PenLine v-if="preview" :size="15" aria-hidden="true" /><Eye v-else :size="15" aria-hidden="true" />
          {{ preview ? '继续编辑' : '预览' }}
        </button>
      </div>

      <div v-if="preview" class="about-preview">
        <div v-if="form.about_content.trim()" class="markdown" v-html="aboutHtml" />
        <p v-else class="st-hint">输入内容后即可查看排版。</p>
      </div>
      <label v-show="!preview" class="st-field">
        <textarea aria-label="关于页内容"
          v-model="form.about_content"
          class="field__textarea about-editor"
          rows="10"
          placeholder="# 关于我&#10;&#10;写点介绍、技术栈或联系方式…"
          @input="emit('mark', 'about_content')"
        />
      </label>
      <span class="st-hint counter">{{ aboutLength }} 字符</span>
    </section>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
<style scoped>
.about .st-card__head { flex-wrap:wrap; gap:.5rem; padding:0; border:0; }
.about .st-card__title { display:flex; gap:.45rem; align-items:center; }
.about .st-card__title svg { color:var(--color-accent); }
.about-preview { min-height:14rem; padding:1rem; overflow-wrap:anywhere; }
.counter { text-align:right; font-variant-numeric:tabular-nums; }
.about-editor {
  font-family: var(--font-mono);
  font-size: 0.85rem;
  line-height: 1.65;
  min-height: clamp(16rem, 44vh, 34rem);
}
</style>
