<script setup lang="ts">
import { useId, onBeforeUnmount, onMounted, ref, watch } from 'vue'

const props = defineProps<{ busy: boolean; title: string }>()
const emit = defineEmits<{ close: []; submit: [] }>()
const titleId = useId()
const modal = ref<HTMLDialogElement>()
const heading = ref<HTMLHeadingElement>()

onMounted(() => modal.value?.showModal())
onBeforeUnmount(() => modal.value?.close())
// 签发成功后由表单切到说明，窄屏也应先看到一次性凭据。
watch(() => props.title, () => {
  modal.value?.scrollTo(0, 0)
  heading.value?.focus({ preventScroll: true })
}, { flush: 'post' })
</script>

<template>
  <dialog ref="modal" class="modal" :aria-labelledby="titleId" @cancel.prevent="!busy && emit('close')">
    <form class="modal__form" autocomplete="off" @submit.prevent="!busy && emit('submit')">
      <h2 :id="titleId" ref="heading" class="modal__title" tabindex="-1"><slot name="icon" />{{ title }}</h2>
      <fieldset :disabled="busy"><slot /></fieldset>
      <footer class="modal__actions">
        <button class="button" type="button" :disabled="busy" @click="emit('close')">
          {{ $slots.actions ? '取消' : '关闭' }}
        </button>
        <slot name="actions" />
      </footer>
    </form>
  </dialog>
</template>

<style scoped>
.modal { padding:0; color:var(--color-text); border:1px solid var(--color-border); }
.modal__form,fieldset,fieldset :deep(.field) { display:grid; grid-template-columns:minmax(0,1fr); }
fieldset { min-width:0; padding:0; margin:0; border:0; gap:inherit; }
fieldset :deep(p) { margin:0; }
fieldset :deep(.warning) { color:var(--color-warn); }
.modal__actions { display:flex; justify-content:flex-end; gap:.65rem; }
@media(max-width:30rem) {
  .modal__actions { gap:.4rem; }
  .modal__actions :deep(.button) { padding-inline:.5rem; }
  .modal__actions :deep(svg) { display:none; }
}
</style>
