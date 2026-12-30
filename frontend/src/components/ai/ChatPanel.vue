<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { ArrowUp, Bot, Copy, LogOut, Paperclip, Plus, RotateCcw, Square, X } from '@lucide/vue'
import MarkdownIt from 'markdown-it'
import DOMPurify from 'dompurify'
import { gateway, complete, models, payload, revoke, type Attachment, type Message, type Model } from '../../api/aiGateway'
import { useDialog } from '../../composables/useDialog'
import { useToast } from '../../composables/useToast'
import SelectField from '../SelectField.vue'

const props = defineProps<{ admin?: boolean }>()
const md = new MarkdownIt({ html: false, breaks: true }).disable('image')
function markdown(s: string) {
  return DOMPurify.sanitize(md.render(s), { FORBID_TAGS: ['img', 'iframe', 'video', 'audio'] })
}
const toast = useToast()
const dialog = useDialog()
const key = ref('')
const connected = ref(false)
const connecting = ref(false)
const loading = ref(false)
const uploading = ref(false)
const error = ref('')
const input = ref('')
const model = ref('')
const tokens = ref(0)
const options = ref<Model[]>([])
const messages = ref<Message[]>([])
const files = ref<Attachment[]>([])
const picker = ref<HTMLInputElement>()
const transcript = ref<HTMLElement>()
const preview = ref<HTMLDialogElement>()
const selected = ref<Attachment>()
const history = ref<{ title: string; messages: Message[] }[]>([])
const ready = computed(() => !loading.value && !uploading.value && (!!input.value.trim() || !!files.value.length))
const last = computed(() => messages.value.at(-1))
const choice = computed(() => options.value.map(m => ({ label: m.id + (m.is_default ? ' · 默认' : ''), value: m.id })))
let controller: AbortController | undefined
let disposed = false
let follow = true
function describe(e: unknown) { return e instanceof Error ? e.message : '连接网关失败' }
function release() {
  if (key.value.startsWith('gwt-')) void revoke(key.value).catch(() => {})
  key.value = ''
}
async function connect() {
  if (connecting.value) return
  connecting.value = true
  error.value = ''
  const current = controller = new AbortController()
  try {
    if (props.admin) key.value = (await gateway.issue()).key
    if (disposed) { release(); return }
    options.value = await models(key.value, current.signal)
    if (!options.value.length) throw new Error('此密钥没有可用模型，请检查路由和授权')
    model.value = (options.value.find(i => i.is_default) || options.value[0]!).id
    connected.value = true
  } catch (e) {
    error.value = describe(e)
    if (props.admin) release()
  } finally { connecting.value = false }
}
function reset() {
  messages.value = []
  input.value = error.value = ''
  files.value = []
  tokens.value = 0
  selected.value = undefined
}
function newChat(index = -1) {
  const target = index >= 0 ? history.value.splice(index, 1)[0] : undefined
  if (messages.value.length) {
    history.value.unshift({ title: messages.value[0]?.content.slice(0, 24) || '附件对话', messages: messages.value.map(m => ({ role: m.role, content: m.content })) })
    history.value.length = Math.min(10, history.value.length)
  }
  reset()
  if (target) messages.value = target.messages
  follow = true
  void scroll()
}
async function disconnect() {
  if (!await dialog.confirm({ title: '结束对话？', message: '清除本页所有对话和密钥，临时密钥会一并撤销。', confirmText: '结束' })) return
  release()
  history.value = []
  connected.value = false
  reset()
}
onMounted(() => { if (props.admin) void connect() })
onBeforeUnmount(() => { disposed = true; controller?.abort(); if (props.admin) release() })
function track() {
  const el = transcript.value
  if (el) follow = el.scrollHeight - el.scrollTop - el.clientHeight < 80
}
async function scroll() {
  await nextTick()
  if (transcript.value && follow) transcript.value.scrollTop = transcript.value.scrollHeight
}
async function send(retry = false) {
  if (loading.value || uploading.value || (!retry && !ready.value)) return
  error.value = ''
  const turns = messages.value.slice()
  if (retry) {
    if (turns.at(-1)?.role === 'assistant') turns.pop()
    if (turns.at(-1)?.role !== 'user') return
  } else turns.push({ role: 'user', content: input.value.trim(), files: files.value })
  const body = payload(model.value, turns)
  if (new Blob([body]).size > 16 * 1024 * 1024 || turns.length > 256) {
    error.value = '上下文过长，请减少附件或新建对话'
    return
  }
  messages.value = [...turns, { role: 'assistant', content: '' }]
  const reply = messages.value.at(-1)!
  const current = controller = new AbortController()
  loading.value = follow = true
  input.value = ''
  files.value = []
  tokens.value = 0
  void scroll()
  try {
    await complete(key.value, body, current.signal, d => {
      if (d.content) reply.content += d.content
      if (d.reasoning_content) reply.thought = (reply.thought || '') + d.reasoning_content
      if (d.tokens) tokens.value = d.tokens
      if (follow) void scroll()
    })
  } catch (e) {
    error.value = current.signal.aborted ? '已停止生成' : describe(e)
    if (!reply.content) messages.value.pop()
  } finally {
    loading.value = false
    void scroll()
  }
}
async function attach(list?: FileList | null) {
  if (uploading.value || loading.value || !list?.length) return
  uploading.value = true
  error.value = ''
  try {
    for (const file of Array.from(list)) {
      if (files.value.length >= 10 || file.size > 10 * 1024 * 1024 || !file.size) throw new Error('每条可选 10 个非空附件，单个不超过 10 MiB')
      if (!/^(image\/(png|jpeg|webp|gif)|application\/pdf|audio\/(mpeg|wav|x-wav|ogg|flac|aac))$/.test(file.type)) throw new Error('仅支持常用图片、PDF 或音频')
      const url = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader()
        reader.onload = () => resolve(String(reader.result))
        reader.onerror = () => reject(new Error('读取文件失败'))
        reader.readAsDataURL(file)
      })
      if (files.value.reduce((n, f) => n + f.url.length, url.length) >= 16 * 1024 * 1024) throw new Error('附件编码后超过 16 MiB')
      files.value.push({ name: file.name, mime: file.type.replace('x-wav', 'wav'), url })
    }
  } catch (e) { error.value = describe(e) }
  finally { uploading.value = false; if (picker.value) picker.value.value = '' }
}
function paste(e: ClipboardEvent) {
  if (e.clipboardData?.files.length) { e.preventDefault(); void attach(e.clipboardData.files) }
}
function zoom(f: Attachment) { selected.value = f; preview.value?.showModal() }
async function copy(s: string) {
  try { await navigator.clipboard.writeText(s); toast.success('回答已复制') }
  catch { error.value = '复制失败，请手动选择文本' }
}
</script>

<template>
  <form v-if="!connected" class="signin" @submit.prevent="connect">
    <Bot :size="34" />
    <h2>{{ admin ? '对话测试' : '连接模型服务' }}</h2>
    <label v-if="!admin" class="field">访问密钥
      <input v-model.trim="key" class="input" type="password" placeholder="gw-… 或 gwt-…" autocomplete="off" required />
    </label>
    <p class="hint">{{ admin ? '使用当前管理会话签发临时密钥' : '请向管理员获取密钥。仅在本页保留，刷新后需重新输入。' }}</p>
    <p v-if="error" role="alert" class="hint hint--error">{{ error }}</p>
    <button class="button button--primary" :disabled="connecting">{{ connecting ? '连接中…' : '开始对话' }}</button>
  </form>
  <section v-else class="chat" @dragover.prevent @drop.prevent="attach($event.dataTransfer?.files)">
    <div class="tools">
      <SelectField v-model="model" :options="choice" aria-label="对话模型" :disabled="loading" />
      <button class="button" :disabled="loading || uploading" @click="newChat()"><Plus :size="16" />新对话</button>
      <button class="button" :disabled="loading || uploading" aria-label="结束对话" title="结束对话" @click="disconnect"><LogOut :size="17" /></button>
    </div>
    <details v-if="history.length">
      <summary>本页历史 · {{ history.length }}（仅文本）</summary>
      <button v-for="(item,i) in history" :key="i" class="button button--sm" :disabled="loading" @click="newChat(i)">{{ item.title }}</button>
    </details>
    <div ref="transcript" class="feed" tabindex="0" aria-label="对话记录" @scroll="track">
      <div v-if="!messages.length" class="intro"><Bot :size="35" /><strong>想聊些什么？</strong>
        <p class="hint">可粘贴截图或拖入图片、PDF、音频。消息和附件会发送给所选模型。</p>
      </div>
      <article v-for="(m,i) in messages" :key="i" :class="m.role">
        <div class="row">
          <small>{{ m.role === 'user' ? '你' : '助手' }}</small>
          <button v-if="m.role === 'assistant' && m.content" class="link" title="复制回答" aria-label="复制回答" @click="copy(m.content)"><Copy :size="15" /></button>
        </div>
        <div v-if="m.files?.length" class="row">
          <template v-for="(f,j) in m.files" :key="j">
            <button v-if="f.mime.startsWith('image/')" @click="zoom(f)"><img :src="f.url" :alt="f.name" /></button>
            <small v-else>{{ f.name }}</small>
          </template>
        </div>
        <details v-if="m.thought"><summary>思考过程</summary><p class="plain">{{ m.thought }}</p></details>
        <p v-if="m.role === 'user' || loading && i === messages.length - 1" class="plain">{{ m.content || (m.role === 'assistant' ? '正在生成…' : '') }}</p>
        <div v-else class="answer" v-html="markdown(m.content)" />
      </article>
    </div>
    <div class="row">
      <span role="status" :class="error ? 'hint hint--error' : 'hint'">{{ error || (tokens ? '本次使用 ' + tokens + ' Token' : '对话仅保留在本页') }}</span>
      <button v-if="last && !loading" class="link" @click="send(true)"><RotateCcw :size="14" />重新生成</button>
    </div>
    <form class="composer" @submit.prevent="send()">
      <div v-if="files.length" class="row">
        <div v-for="(f,i) in files" :key="i" class="file">
          <button v-if="f.mime.startsWith('image/')" type="button" @click="zoom(f)"><img :src="f.url" :alt="f.name" /></button>
          <span v-else>{{ f.name }}</span>
          <button type="button" class="link" :aria-label="'移除' + f.name" @click="files.splice(i, 1)"><X :size="16" /></button>
        </div>
      </div>
      <textarea v-model="input" aria-label="输入消息" placeholder="输入消息，Shift + Enter 换行" rows="3" @paste="paste"
        @keydown.enter.exact="e => { if (!e.isComposing) { e.preventDefault(); send() } }" />
      <div class="row">
        <input ref="picker" type="file" hidden multiple accept="image/png,image/jpeg,image/gif,image/webp,application/pdf,audio/*" @change="attach(picker?.files)" />
        <button class="button" type="button" :disabled="loading || uploading" @click="picker?.click()"><Paperclip :size="16" />{{ uploading ? '读取中' : '附件' }}</button>
        <button v-if="loading" type="button" class="button" @click="controller?.abort()"><Square :size="15" />停止</button>
        <button v-else class="button button--primary" :disabled="!ready"><ArrowUp :size="17" />发送</button>
      </div>
    </form>
    <dialog ref="preview" aria-label="图片预览" @click="preview?.close()">
      <img v-if="selected" :src="selected.url" :alt="selected.name" />
      <button class="button" aria-label="关闭预览" @click="preview?.close()"><X :size="18" /></button>
    </dialog>
  </section>
</template>

<style scoped>
.signin,.chat { display:grid; gap:.85rem; grid-template-columns:minmax(0,1fr); margin:1rem auto; max-width:56rem }
.signin { max-width:25rem; margin:clamp(2rem,10vh,6rem) auto }
.signin > svg,.intro svg,small { color:var(--color-accent) }
h2,p { margin:0 }
.tools { display:grid; gap:.5rem; grid-template-columns:minmax(0,1fr) auto auto; align-items:center }
.row,.file { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:.6rem; overflow-wrap:anywhere }
.row img { width:4rem; height:4rem; object-fit:cover; border-radius:.55rem; cursor:zoom-in }
.feed { height:clamp(16rem,43dvh,42rem); overflow:auto; overscroll-behavior:contain; padding:.5rem; border-block:1px solid var(--color-border-soft) }
.intro { display:grid; justify-items:center; align-content:center; gap:.7rem; text-align:center; height:100% }
article { margin:.75rem 0 1.4rem; overflow-wrap:anywhere; line-height:1.8 }
.user,.composer { padding:.85rem 1rem; border-radius:1rem; background:var(--color-hover) }
.user { max-width:88%; width:fit-content; margin-left:auto }
.plain { white-space:pre-wrap }
.answer :deep(pre),.answer :deep(table) { overflow:auto; max-width:100%; display:block; padding:.75rem; background:var(--color-hover); border-radius:.6rem }
.answer :deep(a) { color:var(--color-accent); text-decoration:underline }
.link,summary { display:inline-flex; gap:.35rem; align-items:center; min-height:2.5rem; cursor:pointer }
summary { color:var(--color-text-muted); font-size:var(--text-sm); margin-right:.5rem }
.composer { border:1px solid var(--color-border) }
.composer:focus-within { border-color:var(--color-accent) }
textarea { resize:vertical; width:100%; padding:.2rem; border:0; background:transparent; color:inherit; font:inherit; outline:none }
dialog { padding:0; border:0; border-radius:1rem; background:var(--color-canvas) }
dialog img { max-width:86vw; max-height:80dvh; display:block }
dialog button { position:absolute; top:.5rem; right:.5rem }
dialog::backdrop { background:#0009 }
@media(max-width:32rem){ .tools { grid-template-columns:1fr auto } .tools > :first-child{ grid-column:1/-1 } .feed {height:36dvh} }
</style>
