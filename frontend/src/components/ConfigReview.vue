<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { moduleLabels } from './settings/moduleLabels'

const labels: Record<string,string> = {
  ...moduleLabels,
  site_name:'站点名称', tagline:'站点简介', favicon:'站点图标', footer_text:'页脚', about_content:'关于页',
  home_widgets:'首页挂件', hero_images:'首页图片', social_links:'社交链接', icp:'ICP备案', police:'公安备案', theme:'主题',
  modules:'功能模块', home_mode:'首页模式', enabled:'是否启用', domain:'域名', name:'名称', visibility:'可见性', require_auth:'登录保护',
  index_file:'首页文件', mount_mode:'挂载模式', upstream_url:'上游地址', url:'服务地址', websocket:'WebSocket',
  spa_fallback:'SPA 回退', autoindex:'目录浏览', cache_assets:'静态资源缓存', remark:'备注', category:'分类',
  description:'描述', icon:'图标', sort_order:'排序', open_in_new_tab:'在新标签页打开', health_check_url:'探测地址',
  health_check_path:'探测路径', client_max_body_mb:'上传上限（MB）', ai_api_key:'AI 密钥', clear_ai_api_key:'清除 AI 密钥',
  webhook_secret:'Webhook 密钥', webhook_url:'Webhook 地址', smtp_password:'SMTP 密码', smtp_host:'SMTP 主机',
  smtp_enabled:'启用邮件', notify_email:'接收邮箱', alert_ssl_expiring_days:'证书到期提醒天数',
  ai_enabled:'启用 AI', ai_model:'AI 模型', ai_timeout:'请求超时', upload_max_size_mb:'上传上限（MB）',
  image_quality:'图片质量', disk_threshold_pct:'磁盘阈值', memory_threshold_pct:'内存阈值',
}
const modal = ref<HTMLDialogElement>()
const rows = ref<{ name:string; before:string; after:string }[]>([])
let resolve: ((result:boolean) => void) | undefined
function display(val: unknown): string {
  if (val === '' || val == null) return '（空）'
  if (typeof val === 'boolean') return val ? '是' : '否'
  return typeof val === 'object' ? JSON.stringify(val, null, 2) : String(val)
}
function review(before: Record<string,unknown>, after: Record<string,unknown>) {
  if (!modal.value || resolve) return Promise.resolve(false)
  rows.value = Object.keys(after).filter(k => JSON.stringify(before[k]) !== JSON.stringify(after[k])).map(k => {
    const masked = /password|secret|^ai_api_key$|webhook_url|ai_base_url/i.test(k)
      || (/url|path/i.test(k) && [before[k],after[k]].some(v => /[?@#]/.test(String(v))))
    return { name: labels[k] ?? k, before: masked ? '已隐藏' : display(before[k]), after: masked ? (after[k] ? '将更新（已隐藏）' : '将清空') : display(after[k]) }
  })
  if (!rows.value.length) return Promise.resolve(true)
  modal.value.showModal()
  return new Promise<boolean>(done => { resolve = done })
}
function finish(result: boolean) {
  resolve?.(result)
  resolve = undefined
  modal.value?.close()
  rows.value = []
}
onBeforeUnmount(() => finish(false))
defineExpose({ review })
</script>
<template>
  <dialog ref="modal" class="admin-modal" aria-label="核对配置变更" @cancel.prevent="finish(false)">
    <strong>核对配置变更 · {{ rows.length }} 项</strong>
    <div class="compare"><span>当前值</span><span>保存后</span></div>
    <article v-for="row in rows" :key="row.name">
      <strong>{{ row.name }}</strong>
      <div class="compare"><pre>{{ row.before }}</pre><pre>{{ row.after }}</pre></div>
    </article>
    <footer>
      <button class="button" @click="finish(false)">继续编辑</button>
      <button class="button button--primary" @click="finish(true)">确认保存</button>
    </footer>
  </dialog>
</template>
<style scoped>
dialog { width:min(46rem,94vw); }
article { font-size:var(--text-sm); }
.compare { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:.6rem; margin:.65rem 0; font-size:var(--text-sm); }
pre { margin:0; max-height:14rem; white-space:pre-wrap; overflow-wrap:anywhere; overflow:auto; padding:.75rem; background:var(--color-input); }
pre:last-child { color:var(--color-accent); }
footer { display:flex; justify-content:flex-end; gap:.6rem; margin-top:1rem; }
</style>
