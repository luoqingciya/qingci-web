<script setup lang="ts">
import { ref } from 'vue'
import { KeyRound, Save } from '@lucide/vue'
import { gateway, type AiGateway, type Resource } from '../../api/aiGateway'
import AdminModal from '../AdminModal.vue'
import CopyCode from '../CopyCode.vue'
import SelectField from '../SelectField.vue'
import { resetAIStatus } from '../../composables/useAI'

const props = defineProps<{ data: AiGateway; kind: Resource | 'settings'; id?: number }>()
const emit = defineEmits<{ close: []; saved: [] }>()
const names = { providers: '上游服务', routes: '模型路由', keys: '设备密钥', settings: '网关设置' }
const presets = [
  ['OpenAI', 'openai_compat', 'https://api.openai.com/v1'],
  ['DeepSeek', 'openai_compat', 'https://api.deepseek.com/v1'],
  ['硅基流动', 'openai_compat', 'https://api.siliconflow.cn/v1'],
  ['OpenRouter', 'openai_compat', 'https://openrouter.ai/api/v1'],
  ['Ollama', 'openai_compat', 'http://127.0.0.1:11434/v1'],
  ['Gemini', 'gemini', 'https://generativelanguage.googleapis.com/v1beta'],
  ['Claude', 'anthropic', 'https://api.anthropic.com/v1'],
  ['自定义', 'openai_compat', ''],
] as const
const protocols = [
  { value: 'openai_compat', label: 'OpenAI 兼容' },
  { value: 'gemini', label: 'Gemini Interactions' },
  { value: 'anthropic', label: 'Claude Messages' },
]
const p = ref({ name: '', base_url: '', provider_type: 'openai_compat', timeout_sec: 120,
  enabled: true, notes: '', has_key: false, ...props.data.providers.find(i => i.id === props.id), api_key: '', clear_key: false })
function preset([name, type, url]: typeof presets[number]) {
  p.value.name = name === '自定义' ? '' : name
  p.value.base_url = url
  p.value.provider_type = type
  p.value.api_key = ''
}
const r = ref({ alias: '', provider_id: props.data.providers[0]?.id ?? null, upstream_model: '', system_prompt: '',
  default_max_tokens: null as number | null, default_temperature: null as number | null,
  enabled: true, is_default: !props.data.routes.length, ...props.data.routes.find(i => i.id === props.id) })
const existing = props.data.keys.find(i => i.id === props.id)
const k = ref({ name: '', enabled: true, rate_limit_rpm: 60, ...existing,
  route_ids: existing?.route_ids.filter(id => props.data.routes.some(route => route.id === id)) ?? [] })
const restricted = ref(!!existing?.route_ids.length)
const settings = ref({ name: props.data.settings.name || 'AI 网关', assistant: !!props.data.settings.assistant })
const secret = ref('')
const busy = ref(false)
const error = ref('')
async function save() {
  if (secret.value) return
  busy.value = true
  error.value = ''
  const data = {
    providers: p.value,
    routes: { ...r.value, default_max_tokens: r.value.default_max_tokens || null,
      default_temperature: String(r.value.default_temperature) === '' ? null : r.value.default_temperature },
    keys: { ...k.value, route_ids: restricted.value ? k.value.route_ids : [] },
    settings: settings.value,
  }
  try {
    if (props.kind === 'keys' && restricted.value && !k.value.route_ids.length) throw new Error('请至少选择一个可访问的模型')
    const result = await gateway.save(props.kind, data[props.kind])
    if (props.kind === 'settings') resetAIStatus()
    secret.value = result.key || ''
    emit('saved')
    if (!secret.value) emit('close')
  } catch (e) { error.value = e instanceof Error ? e.message : '保存失败' }
  finally { busy.value = false }
}
</script>

<template>
  <AdminModal :busy="busy" :title="secret ? '密钥已生成' : names[kind]" @close="emit('close')" @submit="save">
    <template v-if="secret">
      <p class="hint">完整密钥只显示一次，关闭前请妥善保存。</p>
      <CopyCode title="设备密钥" :text="secret" secret />
    </template>
    <template v-else-if="kind === 'providers'">
      <div v-if="!id" class="choices">
        <button v-for="item in presets" :key="item[0]" type="button" class="button button--sm"
          :aria-pressed="p.name === item[0]" @click="preset(item)">{{ item[0] }}</button>
      </div>
      <div class="form-row">
        <label class="field">名称<input v-model.trim="p.name" required maxlength="64" class="input" /></label>
        <div class="field">协议<SelectField v-model="p.provider_type" aria-label="协议" :options="protocols" /></div>
      </div>
      <label class="field">服务根地址
        <input v-model.trim="p.base_url" class="input" type="url" required maxlength="512" placeholder="https://api.openai.com/v1" />
        <span class="field__hint">仅使用可信地址。容器内的 127.0.0.1 指向容器自身。</span>
      </label>
      <label class="field">API Key
        <input v-model.trim="p.api_key" type="password" maxlength="1024" class="input" autocomplete="new-password" :disabled="p.clear_key"
          :placeholder="p.has_key ? '留空保留已加密的密钥' : '免认证的本地服务可留空'" />
      </label>
      <label v-if="p.has_key && p.provider_type === 'openai_compat'"><input v-model="p.clear_key" type="checkbox" /> 清除上游密钥</label>
      <div class="form-row">
        <label class="field">超时（秒）<input v-model.number="p.timeout_sec" required type="number" min="5" max="600" class="input" /></label>
        <label class="field">备注<input v-model.trim="p.notes" class="input" maxlength="500" /></label>
      </div>
      <label><input v-model="p.enabled" type="checkbox" /> 启用上游服务</label>
    </template>
    <template v-else-if="kind === 'routes'">
      <div class="field">上游服务
        <SelectField v-model="r.provider_id" aria-label="上游服务" :options="data.providers.map(i => ({ label: i.name, value: i.id }))" />
      </div>
      <div class="form-row">
        <label class="field">对外别名<input v-model.trim="r.alias" class="input" placeholder="例如 writer" required maxlength="80" /></label>
        <label class="field">上游模型 ID<input v-model.trim="r.upstream_model" class="input" placeholder="例如 deepseek-chat" required maxlength="160" /></label>
      </div>
      <label class="field">系统提示词<textarea v-model="r.system_prompt" class="input" rows="4" maxlength="8000" placeholder="可选，放在每轮对话的开头" /></label>
      <div class="form-row">
        <label class="field">默认输出上限<input v-model.number="r.default_max_tokens" class="input" type="number" min="1" max="200000" placeholder="跟随上游" /></label>
        <label class="field">默认温度<input v-model.number="r.default_temperature" class="input" type="number" min="0" max="2" step="0.01" placeholder="跟随上游" /></label>
      </div>
      <div class="choices">
        <label><input v-model="r.enabled" type="checkbox" /> 启用路由</label>
        <label><input v-model="r.is_default" type="checkbox" :disabled="!r.enabled" /> 设为默认模型</label>
      </div>
    </template>
    <template v-else-if="kind === 'keys'">
      <label class="field">设备名称<input v-model.trim="k.name" class="input" required maxlength="80" placeholder="例如 工作电脑" /></label>
      <label class="field">每分钟请求次数<input v-model.number="k.rate_limit_rpm" class="input" type="number" min="0" max="10000" required />
        <span class="field__hint">设为 0 取消此密钥的频率限制。</span>
      </label>
      <label><input v-model="restricted" type="checkbox" /> 仅授权指定模型</label>
      <div v-if="restricted" class="choices">
        <label v-for="route in data.routes" :key="route.id"><input v-model="k.route_ids" type="checkbox" :value="route.id" /> {{ route.alias }}</label>
      </div>
      <p v-else class="hint">可以使用全部已启用的模型，包括以后新增的模型。</p>
      <label><input v-model="k.enabled" type="checkbox" /> 启用密钥</label>
    </template>
    <template v-else>
      <label class="field">网关名称<input v-model.trim="settings.name" class="input" maxlength="80" required /></label>
      <label><input v-model="settings.assistant" type="checkbox" /> 站内 AI 助手使用默认路由</label>
      <p class="hint">启用后，待办解析、笔记和文章助手会把输入发送到默认模型。关闭后恢复运维中心的 AI 设置。</p>
    </template>
    <p v-if="error" class="hint hint--error" role="alert">{{ error }}</p>
    <template v-if="!secret" #actions>
      <button class="button button--primary" :disabled="busy">
        <KeyRound v-if="kind === 'keys' && !id" :size="16" /><Save v-else :size="16" />
        {{ busy ? '保存中…' : kind === 'keys' && !id ? '生成密钥' : '保存' }}
      </button>
    </template>
  </AdminModal>
</template>

<style scoped>
.choices { display:flex; flex-wrap:wrap; align-items:center; gap:.45rem .7rem }
.choices button[aria-pressed=true] { color:var(--color-accent); border-color:currentColor }
label:not(.field) { display:flex; align-items:center; gap:.5rem; min-height:2.75rem; overflow-wrap:anywhere }
</style>
