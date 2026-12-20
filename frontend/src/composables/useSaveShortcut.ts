import { onMounted, onUnmounted, type Ref } from 'vue'

/** 通过原按钮触发，复用禁用条件和表单校验。 */
export function useSaveShortcut(button: Ref<HTMLButtonElement | null>) {
  function handle(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || event.altKey || event.shiftKey ||
        !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 's' ||
        document.querySelector('[aria-modal="true"], dialog[open]')) return
    event.preventDefault()
    if (!event.repeat) button.value?.click()
  }
  onMounted(() => window.addEventListener('keydown', handle))
  onUnmounted(() => window.removeEventListener('keydown', handle))
}
