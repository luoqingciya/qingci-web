<script setup lang="ts">
import { computed, ref } from 'vue'
import { ArrowRight, Clock3, FileText, IdCard, MonitorCheck, Search, ShieldCheck, UserRound } from '@lucide/vue'
import AdminHorizon from '../../components/AdminHorizon.vue'
import type { TakeInfo } from '../../api/types'

const props = defineProps<{ info: TakeInfo; busy: boolean; submitted: boolean; error: string | null }>()
const emit = defineEmits<{ begin: []; lookup: []; clearError: [] }>()
const name = defineModel<string>('name', { required: true })
const studentNo = defineModel<string>('studentNo', { required: true })
const consent = defineModel<boolean>('consent', { required: true })
const onlyResults = computed(() => props.info.ended || props.submitted)
const lookup = ref(onlyResults.value)
const ready = computed(() => !props.busy && name.value.trim() && studentNo.value.trim() && (lookup.value || consent.value))

function switchMode() {
  lookup.value = !lookup.value
  emit('clearError')
}
function submit() {
  if (!ready.value) return
  if (lookup.value) emit('lookup')
  else emit('begin')
}
</script>

<template>
  <section class="entry" :class="{ lookup }">
    <header>
      <AdminHorizon/>
      <div class="entry-heading">
        <p class="caption"><FileText :size="16"/>{{ submitted ? '答卷已提交' : info.ended ? '考试已结束' : '正式考试' }}</p>
        <h1>{{ info.title }}</h1>
        <p class="facts">{{ info.question_count }} 题<span>·</span>{{ info.total_score }} 分
          <span>·</span><Clock3 :size="15"/>{{ info.duration_min ? info.duration_min + ' 分钟' : '不限时' }}
        </p>
      </div>
    </header>
    <div class="body">
      <section v-if="!lookup" class="consent" aria-labelledby="policy">
        <h2 id="policy"><ShieldCheck :size="20"/>知情同意</h2>
        <h3>屏幕共享与抓拍</h3>
        <p>点击「开始答题」后会立即请求共享权限。你可以选择屏幕、窗口或标签页。授权后将随机截屏用于监考。</p>
        <p>拒绝共享仍可答题，系统会记录为异常。截图只用于本场监考，考后按保留策略自动删除。</p>
        <h3>考试环境记录</h3>
        <p>系统会记录切换页面、窗口失焦等行为，并采集 IP 地址、浏览器和操作系统信息。</p>
      </section>
      <form @submit.prevent="submit" @input="emit('clearError')">
        <div class="form-heading">
          <h2><IdCard :size="20"/>{{ lookup ? '查询成绩' : '考生信息' }}</h2>
          <button v-if="!onlyResults" type="button" class="switch" :disabled="busy" @click="switchMode">
            <MonitorCheck :size="16"/>{{ lookup ? '返回考试入口' : '查询成绩' }}
          </button>
        </div>
        <p>{{ lookup ? '使用本场考试登记的姓名和学号查看成绩与评语。' : '请填写与考试名单一致的姓名和学号。' }}</p>
        <label class="field">姓名
          <span><UserRound :size="17"/><input v-model="name" class="input" type="text" maxlength="64"
            required autocomplete="name" :disabled="busy" placeholder="请输入姓名"/></span>
        </label>
        <label class="field">学号
          <span><IdCard :size="17"/><input v-model="studentNo" class="input" type="text" maxlength="64"
            required :disabled="busy" placeholder="请输入学号"/></span>
        </label>
        <label v-if="!lookup" class="confirm">
          <input v-model="consent" type="checkbox" required :disabled="busy"/>
          <span>我已阅读并同意本场考试的监考条款</span>
        </label>
        <p v-if="error" class="error" role="alert">{{ error }}</p>
        <button type="submit" class="button button--primary" :disabled="!ready">
          <template v-if="lookup"><Search :size="17"/>{{ busy ? '查询中…' : '查询成绩' }}</template>
          <template v-else>{{ busy ? '校验中…' : '开始答题' }}<ArrowRight :size="18"/></template>
        </button>
      </form>
    </div>
  </section>
</template>

<style scoped>
.entry {
  --pad:clamp(1.45rem,3.3vw,2.4rem);
  max-width:57rem;
  margin:clamp(.2rem,4vh,3rem) auto;
  border:1px solid var(--color-border);
  border-radius:var(--radius-xl);
  box-shadow:var(--shadow-canvas);
  background:var(--color-canvas);
  overflow:hidden;
}
header {
  position:relative;
  isolation:isolate;
  padding:1.85rem var(--pad);
  border-bottom:1px solid var(--color-border);
  background:linear-gradient(115deg,var(--color-surface-strong),var(--color-surface));
}
.horizon { position:absolute; bottom:0; right:0; width:62%; z-index:-1; }
.entry-heading { max-width:68%; }
p, h1, h2, h3 { margin:0; }
h1 { font-size:clamp(1.3rem,2.3vw,1.75rem); margin:.45rem 0; line-height:1.4; overflow-wrap:anywhere; }
p, .confirm, .switch { font-size:var(--text-sm); color:var(--color-text-muted); }
.caption, .facts, h2, .confirm, .switch { display:flex; align-items:center; gap:.5rem; }
.caption, .switch, h2 svg { color:var(--color-accent); }
.facts { flex-wrap:wrap; gap:.35rem; }
.facts span { margin-inline:.2rem; }
.body { display:grid; grid-template-columns:1.06fr 1fr; }
form, .consent { min-width:0; padding:1.75rem var(--pad) 1.2rem; }
.consent { background:var(--color-surface); border-right:1px solid var(--color-border); }
h2 { font-size:1.12rem; }
h3 { font-size:var(--text-base); margin-top:1.2rem; font-weight:550; }
.body p { margin-top:.36rem; font-size:.86rem; line-height:1.85; }
.field { display:block; margin-top:.95rem; font-size:var(--text-sm); }
.field span { position:relative; display:block; margin-top:.32rem; }
.field svg { position:absolute; top:50%; transform:translateY(-50%); left:.87rem; color:var(--color-text-muted); }
.field input { width:100%; padding:.62rem .7rem .62rem 2.5rem; min-height:46px; }
.confirm { margin:.65rem 0 0; min-height:44px; cursor:pointer; }
.confirm input { flex:none; width:1.04rem; height:1.04rem; margin:0; accent-color:var(--color-accent); }
.button,.switch { min-height:46px; width:100%; justify-content:center; }
.button { margin:.75rem 0 .35rem; font-size:var(--text-base); }
.form-heading { display:flex; align-items:center; flex-wrap:wrap; justify-content:space-between; margin:-.4rem 0; }
.switch { width:auto; padding:0; background:none; border:0; cursor:pointer; }
.switch:hover { text-decoration:underline; text-underline-offset:.26rem; }
.error { color:var(--color-danger); }
.lookup { max-width:33rem; }
.lookup .body { display:block; }
.lookup .button { margin-top:1.35rem; }
@media(max-width:46rem){
  .entry { --pad:1.1rem; margin:0 auto; max-width:34rem; }
  header, form, .consent { padding-block:1.05rem; }
  .body { display:block; }
  .consent { border:0; border-bottom:1px solid var(--color-border); }
  .body p { font-size:var(--text-sm); line-height:1.65; }
  .entry-heading p { gap:.3rem; }
  h3 { margin-top:.65rem; font-size:.87rem; }
  .entry-heading { max-width:85%; }
  .horizon { width:70%; right:-7%; opacity:.7; }
  .field input { font-size:1rem; }
}
</style>
