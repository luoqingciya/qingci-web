<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Globe2, KeyRound, Network, Route, ShieldCheck } from '@lucide/vue'
import AdminTabBar from '../../components/AdminTabBar.vue'
import ContentPage from '../../components/ContentPage.vue'
import PageHeader from '../../components/PageHeader.vue'
import PageState from '../../components/PageState.vue'
import RedirectRules from '../../components/RedirectRules.vue'
import '../../components/certs/shared.css'
import AcmeAccounts from '../../components/certs/AcmeAccounts.vue'
import CertificateEditor from '../../components/certs/CertificateEditor.vue'
import CertificateList from '../../components/certs/CertificateList.vue'
import DnsAccounts from '../../components/certs/DnsAccounts.vue'
import PemUpload from '../../components/certs/PemUpload.vue'
import ProxyRules from '../../components/certs/ProxyRules.vue'
import RuntimeSettings from '../../components/certs/RuntimeSettings.vue'
import { useCertificateData } from '../../components/certs/useCertificateData'
import { setPageMeta } from '../../composables/usePageMeta'
import { moveTabFocus } from '../../utils/tabKeys'

const { overview, runtime, rules, loading, refreshing, error, refresh, load, loadProxyRules } = useCertificateData()
const tabs = computed(() => [
  { id: 'certs', icon: ShieldCheck, label: '证书列表', short: '证书', count: overview.value?.certificates.length },
  { id: 'dns', icon: Globe2, label: 'DNS 账户', short: 'DNS', count: overview.value?.dns_accounts.length },
  { id: 'acme', icon: KeyRound, label: 'ACME 账户', short: 'ACME', count: overview.value?.acme_accounts.length },
  { id: 'proxy', icon: Network, label: '反向代理规则', short: '反代', count: overview.value ? rules.value.length : undefined },
  { id: 'redirects', icon: Route, label: '重定向规则', short: '重定向' },
])
const route = useRoute()
const router = useRouter()
const domain = computed(() => String(route.query.domain ?? ''))
const activeTab = computed({
  get: () => tabs.value.find(tab => tab.id === route.query.tab)?.id ?? 'certs',
  set: (tab: string) => { void router.replace({ query: { tab } }) },
})
const editor = ref<InstanceType<typeof CertificateEditor>>()
const upload = ref<InstanceType<typeof PemUpload>>()
const isRedirects = computed(() => activeTab.value === 'redirects')
const redirectPanel = ref<InstanceType<typeof RedirectRules>>()

// 重定向由网关独立管理，直接访问时无需等待证书服务。
watch(isRedirects, (active) => {
  setPageMeta({ title: active ? '重定向规则' : '域名证书与 DNS 账户' })
  if (!active && !overview.value && !loading.value) refresh()
}, { immediate: true })
</script>

<template>
  <ContentPage area="admin">
    <PageHeader :title="isRedirects ? '重定向规则' : '域名证书'">
      <div v-if="isRedirects" class="header-actions">
        <button class="button button--sm" type="button" :disabled="redirectPanel?.busy" @click="redirectPanel?.load()">
          {{ redirectPanel?.loading ? '刷新中…' : '刷新' }}
        </button>
        <button class="button button--sm button--primary" type="button" :disabled="redirectPanel?.busy || !!redirectPanel?.error" @click="redirectPanel?.open()">
          新增重定向
        </button>
      </div>
      <div v-else class="header-actions">
        <button class="button button--sm" type="button" :disabled="refreshing" @click="refresh">
          {{ refreshing ? '刷新中…' : '刷新' }}
        </button>
        <button class="button button--sm" type="button" @click="upload?.open()">上传 PEM</button>
        <button class="button button--primary button--sm" type="button" @click="editor?.open()">申请新证书</button>
      </div>
    </PageHeader>
    <p v-if="domain">{{ domain }} · <RouterLink class="link" :to="{ query:{ tab:activeTab } }">清除域名筛选</RouterLink></p>

    <PageState v-if="!isRedirects && loading && !overview" kind="loading" title="正在加载证书与账户" />
    <PageState
      v-else-if="!isRedirects && error && !overview"
      kind="error"
      title="加载失败"
      :description="error"
      action-label="重试"
      @action="refresh"
    />

    <template v-else-if="isRedirects || overview">
      <!-- 顶部统计与部署目录 -->
      <section v-if="!isRedirects && overview" class="card summary-strip">
        <div class="stat-mini">
          <span class="stat-mini__val">{{ overview.summary.total }}</span>
          <span class="stat-mini__label">证书总数</span>
        </div>
        <div class="stat-mini">
          <span class="stat-mini__val is-ok">{{ overview.summary.active }}</span>
          <span class="stat-mini__label">有效中</span>
        </div>
        <div class="stat-mini">
          <span class="stat-mini__val" :class="{ 'is-warn': overview.summary.expiring_soon }">{{ overview.summary.expiring_soon }}</span>
          <span class="stat-mini__label">即将到期</span>
        </div>
        <div class="stat-mini">
          <span class="stat-mini__val" :class="{ 'is-danger': overview.summary.expired + overview.summary.failed }">{{ overview.summary.expired + overview.summary.failed }}</span>
          <span class="stat-mini__label">过期 / 失败</span>
        </div>
      </section>

      <RuntimeSettings v-if="overview && runtime" v-show="!isRedirects" :overview="overview" v-model="runtime" />

      <AdminTabBar class="cert-tabs form-tabs--compact" role="tablist" @keydown="moveTabFocus" aria-label="证书管理分组">
        <button
          v-for="tab in tabs" :key="tab.id" class="form-tab" type="button" role="tab"
          :aria-selected="activeTab === tab.id" :tabindex="activeTab === tab.id ? 0 : -1"
          @click="activeTab = tab.id"
        >
          <component :is="tab.icon" aria-hidden="true" />
          <span class="full-label">{{ tab.label }} <small v-if="tab.count != null">{{ tab.count }}</small></span>
          <span class="short-label">{{ tab.short }}</span>
        </button>
      </AdminTabBar>

      <template v-if="overview">
        <CertificateList :active="activeTab === 'certs'" :certificates="overview.certificates" :domain="domain"
          :reload="load" @edit="(cert, convert) => editor?.open(cert, convert)" />
        <DnsAccounts :active="activeTab === 'dns'" :overview="overview" :reload="load" />
        <AcmeAccounts :active="activeTab === 'acme'" :overview="overview" :reload="load" />
        <ProxyRules :active="activeTab === 'proxy'" :rules="rules" :domain="domain" :reload="loadProxyRules" />
      </template>
      <RedirectRules v-if="isRedirects" ref="redirectPanel" :domain="domain" />
    </template>

    <CertificateEditor ref="editor" :overview="overview" @saved="load" />
    <PemUpload ref="upload" @saved="load" />
  </ContentPage>
</template>

<style scoped>
.header-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.65rem;
}
.summary-strip {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap:0; overflow-wrap:anywhere;
  margin-bottom: var(--space-5);
}
.stat-mini {
  padding: var(--space-3) var(--space-4);
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 0.25rem;
}
.stat-mini__val {
  font-size: 1.55rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.stat-mini__label {
  font-size: var(--text-xs);
  color: var(--color-text-dim);
}
.is-ok { color: var(--color-ok); }
.is-warn { color: var(--color-warn); }
.is-danger { color: var(--color-danger); }

.cert-tabs small { font-size:var(--text-xs); margin-left:.2rem; color:var(--color-text-muted); }
@media(min-width:40.01rem) {
  .stat-mini + .stat-mini { border-left:1px solid var(--color-border-soft); }
}
@media(min-width:44.01rem) and (max-width:75rem) {
  .cert-tabs .form-tab { padding-inline:.6rem; }
  .cert-tabs .form-tab svg { display:none; }
}
@media (max-width: 40rem) {
  .summary-strip { grid-template-columns:repeat(2,minmax(0,1fr)); }
  .stat-mini { flex-direction: row-reverse; align-items: center; justify-content: space-between; }
  .stat-mini__val { font-size: 1.25rem; }
}
</style>
