<script setup lang="ts">
import { ref, watch } from 'vue'
import FileUploader from '../FileUploader.vue'

const url = defineModel<string>({ required: true })
defineProps<{ label: string; accept: string; uploading: boolean; fallback?: string }>()
const emit = defineEmits<{ upload: [files: File[]] }>()
const failed = ref(false)
watch(url, () => { failed.value = false })
</script>

<template>
  <div class="st-field">
    <span class="st-label">{{ label }}</span>
    <div class="st-icon-row">
      <span class="st-icon-preview">
        <img v-if="(url || fallback) && !failed" :src="url || fallback" :alt="label + '预览'"
          referrerpolicy="no-referrer" @error="failed = true" />
        <span v-else>无</span>
      </span>
      <input v-model="url" class="field__input st-icon-input" type="text" :aria-label="label + '地址'"
        :placeholder="fallback ? '留空使用默认图标' : '留空不显示图标'" maxlength="255" :disabled="uploading" />
      <FileUploader :accept="accept" :disabled="uploading" :label="uploading ? '上传中…' : '上传图标'"
        compact @select="emit('upload', $event)" />
      <button v-if="url" class="button button--sm" type="button" :disabled="uploading" @click="url = ''">清除</button>
    </div>
    <p v-if="failed" class="st-hint st-hint--error" role="alert">图片加载失败，请检查地址。</p>
    <p class="st-hint"><slot /></p>
  </div>
</template>

<style scoped src="./settings-shared.css"></style>
