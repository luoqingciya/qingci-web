/**
 * 浏览器端冒烟测试（认证全链路 + 分享边界固化 + 考试、监考与统计分析闭环）。
 *
 * 通过 CDP 给无头 Chrome 装一个虚拟认证器（virtual authenticator），真实走完：
 *   创建账号 → 注册 Passkey → 绑定 TOTP → 拿到 8 组恢复码
 *   → 安全设置列出设备 → 登出 → Passkey 断言登录 → TOTP 第二因子 → 进入后台
 *   → 发动态编辑器的 500 字边界提示 → 发布动态 → 前台时间线可见
 *   → 仪表盘（后台首页重定向）→ 新建待办 → Ctrl+K 快速笔记
 *   → 创建刷题 → 导入题目 → 开放 → 进入刷题页作答并即时判定
 *   → 建考试（mode=2）→ 名单 → 题目 → 开放 → 考生进入（知情同意）
 *   → 监考状态条与屏幕共享降级 → 切屏/失焦上报 → 作答提交 → 后台监控面板核对
 *   → 统计分析页（分数段与知识点图表）→ 单人成绩报告（知识点雷达）→ 报告入口
 *   → 导出中心（xlsx 真下载、csv 带 BOM）→ 报告 PDF 下载 → 彻底删除（标题确认）
 *
 * 验证的是浏览器侧的真实代码路径：usePasskey.ts 的 base64url ↔ ArrayBuffer 转换、
 * navigator.credentials.create/get 的参数形状、回传后端的响应结构、
 * 「超过 500 字提示改为博客」这条只在前端生效的规划书约束（9.5）、
 * useProctor.ts 的 sendBeacon 上报链路与 ua-parser-js 环境解析、
 * ECharts 图表在真实数据下能否渲染出 canvas，
 * 以及导出文件的真实字节特征（xlsx 的 PK 头、CSV 的 UTF-8 BOM、PDF 的 %PDF-）——
 * 这些都无法用后端单测覆盖。
 *
 * 推荐从仓库根目录运行 bash scripts/check.sh e2e，自动创建和清理测试环境。
 * 单独执行此文件的前置条件：
 *   1. 后端已在 127.0.0.1:8001 运行，前端 dev server 已在 localhost:5173 运行；
 *   2. **数据库 users 表为空**（脚本走的是首次初始化流程）；
 *   3. 环境变量 CHROME 指向 Chrome 可执行文件。
 *
 * 用法：
 *   CHROME=/path/to/chrome node tests/e2e/smoke.mjs
 *
 * 注意：必须用 localhost 访问。RP_ID / RP_ORIGIN 配置为 localhost，
 * 用 127.0.0.1 访问时 rp.id 与 origin 不匹配，navigator.credentials 会抛 SecurityError。
 */
import { spawn } from 'node:child_process'
import { checkAI } from './ai.mjs'
import { createHmac } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const CHROME = process.env.CHROME
// 必须用 localhost：RP_ID / RP_ORIGIN 配置为 localhost，
// 用 127.0.0.1 访问时 rp.id 与 origin 不匹配，navigator.credentials 会抛 SecurityError。
const APP = 'http://localhost:5173'

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

// 端到端测试用的账号密码。满足后端强度规则（≥10 位、非弱口令、与用户名不同）。
const PASSWORD = 'e2etest-password-2026'
const NEW_PASSWORD = 'e2etest-renamed-2026'

// ---------- 后台页面截图（视觉验证用） ----------
/**
 * 后台页面在登录态下才能打开，公共页面的截图脚本（`_smoke/visual_check.mjs`）
 * 覆盖不到。这里复用已经建立的会话，把后台各页截下来交给
 * `截图分析工具` 做同一套像素与计算样式判据。
 *
 * 之所以放在 E2E 末尾而不是另写脚本：另写就得重造一遍虚拟认证器与
 * Passkey 注册流程，成本远高于在这里多跑几秒。
 *
 * 输出目录按**脚本自身位置**推导到仓库根，而不是用相对路径——
 * 这个脚本的调用方习惯 `cd frontend` 再执行，相对路径会落到
 * `frontend/_smoke/` 去（踩过：截图与分析脚本读的目录对不上，
 * 分析结果里后台页面全部消失）。
 */
const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const SHOT_DIR = process.env.E2E_SHOT_DIR || join(REPO_ROOT, '_smoke', 'visual')
const ADMIN_SHOTS = [
  { name: 'admin-dashboard', path: '/admin/dashboard' },
  { name: 'admin-analytics', path: '/admin/analytics', width:1440 },
  { name: 'admin-posts', path: '/admin/posts' },
  { name: 'admin-shares', path: '/admin/shares' },
  { name: 'admin-todos', path: '/admin/todos' },
  { name: 'admin-notes', path: '/admin/notes' },
  { name: 'admin-exams', path: '/admin/exams' },
  { name: 'admin-git-backup', path: '/admin/git-backup' },
  { name: 'admin-settings', path: '/admin/settings', width: 1440 },
  { name: 'admin-footer', path: '/admin/settings?tab=footer', width: 1440 },
  { name: 'admin-footer-mobile', path: '/admin/settings?tab=footer', width: 375 },
  { name: 'admin-maintenance', path: '/admin/maintenance', width: 1440 },
  { name: 'admin-ops-jobs', path: '/admin/ops?tab=jobs', width: 1440 },
  { name: 'admin-ai-gateway', path: '/admin/ai-gateway', width: 1440 },
  { name: 'admin-ai-gateway-mobile', path: '/admin/ai-gateway', width: 375 },
  { name: 'admin-performance', path: '/admin/ops?tab=performance', width: 1440 },
  { name: 'admin-performance-mobile', path: '/admin/ops?tab=performance', width: 375 },
  { name: 'admin-ops-mobile', path: '/admin/ops?tab=jobs', width: 375 },
  { name: 'admin-links', path: '/admin/links', width:1440 },
  { name: 'admin-links-mobile', path: '/admin/links', width:375 },
  { name: 'admin-sharing-mobile', path: '/admin/links?tab=sharing', width:375 },
  { name: 'admin-linkstats-mobile', path: '/admin/links?tab=stats', width:375 },
  { name: 'admin-tools-cron', path: '/admin/tools?tab=cron', width: 1440 },
  { name: 'admin-server', path: '/admin/server', width: 1440 },
  { name: 'admin-backup', path: '/admin/backup', width: 1440 },
  { name: 'admin-shell', path: '/admin/shell', width: 1440 },
  { name: 'admin-shell-mobile', path: '/admin/shell', width: 375 },
  { name: 'admin-certs', path: '/admin/certs', width: 1440 },
  { name: 'admin-certs-mobile', path: '/admin/certs', width: 375 },
  { name: 'admin-sites', path: '/admin/sites', width: 1440 },
  { name: 'admin-security', path: '/admin/security' },
]

/** 与 `_smoke/visual_check.mjs` 的 PROBE 保持同形，便于同一个分析脚本消费。 */
const SHOT_PROBE = `(() => {
  const pick = (el, props) => {
    if (!el) return null;
    const cs = getComputedStyle(el);
    /* getPropertyValue 只认 kebab-case，camelCase 会静默返回空串 */
    return Object.fromEntries(props.map((p) => [p, cs.getPropertyValue(p)]));
  };
  const bg = document.querySelector('.app-bg');
  const header = document.querySelector('.site-header');
  const nav = document.querySelector('.admin-nav');
  const BASE_SELECTORS = [
    '.button:not(.button--primary)',
    '.button--primary',
    '.chip',
    '.badge',
    '.card',
    '.panel',
    '.input',
    '.alert',
  ];
  const BASE_PROPS = [
    'border-radius',
    'background-color',
    'background-image',
    'box-shadow',
    'backdrop-filter',
    'color',
    'padding',
    'font-size',
    'cursor',
  ];
  const base = {};
  for (const sel of BASE_SELECTORS) {
    const els = document.querySelectorAll(sel);
    base[sel] = { count: els.length, first: els.length ? pick(els[0], BASE_PROPS) : null };
  }
  /* 次要文字的真实可读性：整页中位数会被大块浅色区域带偏，改为记位置局部测。 */
  const MUTED_SELECTORS = ['.hint', '.field__label', '.item__meta', '.site-header__link', '.admin-nav__link', '.sub'];
  const mutedSamples = [];
  for (const sel of MUTED_SELECTORS) {
    for (const el of document.querySelectorAll(sel)) {
      const r = el.getBoundingClientRect();
      if (r.width < 12 || r.height < 6) continue;
      if (r.top < 0 || r.bottom > window.innerHeight) continue;
      mutedSamples.push({
        sel,
        color: getComputedStyle(el).color,
        rect: { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) },
      });
      if (mutedSamples.length >= 8) break;
    }
    if (mutedSamples.length >= 8) break;
  }
  return {
    hasBackgroundLayer: !!bg,
    backgroundImage: bg ? getComputedStyle(bg).backgroundImage.slice(0, 80) : null,
    header: pick(header, ['position', 'top', 'border-radius', 'backdrop-filter', 'background-color']),
    adminNav: pick(nav, ['position', 'top', 'border-radius', 'backdrop-filter', 'background-color']),
    body: pick(document.body, ['color', 'background-color', 'font-family']),
    link: pick(document.querySelector('.admin-nav__link'), ['color']),
    rootAccent: getComputedStyle(document.documentElement).getPropertyValue('--color-accent').trim(),
    /* 后台**不应**出现前台导航：后台已有自己的 AdminNav，两条导航并存是回归
       （前台五项 + 后台八项堆在一起既冗余又抢焦点）。同时 --shell-header-h
       已随「后台不显示前台导航」一并移除，不应再被写入。
       —— 这里同时记录公开页的 site-header 是否存在，供分析脚本按页区分。 */
    hasSiteHeader: !!document.querySelector('.site-header'),
    /* 原子控件（SelectField / DateTimeField）的**根元素**是定位容器，不应带边框——
       视觉由内部的 trigger 承担。调用方若透传带 border 的 class（如 .composer__field、
       .field__input），会与 trigger 的边框叠成「同心双框」，看起来像两个输入框。 */
    controlRootBorders: (() => {
      const out = {};
      for (const sel of ['.select', '.dt']) {
        const el = document.querySelector(sel);
        if (el) out[sel] = getComputedStyle(el).borderTopWidth;
      }
      return out;
    })(),
    base,
    mutedSamples,
    text: document.body.innerText.replace(/\\s+/g, ' ').slice(0, 120),
  };
})()`

// ---------- TOTP（用于绑定验证器） ----------
function base32Decode(input) {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  let bits = ''
  for (const ch of input.toUpperCase().replace(/=+$/, '')) {
    const index = alphabet.indexOf(ch)
    if (index < 0) continue
    bits += index.toString(2).padStart(5, '0')
  }
  const bytes = []
  for (let i = 0; i + 8 <= bits.length; i += 8) {
    bytes.push(parseInt(bits.slice(i, i + 8), 2))
  }
  return Buffer.from(bytes)
}

// 同一测试账号连续登录时，等下一个真实时间窗口，避免重复提交已使用的动态码。
let lastTotpWindow = -1
async function freshTotpCode(secret) {
  while (Math.floor(Date.now() / 30000) <= lastTotpWindow) {
    await sleep(30000 - Date.now() % 30000 + 100)
  }
  lastTotpWindow = Math.floor(Date.now() / 30000)
  return totpCode(secret)
}

function totpCode(secret) {
  const counter = Math.floor(Date.now() / 1000 / 30)
  const buf = Buffer.alloc(8)
  buf.writeUInt32BE(Math.floor(counter / 2 ** 32), 0)
  buf.writeUInt32BE(counter % 2 ** 32, 4)
  const hmac = createHmac('sha1', base32Decode(secret)).update(buf).digest()
  const offset = hmac[hmac.length - 1] & 0x0f
  const code =
    (((hmac[offset] & 0x7f) << 24) |
      (hmac[offset + 1] << 16) |
      (hmac[offset + 2] << 8) |
      hmac[offset + 3]) %
    1_000_000
  return String(code).padStart(6, '0')
}

// ---------- CDP ----------
let ws
let nextId = 1
const pending = new Map()

function send(method, params = {}, sessionId) {
  const id = nextId++
  const payload = { id, method, params }
  if (sessionId) payload.sessionId = sessionId
  ws.send(JSON.stringify(payload))
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject })
    setTimeout(() => {
      if (pending.has(id)) {
        pending.delete(id)
        reject(new Error(`CDP 超时: ${method}`))
      }
    }, 20000).unref()
  })
}

async function evaluate(sessionId, expression) {
  const result = await send(
    'Runtime.evaluate',
    { expression, returnByValue: true, awaitPromise: true },
    sessionId,
  )
  if (result.exceptionDetails) {
    throw new Error(`页面内异常: ${JSON.stringify(result.exceptionDetails)}`)
  }
  return result.result?.value
}

/** 用暂停的本机任务核对两个入口读取的是同一次手动运行。 */
async function checkHttpJob(sessionId) {
  const api = '/api/v1/platform/cron'
  const id = await evaluate(sessionId, `fetch('${api}', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({name: '端到端健康检查', enabled: false, notify_on_failure: false,
      url: 'http://127.0.0.1:8001/api/v1/health/db'})
  }).then(r => r.json()).then(v => v.data?.id)`)
  if (!Number.isInteger(id)) throw new Error('未创建测试 HTTP 任务')
  try {
    await send('Page.navigate', { url: APP + '/admin/tools?tab=cron' }, sessionId)
    const row = "[...document.querySelectorAll('tbody tr')].find(r => r.innerText.includes('端到端健康检查'))"
    await waitFor(sessionId, `${row}?.innerText.includes('尚未执行') && ${row}.querySelector('button:enabled')`, '新建 HTTP 任务')
    await evaluate(sessionId, `${row}.querySelector('button').click()`)
    await waitFor(sessionId, `${row}?.innerText.includes('执行成功 (200)')`, '手动执行 HTTP 任务')
    await evaluate(sessionId, `${row}.querySelectorAll('button')[1].click()`)
    await waitFor(sessionId, "document.querySelector('dialog[open] .log-list')?.innerText.includes('手动 · HTTP 200')", '实用工具执行日志')
    await send('Page.navigate', { url: APP + '/admin/ops?tab=jobs' }, sessionId)
    const item = "[...document.querySelectorAll('.overview article')].find(a => a.innerText.includes('端到端健康检查'))"
    await waitFor(sessionId, `${item}?.innerText.includes('执行成功')`, '运维中心同步执行结果')
    await evaluate(sessionId, `${item}.querySelector('button[aria-expanded]').click()`)
    await waitFor(sessionId, `${item}?.querySelector('.history-row')?.innerText.includes('HTTP 200')`, '运维中心执行日志')
    console.log('HTTP 任务手动执行和两处记录核对通过')
  } finally {
    await evaluate(sessionId, `fetch('${api}/${id}', {method: 'DELETE'})`)
  }
}

/** 轮询等待页面满足条件。 */
async function waitFor(sessionId, expression, label, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    if (await evaluate(sessionId, `!!document.body && (${expression})`)) return
    await sleep(200)
  }
  const text = await evaluate(sessionId, 'document.body.innerText.slice(0, 400)')
  throw new Error(`等待「${label}」超时，当前页面：${text}`)
}

/** 检查表格自身的滚动区，页面宽度正常时，表格内部仍可能被截断。 */
async function checkExamTables(sessionId, page) {
  try {
    for (const width of [320, 375]) {
      await send('Emulation.setDeviceMetricsOverride', { width, height: 812, deviceScaleFactor: 1, mobile: false }, sessionId)
      await waitFor(sessionId, `(() => {
        const tables = [...document.querySelectorAll('.table-wrap')]
        if (!tables.length || tables.some(el => el.scrollWidth > el.clientWidth + 1)) return false
        const row = document.querySelector('.monitor-row')
        if (!row) return true
        const range = document.createRange()
        range.selectNodeContents(row.querySelector('.student-no'))
        const action = row.querySelector('[aria-expanded]').getBoundingClientRect()
        return range.getClientRects().length === 1 && action.width > 0 && action.right <= innerWidth
      })()`, `${page} ${width}px 表格无需横滑，监控学号与详情按钮完整显示`)
    }
  } finally {
    await send('Emulation.clearDeviceMetricsOverride', {}, sessionId)
  }
}

/** 验证原生对话框的错误可见性和表单状态，不保存运维设置或发起签发。 */
async function checkAdminForms(sessionId) {
  const openDialog = async (path, action) => {
    await send('Page.navigate', { url: APP + '/admin/' + path }, sessionId)
    await waitFor(sessionId, clickProbe(action), action)
    await evaluate(sessionId, clickByText(action))
    await waitFor(sessionId, "!!document.querySelector('dialog[open]')", action + '弹窗')
  }
  await openDialog('certs', '上传 PEM')
  await evaluate(sessionId, `(() => {
    const input = document.querySelector('dialog[open] input[type=file]')
    const files = new DataTransfer()
    files.items.add(new File(['invalid'], 'invalid.pem'))
    input.files = files.files
    input.dispatchEvent(new Event('change', { bubbles: true }))
  })()`)
  await waitFor(sessionId, `(() => {
    const error = document.querySelector('dialog[open] .toast--error')
    if (!error) return false
    const rect = error.getBoundingClientRect()
    return error.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2))
  })()`, 'PEM 格式错误提示未被弹窗遮挡')

  await openDialog('sites', '新建静态站点')
  const slug = "document.querySelector('dialog[open] input[placeholder=docs]')"
  await evaluate(sessionId, setInput('docs', 'bad slug'))
  if (!await evaluate(sessionId, slug + '.validity.patternMismatch')) throw new Error('未阻止非法标识')
  await evaluate(sessionId, setInput('docs', 'valid-1'))
  if (!await evaluate(sessionId, slug + '.checkValidity()')) throw new Error('合法标识被拒绝')
  await evaluate(sessionId, clickSelector('dialog[open] [aria-label=访问模式]'))
  await evaluate(sessionId, "[...document.querySelectorAll('[role=option]')].find(o => o.textContent.includes('仅独立域名')).click()")
  const submit = "document.querySelector('dialog[open] [type=submit]')"
  await waitFor(sessionId, `document.querySelector('#site-domain-hint') && ${submit}.disabled`, '仅独立域名禁止空值')
  await evaluate(sessionId, setInput('docs.example.com', 'docs.example.test'))
  await waitFor(sessionId, '!' + submit + '.disabled', '填写域名后可以提交')

  await send('Page.navigate', { url: APP + '/admin/ops?tab=protection' }, sessionId)
  const rule = '.protection input[type=number]'
  const field = `document.querySelector('${rule}')`
  await waitFor(sessionId, '!!' + field, '登录防护规则')
  const draft = await evaluate(sessionId, field + ".value === '37' ? '38' : '37'")
  await evaluate(sessionId, setInputBySelector(rule, draft))
  await evaluate(sessionId, clickSelector('[role=tab][aria-label=操作审计]'))
  await waitFor(sessionId, '!' + field, '离开登录防护')
  await evaluate(sessionId, clickSelector('[role=tab][aria-label=登录保护]'))
  await waitFor(sessionId, `${field}?.value === '${draft}' && !!document.querySelector('.protection footer .button--primary:enabled')`, '登录防护保留未保存的草稿')
  await checkRequestProtection(sessionId)
  await send('Page.navigate', { url: APP + '/admin/ops?tab=jobs' }, sessionId)
  await waitFor(sessionId, "document.querySelectorAll('.release-panel dd').length >= 3 && document.querySelectorAll('.overview article .row').length >= 5", '部署信息和运维任务')
  await evaluate(sessionId, clickSelector('.overview article button[aria-expanded]'))
  await waitFor(sessionId, "!!document.querySelector('.overview article .history')", '展开任务记录')
  await checkHttpJob(sessionId)
  await send('Page.navigate', { url: APP + '/admin/backup' }, sessionId)
  await waitFor(sessionId, clickProbe('本机快照'), '备份记录切换')
  await evaluate(sessionId, clickByText('本机快照'))
  await waitFor(sessionId, "!!document.querySelector('.activity .summary')", '查看本机快照')
  if (process.env.QINGCI_OPS_STATUS_FILE) {
    await waitFor(sessionId, "document.querySelector('.activity')?.textContent.includes('test0001')", '读取宿主机快照清单')
  }
  await evaluate(sessionId, clickByText('恢复记录'))
  await waitFor(sessionId, "document.querySelector('.activity')?.textContent.includes('WebDAV 恢复')", '查看恢复记录')
  if (process.env.QINGCI_OPS_STATUS_FILE) {
    await waitFor(sessionId, "document.querySelector('.activity')?.textContent.includes('恢复演练')", '显示隔离演练结果')
  }
  console.log('部署版本、任务记录、备份状态与演练结果通过')
  console.log('证书弹窗提示、站点表单校验与运维草稿：OK')

  // Exercise the actual tab/mount lifecycle without entering credentials or connecting to SSH.
  await send('Page.navigate', { url: APP + '/admin/shell' }, sessionId)
  const active = '.tab-list [role=tab][aria-selected=true]'
  await waitFor(sessionId, "document.querySelectorAll('.terminal-mount').length === 1 && !!document.querySelector('.tab-add')", '终端初始化')
  await evaluate(sessionId, clickSelector('.tab-add'))
  await waitFor(sessionId, `document.querySelectorAll('.terminal-mount').length === 2 &&
    document.querySelector('${active}')?.textContent.includes('终端 2') &&
    document.querySelector('.connect-card')?.offsetWidth > 0`, '新增标签并打开连接配置')
  await evaluate(sessionId, clickSelector('[aria-label=关闭配置]'))
  await evaluate(sessionId, clickSelector(active + ' .tab-item__close'))
  await waitFor(sessionId, `document.querySelectorAll('.terminal-mount').length === 1 &&
    document.querySelector('${active}')?.textContent.includes('终端 1')`, '关闭标签并恢复前一个终端')
  console.log('终端标签、连接配置与关闭通过')
}

async function checkRequestProtection(sessionId) {
  await evaluate(sessionId, clickSelector('[role=tab][aria-label=访问防护]'))
  const inputs = '.access-guard input[type=number]'
  const button = '.access-guard footer .button--primary'
  await waitFor(sessionId, `document.querySelectorAll('${inputs}').length === 6`, '读取访问防护规则')
  const save = async () => {
    await waitFor(sessionId, `document.querySelector('${button}:enabled')`, '允许保存防护规则')
    await evaluate(sessionId, clickSelector(button))
    await waitFor(sessionId, `document.querySelector('${button}:disabled') &&
      document.querySelector('${inputs}:enabled')`, '应用防护规则')
  }
  for (const [index, value] of [[0, 10], [1, 5], [4, 3]]) {
    await evaluate(sessionId, `(() => {
      const el = document.querySelectorAll('${inputs}')[${index}]
      el.value = '${value}'
      el.dispatchEvent(new Event('input', { bubbles: true }))
    })()`)
  }
  await save()
  const statuses = await evaluate(sessionId, `Promise.all(Array.from({ length: 8 }, async (_, i) => {
    const response = await fetch('/api/v1/home/about?page=' + i)
    return [response.status, Number(response.headers.get('Retry-After'))]
  }))`)
  if (statuses.filter(([code]) => code === 200).length !== 5 ||
      statuses.filter(([code, wait]) => code === 429 && wait > 0).length !== 3) {
    throw new Error('公开内容突发限流未按规则生效')
  }
  await evaluate(sessionId, clickSelector('.access-guard header button'))
  await waitFor(sessionId, "document.querySelector('.access-guard article button')", '显示临时受限地址')
  await evaluate(sessionId, clickSelector('.access-guard article button'))
  await waitFor(sessionId, clickProbe('确认解除'), '确认解除限制')
  await evaluate(sessionId, clickByText('确认解除'))
  await waitFor(sessionId, "!document.querySelector('.access-guard article')", '手动解除内容访问限制')
  if (await evaluate(sessionId, "fetch('/api/v1/home/about').then(r => r.status)") !== 200) {
    throw new Error('手动解除后仍无法访问')
  }
  await evaluate(sessionId, clickSelector('.access-guard footer button[type=button]'))
  await save()
  console.log('访问防护规则、429 等待时间、自动限制与手动解除：OK')
}

async function checkLinks(sessionId, post) {
  const run = expr => evaluate(sessionId, expr)
  const visit = path => send('Page.navigate', {url:APP + path}, sessionId)
  const wait = (expr, label) => waitFor(sessionId, expr, label)
  const route = async (path, sel) => {
    await visit(path)
    await wait("location.pathname === '/admin/links' && document.querySelector(" + JSON.stringify(sel) + ")", '链接中心 ' + path)
  }
  await route('/admin/tools?tab=links', '.tool-form')
  await run(setInputBySelector('.tool-form input[type=url]', APP + '/about'))
  await run(setInputBySelector('.tool-form input[placeholder=留空自动生成]', 'hello'))
  await run(setInputBySelector('.tool-form input[type=number]', '1'))
  await run(clickSelector('#shortlink-expiry'))
  await wait("document.querySelector('.dt__quick-btn--confirm')", '到期时间选择器')
  await run(clickByText('一周后'))
  await run(clickSelector('.dt__quick-btn--confirm'))
  await wait("document.querySelector('#shortlink-expiry .dt__value')", '确认到期时间')
  await run(clickByText('创建短链'))
  await wait("document.querySelector('.tool-link')?.innerText.includes('/go/hello')", '新建短链')
  for (const [agent, expected] of [['WeChatShare', 204], ['MicroMessenger/8.0', 302], ['QQ/9', 404]]) {
    const redirect = await fetch(APP + '/go/hello', { redirect:'manual', headers:{'User-Agent':agent} })
    if (redirect.status !== expected) throw new Error('短链预览与计数失败 ' + agent + ' ' + redirect.status)
  }
  await route('/admin/certs?tab=redirects', '.actions .button--primary')
  await route('/admin/links?tab=stats', '.chart')
  await wait("document.querySelector('.columns')?.innerText.includes('/go/hello') && document.querySelector('.alert')", '短链失效提示')
  await route('/admin/links?tab=sharing', '.sample img')
  await run(setInputBySelector('fieldset input[placeholder*=title]', '{title} · 清辞测试'))
  await run(clickByText('保存设置'))
  await wait("document.body.innerText.includes('分享卡片已更新')", '保存分享模板')
  const configured = await (await fetch(APP + '/blog/' + post.slug, {headers:{'User-Agent':'WeChatShare'}})).text()
  if (!configured.includes('端到端搜索测试 · 清辞测试')) throw new Error('模板保存后未刷新分享卡片')
  await route('/admin/links?tab=check', 'section progress, section [role=status]')
  await run(clickByText('开始检查'))
  await wait("document.body.innerText.includes('检查完成') && document.body.innerText.includes('test-missing-page')", '文章失效链接')
  const old = '/blog/' + post.slug
  const changed = await run("fetch('/api/v1/blog/admin/posts/" + post.id + "', {method:'PATCH',headers:{'Content-Type':'application/json'},body:JSON.stringify({slug:'updated-search-post'})}).then(r=>r.ok)")
  if (!changed) throw new Error('文章改址失败')
  await route('/admin/links?tab=history', 'article .share-link')
  for (const agent of ['MicroMessenger/8.0', 'QQ/9.0', 'WeChatShare']) {
    const moved = await fetch(APP + old, {redirect:'manual', headers:{'User-Agent':agent}})
    if (moved.status !== 301 || moved.headers.get('location') !== APP + '/blog/updated-search-post') throw new Error('旧地址跳转异常 ' + agent + ' ' + moved.status)
  }
  await visit(old + '#heading-0')
  await wait("location.pathname === '/blog/updated-search-post' && location.hash === '#heading-0' && document.getElementById('heading-0')", '文章旧地址与章节')
  console.log('链接中心、旧入口、失效引用和文章改址通过')
}

async function checkEngagement(sessionId, post) {
  const run = expression => evaluate(sessionId, expression)
  const go = path => send('Page.navigate', { url: APP + path }, sessionId)
  const wait = (expression, label) => waitFor(sessionId, expression, label)
  const mobile = async (name, selector) => {
    await send('Emulation.setDeviceMetricsOverride', { width:375, height:812, deviceScaleFactor:1, mobile:true }, sessionId)
    try {
      await run(`document.querySelector('${selector}').scrollIntoView({block:'center',behavior:'instant'})`)
      await sleep(400)
      if (await run('document.documentElement.scrollWidth > innerWidth')) throw new Error(name + ' 手机页面横向溢出')
      if (process.env.E2E_SHOT_DIR) {
        mkdirSync(SHOT_DIR, { recursive: true })
        const shot = await send('Page.captureScreenshot', { format:'png', captureBeyondViewport:false }, sessionId)
        writeFileSync(join(SHOT_DIR, name + '-mobile.png'), Buffer.from(shot.data, 'base64'))
      }
    } finally { await send('Emulation.clearDeviceMetricsOverride', {}, sessionId) }
  }
  const submit = body => run(`fetch('/api/v1/blog/comments', {
    credentials:'omit', method:'POST', headers:{'Content-Type':'application/json'},
    body:JSON.stringify({post_id:${post.id}, nickname:'测试读者', email:'reader@example.org', body:${JSON.stringify(body)}})
  }).then(r => r.status)`)
  const checkList = async count => {
    const response = await run(`fetch('/api/v1/blog/posts/${post.id}/comments', {credentials:'omit'}).then(r => r.json())`)
    const list = response.data
    if (list?.total !== count || list.items.length !== count || list.items.some(item =>
      Object.keys(item).sort().join(',') !== 'body,created_at,id,nickname' || item.body !== '这是一条测试留言')) {
      throw new Error('公开留言显示或隐私校验失败')
    }
  }
  for (const path of ['/', '/about', '/portal', '/cube', '/blog/', '/blog/archive', '/blog/archive/2025', '/share/']) {
    const response = await fetch(APP + path, { headers: { 'User-Agent': 'Discordbot' } })
    const html = await response.text()
    if (!response.ok || !html.includes('property="og:url" content="' + APP + path + '"') ||
        !html.includes('property="og:image"')) throw new Error('公开页面预览异常 ' + path)
  }
  const article = '/blog/' + encodeURIComponent(post.slug)
  const preview = await fetch(APP + article + '?utm_source=test', { headers: { 'User-Agent': 'TelegramBot' } })
  const card = await preview.text()
  if (preview.status !== 200 || !card.includes('property="og:title" content="端到端搜索测试"') ||
      !card.includes('name="twitter:image"') || !card.includes('content="' + APP + article + '"') ||
      card.includes('utm_source') || card.includes('http-equiv="refresh"')) throw new Error('文章直接链接预览异常')
  await go(article + '?utm_source=test#top')
  await wait("document.querySelector('.comments .empty')", '文章留言')
  await wait("document.querySelector('.markdown a[data-external]') && document.querySelector('.markdown a:not([data-external])')", '文章内外链标记')
  await run(clickSelector('.reader button[aria-haspopup=dialog]'))
  const modal = 'dialog[open][aria-label=分享此页]'
  await wait(`document.querySelector('${modal} img')?.naturalWidth > 0`, '预览图加载')
  const clean = await run(`document.querySelector('${modal} textarea').value`)
  if (clean !== APP + article || clean !== await run("document.querySelector('link[rel=canonical]').href")) {
    throw new Error('分享地址与正式文章链接不一致')
  }
  await mobile('article-preview', modal)
  for (const [index, label] of [[2, '二维码'], [3, '海报']]) {
    await run(clickSelector(modal + ' .switch button:nth-child(' + index + ')'))
    await wait("document.querySelector('dialog[open] .generated')?.naturalWidth > 0 && document.querySelector('dialog[open] [download]')?.href.startsWith('data:image/png')", label)
    await mobile(index === 2 ? 'qr' : 'poster', modal)
  }
  await run(clickSelector(modal + ' .switch button:first-child'))
  await run(clickSelector(modal + ' .formats button:nth-child(2)'))
  await wait("document.querySelector('dialog[open] textarea').value.startsWith('[端到端搜索测试](')", '复制 Markdown')
  await run(clickSelector(modal + ' .formats button:nth-child(3)'))
  await wait("document.querySelector('dialog[open] textarea').value.startsWith('端到端搜索测试\\nhttp')", '复制标题和网址')
  await run(clickSelector(modal + ' .formats button:first-child'))
  await run(`Object.defineProperty(navigator, 'clipboard', { configurable:true, value:undefined })`)
  await run(clickSelector(modal + ' .button--primary'))
  await wait(`document.querySelector('${modal} [role=status]') && document.activeElement.selectionEnd === ${clean.length}`, '手动复制回退')
  await run('delete navigator.clipboard')
  await run(clickSelector(modal + ' [aria-label=关闭分享]'))
  await wait(`!document.querySelector('${modal}')`, '关闭分享弹窗')
  await run(clickSelector('.footer button[aria-haspopup=dialog]'))
  await wait(`document.querySelector('${modal} textarea')?.value === ${JSON.stringify(clean)}`, '页脚与文章分享地址一致')
  await run(clickSelector(modal + ' [aria-label=关闭分享]'))
  await run(clickSelector('.section-share'))
  await wait("document.querySelector('dialog[open] textarea')?.value.endsWith('#heading-0')", '章节链接')
  await run(clickSelector(modal + ' [aria-label=关闭分享]'))
  console.log('文章预览、规范网址、分享格式、章节、二维码与海报通过')
  for (const path of ['blog/admin/comments?status=0', 'blog/admin/comment-filter', 'analytics/summary?days=7', 'links/admin/history', 'links/admin/stats', 'links/admin/sharing']) {
    const status = await run(`fetch('/api/v1/${path}', {credentials:'omit'}).then(r => r.status)`)
    if (status !== 401) throw new Error('匿名访问管理接口的状态异常 ' + path + ' ' + status)
  }
  await mobile('article-comments', '.comments')
  await run(setInputBySelector('.comments [autocomplete=nickname]', '测试读者'))
  await run(setInputBySelector('.comments [type=email]', 'reader@example.org'))
  await run(setTextarea('.comments textarea', '这是一条测试留言'))
  await run(clickSelector('.comments form button'))
  await wait("document.querySelector('.comments .receipt')", '提交后等待审核')
  if (await submit('这是一条测试留言') !== 200) throw new Error('重复提交回执异常')
  await checkList(0)
  await go('/admin/comments')
  await wait("document.querySelector('.review details')?.textContent.includes('reader@example.org') && document.querySelector('.review a')", '审核队列')
  await mobile('admin-comments', '.review')
  await run(clickSelector('details.rules summary'))
  await wait("document.querySelector('.rules textarea:enabled')", '加载过滤词')
  await run(setTextarea('.rules textarea', '推销\n推 销'))
  await run(clickSelector('.rules form button'))
  await wait("document.querySelector('.rules summary').innerText.includes('1 个过滤词')", '过滤词去重')
  if (await submit('请联系我推 销') !== 400) throw new Error('自定义过滤词未生效')
  await run(clickSelector('.review .button--primary'))
  await wait("document.body.innerText.includes('暂无待审核')", '通过留言')
  await checkList(1)
  await run(clickByText('已通过'))
  await wait("document.querySelector('.review .buttons')?.innerText.includes('撤下')", '已通过队列')
  await run(clickByText('撤下'))
  await wait("document.body.innerText.includes('暂无已通过')", '撤下留言')
  await checkList(0)
  await run(clickByText('已拒绝'))
  await wait("document.querySelector('.review [aria-label=删除留言]')", '已拒绝队列')
  await run(clickSelector('.review [aria-label=删除留言]'))
  await wait("document.querySelector('.dialog__actions')", '确认删除留言')
  await run(clickByText('永久删除'))
  await wait("document.body.innerText.includes('暂无已拒绝')", '删除已拒绝留言')
  await go('/admin/analytics')
  await wait("document.querySelector('.trend canvas') && document.querySelector('.rankings ol')?.innerText.includes('端到端搜索测试')", '浏览统计图和热门文章')
  await mobile('admin-analytics', '.trend')
  await run(clickByText('30 天'))
  await wait("document.querySelectorAll('.trend tbody tr').length === 30", '切换统计周期')
  console.log('文章留言、匿名权限、人工审核、撤下、邮箱隐私及浏览统计：OK')
}

async function checkSettingsNavigation(sessionId) {
  const recent = await evaluate(sessionId, `(async () => {
    const { data } = await (await fetch('/api/v1/auth/me')).json()
    const key = 'qingci:admin:' + data.id + ':recent'
    localStorage.setItem(key, '["/posts"]')
    return key
  })()`)
  await send('Page.navigate', { url: APP + '/admin/settings?tab=compliance' }, sessionId)
  await waitFor(sessionId, `document.querySelector('#settings-tab-footer[aria-selected=true]') &&
    document.querySelector('[aria-label="收藏站点设置"]') &&
    !document.querySelector('.admin-nav').textContent.includes('最近访问') &&
    !localStorage.getItem(${JSON.stringify(recent)}) &&
    ['页脚文案','社交链接','ICP 备案','公安'].every(t => document.querySelector('#settings-panel').innerText.includes(t)) &&
    !document.querySelector('.maint-stats')`, '旧备案链接进入页脚，保留收藏并清理旧记录')

  try {
    for (const width of [320, 375]) {
      await send('Emulation.setDeviceMetricsOverride', { width, height: 812, deviceScaleFactor: 1, mobile: false }, sessionId)
      await waitFor(sessionId, `document.documentElement.scrollWidth <= innerWidth &&
        document.querySelectorAll('.settings-tabs button').length === 6 &&
        [...document.querySelectorAll('.settings-tabs button')].every(el =>
          el.getBoundingClientRect().right <= innerWidth && el.offsetHeight >= 44)`, width + 'px 设置分组可见且无横向溢出')
    }
  } finally {
    await send('Emulation.clearDeviceMetricsOverride', {}, sessionId)
  }
  const police = '[aria-label="显示公安备案"]'
  await evaluate(sessionId, clickSelector(police))
  await waitFor(sessionId, "document.querySelector('.beian-body [aria-label=备案图标地址]')", '展开备案图标设置')
  await evaluate(sessionId, clickSelector(police))
  await waitFor(sessionId, "!document.querySelector('.beian-body') && !document.querySelector('.tab-dot')", '还原备案开关并收起')
  const footer = '#settings-panel input[placeholder*="©"]'
  await evaluate(sessionId, setInputBySelector(footer, '页脚草稿'))
  await evaluate(sessionId, clickSelector('#settings-tab-about'))
  await waitFor(sessionId, `location.search === '?tab=about' && document.querySelector('.about-editor').offsetWidth &&
    document.querySelector('#settings-tab-footer .tab-dot') && document.querySelectorAll('.tab-dot').length === 1`, '切换到关于页后保留页脚改动提示')
  const search = async (term, path) => {
    await evaluate(sessionId, clickSelector('button[aria-label=全局搜索]'))
    await evaluate(sessionId, setInputBySelector('[aria-label=搜索功能和内容]', term))
    const link = 'dialog[open] a.shortcut[href="/admin/' + path + '"]'
    await waitFor(sessionId, `document.querySelector(${JSON.stringify(link)})`, '搜索功能 ' + term)
    await evaluate(sessionId, clickSelector(link))
  }
  await search('社交链接', 'settings?tab=footer')
  await waitFor(sessionId, `location.search === '?tab=footer' && document.querySelector('${footer}').value === '页脚草稿'`, '搜索切换分组后草稿仍在')
  await send('Network.enable', {}, sessionId)
  try {
    await send('Network.setBlockedURLs', { urls: ['*/api/v1/ws/maintenance*'] }, sessionId)
    await search('数据库', 'maintenance')
    await waitFor(sessionId, clickProbe('放弃并离开'), '离开设置页前确认')
    await evaluate(sessionId, clickByText('放弃并离开'))
    await waitFor(sessionId, "document.body.innerText.includes('数据库状态加载失败') && document.body.innerText.includes('全文搜索')", '数据库状态失败时仍展示搜索维护')
  } finally {
    await send('Network.setBlockedURLs', { urls: [] }, sessionId)
    await send('Network.disable', {}, sessionId)
  }
  await evaluate(sessionId, clickByText('重试'))
  await waitFor(sessionId, `document.querySelector('.maint-stats') && document.body.innerText.includes('全文搜索') &&
    !localStorage.getItem(${JSON.stringify(recent)})`, '独立维护页和导航不再记录最近访问')
  console.log('设置分组、跨栏草稿、导航搜索和系统维护通过')
}

async function checkPerformance(sessionId) {
  await send('Page.navigate', { url: APP + '/admin/ops?tab=performance' }, sessionId)
  await waitFor(sessionId, "document.querySelector('.performance')?.innerText.includes('缓冲池命中率')", '运维性能面板')
  await send('Emulation.setDeviceMetricsOverride', { width: 375, height: 812, deviceScaleFactor: 1, mobile: true }, sessionId)
  const layout = await evaluate(sessionId, `(() => {
    const chart = document.querySelector('.performance .bars')
    chart.focus()
    chart.dispatchEvent(new KeyboardEvent('keydown', {key:'Home'}))
    return document.documentElement.scrollWidth <= innerWidth
  })()`)
  await send('Emulation.clearDeviceMetricsOverride', {}, sessionId)
  if (!layout) throw Error('性能面板超出视口')
  await waitFor(sessionId, "document.querySelector('.performance .bars')?.getAttribute('aria-valuenow') === '1'", '键盘选择最早一分钟')
  const result = await evaluate(sessionId, `(async () => {
    const api = '/api/v1/'
    const emit = data => fetch(api+'analytics/vitals', {method:'POST',credentials:'omit',referrerPolicy:'no-referrer',
      headers:{'Content-Type':'application/json'},body:JSON.stringify(data)})
    const invalid = await emit({metric:'cls',value:12,url:'unwanted'})
    const valid = await emit({metric:'cls',value:12})
    const links = await (await fetch(api+'platform/shortlinks?page=1&page_size=3')).json()
    const {data:s} = await (await fetch(api+'ops/performance')).json()
    return { rejected: !invalid.ok, accepted: valid.status===204 && s.cls.n>0,
      paged: Array.isArray(links.data.items) && links.data.page_size===3,
      history: s.series.length===60, db: Number.isInteger(s.database?.unindexed),
      cache: s.cache.hits+s.cache.misses>0, pool: s.pool.max>0 }
  })()`)
  if (!Object.values(result).every(Boolean)) throw Error('运维性能面板校验失败 ' + JSON.stringify(result))
  console.log('性能监控、匿名采样、数据库诊断和短链分页通过')
}

// 模块读取失败时禁止提交默认值，恢复网络后原地重试。
async function checkSettingsFailure(sessionId) {
  await send('Network.enable', {}, sessionId)
  try {
    await send('Network.setBlockedURLs', { urls: ['*/api/v1/platform/modules*'] }, sessionId)
    await send('Page.navigate', { url: APP + '/admin/settings?tab=modules' }, sessionId)
    await waitFor(sessionId, `document.body.innerText.includes('设置加载失败') &&
      document.querySelector('.settings-head button[aria-keyshortcuts]')?.disabled &&
      !document.querySelector('.mod-card')`, '无法读取模块时禁止覆盖原配置')
  } finally {
    await send('Network.setBlockedURLs', { urls: [] }, sessionId)
    await send('Network.disable', {}, sessionId)
  }
  await evaluate(sessionId, clickByText('重试'))
  await waitFor(sessionId, "document.querySelector('.mod-card input[aria-label=启用博客文章]')", '重试获取模块配置')

  // 同时修改两组设置，模拟其中一个接口失败。重试时阻断之前已成功的接口。
  const tagline = '.brand-fields input[maxlength="255"]'
  const toggle = '.mod-card input[aria-label=启用博客文章]'
  const original = await evaluate(sessionId, `document.querySelector('${tagline}').value`)
  const save = async () => {
    await evaluate(sessionId, clickByText('保存设置'))
    await waitFor(sessionId, "document.querySelector('dialog[open][aria-label=核对配置变更]')", '核对修改')
    await evaluate(sessionId, clickByText('确认保存'))
  }
  const saved = "document.querySelector('.settings-head [role=status]')?.innerText.includes('全部已保存')"
  await evaluate(sessionId, setInputBySelector(tagline, original + '改'))
  await waitFor(sessionId, "document.querySelector('.settings-head [role=status]')?.innerText.includes('未保存')", '识别修改')
  await evaluate(sessionId, setInputBySelector(tagline, original))
  await waitFor(sessionId, saved, '恢复原值自动移除改动')
  await evaluate(sessionId, setInputBySelector(tagline, original === 'test' ? 'test2' : 'test'))
  await evaluate(sessionId, clickSelector(toggle))
  await send('Network.enable', {}, sessionId)
  try {
    await send('Network.setBlockedURLs', { urls: ['*/api/v1/platform/modules*'] }, sessionId)
    await save()
    await waitFor(sessionId, `document.querySelector('.settings-head .is-err') &&
      document.querySelector('[role=tab][aria-label=基础与品牌]') &&
      document.querySelector('[role=tab][aria-label^=平台模块] .tab-dot')`, '只保留失败的模块改动')
    await send('Network.setBlockedURLs', { urls: ['*/api/v1/home/config*'] }, sessionId)
    await save()
    await waitFor(sessionId, saved, '重试仅提交尚未保存的模块')
    const changed = await evaluate(sessionId, "fetch('/api/v1/home/bootstrap').then(r=>r.json()).then(r=>r.data.config.tagline)")
    if (changed !== (original === 'test' ? 'test2' : 'test')) throw Error('启动配置仍使用修改前的内容')
  } finally {
    await send('Network.setBlockedURLs', { urls: [] }, sessionId)
    await send('Network.disable', {}, sessionId)
  }
  await evaluate(sessionId, setInputBySelector(tagline, original))
  await evaluate(sessionId, clickSelector(toggle))
  await save()
  await waitFor(sessionId, saved, '恢复测试前的站点设置')
  const current = await evaluate(sessionId, "fetch('/api/v1/home/bootstrap').then(r=>r.json()).then(r=>r.data.config.tagline)")
  if ((current ?? '') !== original) throw Error('启动配置没有在设置保存后更新')
  console.log('站点设置加载失败、部分保存与重试：OK')
}

/** 实际读取合成后的像素，单测 CSS 变量或检查图片请求无法发现 body 遮挡。 */
async function checkBackground(sessionId) {
  const settings = async () => {
    await send('Page.navigate', { url: APP + '/admin/settings?tab=appearance' }, sessionId)
    await waitFor(sessionId, "document.querySelector('.bg-actions input[type=file]')", '背景设置')
  }
  const save = async () => {
    await evaluate(sessionId, clickByText('保存设置'))
    await waitFor(sessionId, clickProbe('确认保存'), '核对背景配置')
    await evaluate(sessionId, clickByText('确认保存'))
    await waitFor(sessionId, "document.body.innerText.includes('设置已保存并生效')", '保存背景')
  }
  const toggle = "document.querySelector('[aria-label=固定背景图]').click()"
  await settings()
  await evaluate(sessionId, `(async () => {
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = 128
    const ctx = canvas.getContext('2d')
    ctx.fillStyle = '#ff0000'
    ctx.fillRect(0, 0, 128, 128)
    const file = await new Promise(resolve => canvas.toBlob(resolve))
    const transfer = new DataTransfer()
    transfer.items.add(new File([file], 'background.png', { type: 'image/png' }))
    const input = document.querySelector('.bg-actions input[type=file]')
    input.files = transfer.files
    input.dispatchEvent(new Event('change', { bubbles: true }))
  })()`)
  await waitFor(sessionId, "document.querySelector('.bg-stage .app-bg__image')", '背景预览')
  await save()

  // Reuse the actual upload, so this checks image conversion, listing and authenticated preview.
  const background = await evaluate(sessionId,
    "(async () => (await (await fetch('/api/v1/home/config')).json()).data.theme.background_image)()",
  )
  if (!background?.startsWith('/uploads/')) throw new Error('找不到刚上传的背景图')
  const parts = background.slice('/uploads/'.length).split('/')
  const filename = parts.pop()
  await send('Page.navigate', { url: APP + '/admin/files' }, sessionId)
  for (const part of parts) {
    const directory = `[...document.querySelectorAll('.filename')].find(b => b.title === ${JSON.stringify(part)})`
    await waitFor(sessionId, '!!' + directory, '文件夹 ' + part)
    await evaluate(sessionId, directory + '.click()')
  }
  const file = `[...document.querySelectorAll('.filename')].find(b => b.title === ${JSON.stringify(filename)})`
  await waitFor(sessionId, '!!' + file, '文件浏览显示上传的背景图')
  await evaluate(sessionId, file + '.click()')
  await waitFor(sessionId,
    "document.querySelector('dialog[open] img')?.naturalWidth > 0 && !!document.querySelector('dialog[open] a[download]')",
    '图片预览与下载入口',
  )
  await evaluate(sessionId, clickSelector('[aria-label=关闭预览]'))
  await waitFor(sessionId, "!document.querySelector('dialog[open]')", '关闭文件预览')
  console.log('文件浏览、进入子目录、图片预览与下载入口：OK')

  await send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true }, sessionId)
  const variant = '/api/v1/home/background/' + filename
  const loaded = "performance.getEntriesByType('resource').map(r => new URL(r.name).pathname)"
  try {
    await send('Page.navigate', { url: APP + '/exam/wrongbook' }, sessionId)
    await waitFor(sessionId, "document.querySelector('.wrongbook .workspace')", '错题本显示筛选与列表')
    if (await evaluate(sessionId, loaded + ".some(path => path.startsWith('/api/v1/home/background/') || path.startsWith('/uploads/site/'))")) {
      throw Error('考试页面不应下载全局背景')
    }
    await send('Page.navigate', { url: APP + '/' }, sessionId)
    await waitFor(sessionId, "document.querySelector('#app > .app-bg .app-bg__image') && " +
      loaded + '.includes(' + JSON.stringify(variant) + ')', '窄屏优先显示派生图')
    if (await evaluate(sessionId, loaded + '.includes(' + JSON.stringify(background) + ')')) {
      throw Error('窄屏不应重复下载原图')
    }
    console.log('移动端错题本、背景按需加载和图片转换通过')
  } finally {
    await send('Emulation.clearDeviceMetricsOverride', {}, sessionId)
  }

  for (const fixed of [true, false]) {
    await send('Page.navigate', { url: APP + '/' }, sessionId)
    await waitFor(sessionId, "document.querySelector('.hero') && document.querySelector('#app > .app-bg .app-bg__image')", '前台背景')
    const { data } = await send('Page.captureScreenshot', {
      format: 'png', clip: { x: 8, y: 150, width: 2, height: 2, scale: 1 },
    }, sessionId)
    const visible = await evaluate(sessionId, `(async () => {
      const img = new Image()
      img.src = 'data:image/png;base64,${data}'
      await img.decode()
      const ctx = document.createElement('canvas').getContext('2d')
      ctx.drawImage(img, 0, 0)
      const [r, g, b] = ctx.getImageData(0, 0, 1, 1).data
      return r > 80 && r > g + 60 && r > b + 60
    })()`)
    if (!visible) throw new Error('自定义背景被遮挡')
    await evaluate(sessionId, `document.querySelector('#app').style.minHeight = '200vh'
      window.scrollTo({ top: 120, behavior: 'instant' })`)
    await waitFor(sessionId, `window.scrollY === 120 &&
      document.querySelector('.app-bg').getBoundingClientRect().top === ${fixed ? 0 : -120}`, '背景随页面滚动设置')
    await settings()
    await evaluate(sessionId, toggle)
    if (!fixed) await evaluate(sessionId, clickByText('清除背景图'))
    await save()
  }
  await send('Page.navigate', { url: APP + '/' }, sessionId)
  await waitFor(sessionId, "document.querySelector('.app-bg--plain') && document.querySelector('.hero .night') && !document.querySelector('.app-bg__veil')", '清除后恢复默认夜景')
}

function clickByText(text) {
  return `(() => {
    const el = [...document.querySelectorAll('button')]
      .find((b) => b.textContent.includes(${JSON.stringify(text)}));
    if (!el) return false;
    el.click();
    return true;
  })()`
}

/**
 * 点击内容区里的主按钮（`.section .button--primary`）。
 *
 * 登录页的提交按钮文案是「登录」，而标签栏里还有一个「密码登录」——
 * 按文本匹配会**先命中标签**，把页面切回自己、看起来像「点了没反应」。
 * 按结构定位才可靠。
 */
const CLICK_SECTION_PRIMARY = `(() => {
  const el = document.querySelector('.section .button--primary');
  if (!el || el.disabled) return false;
  el.click();
  return true;
})()`

function setInput(placeholder, value) {
  return `(() => {
    const el = document.querySelector('input[placeholder=' + ${JSON.stringify(
      JSON.stringify(placeholder),
    )} + ']');
    if (!el) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, ${JSON.stringify(value)});
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  })()`
}

function setFirstTextInput(value) {
  return `(() => {
    const el = document.querySelector('input[type="text"]');
    if (!el) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, ${JSON.stringify(value)});
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  })()`
}

function setTextarea(selector, value) {
  return `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
    setter.call(el, ${JSON.stringify(value)});
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  })()`
}

function clickSelector(selector) {
  return `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return false;
    el.click();
    return true;
  })()`
}

/** 按选择器写入 input 的值（占位符不固定时用）。 */
function setInputBySelector(selector, value) {
  return `(() => {
    const el = document.querySelector(${JSON.stringify(selector)});
    if (!el) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, ${JSON.stringify(value)});
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  })()`
}

/**
 * 写入第 n 个 `input[type=password]` 的值。
 *
 * 初始化页与安全设置页都有多个密码框（密码 / 确认密码 / 当前密码），
 * 它们的占位符不固定（含动态的长度提示），因此按下标定位。
 */
function setPasswordInput(index, value) {
  return `(() => {
    const el = document.querySelectorAll('input[type=password]')[${index}];
    if (!el) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(el, ${JSON.stringify(value)});
    el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  })()`
}

async function main() {
  // 每次运行使用全新的浏览器 profile，避免残留 Cookie 影响「未登录」前置条件
  const profileDir = mkdtempSync(join(tmpdir(), 'qingci-e2e-'))
  const chrome = spawn(
    CHROME,
    [
      '--headless',
      '--disable-gpu',
      ...(process.getuid?.() === 0 ? ['--no-sandbox'] : []),
      '--remote-debugging-port=0',
      `--user-data-dir=${profileDir}`,
      'about:blank',
    ],
    { stdio: 'ignore' },
  )

  try {
    // 只连接本次 Chrome 实例生成的调试端口，不复用其他浏览器会话。
    let address
    for (let i = 0; i < 40; i += 1) {
      if (chrome.exitCode !== null) throw new Error('Chrome 启动失败')
      try {
        const [port, path] = readFileSync(join(profileDir, 'DevToolsActivePort'), 'utf8').split('\n')
        if (/^\d+$/.test(port) && path?.startsWith('/devtools/browser/')) {
          address = 'ws://127.0.0.1:' + port + path
          break
        }
      } catch (error) {
        if (error.code !== 'ENOENT') throw error
      }
      await sleep(300)
    }
    if (!address) throw new Error('无法连接 CDP')

    ws = new WebSocket(address)
    await new Promise((resolve, reject) => {
      ws.addEventListener('open', resolve, { once: true })
      ws.addEventListener('error', reject, { once: true })
    })
    ws.addEventListener('message', (event) => {
      const msg = JSON.parse(event.data)
      if (msg.method === 'Runtime.exceptionThrown') {
        const details = msg.params.exceptionDetails
        console.warn('浏览器异常', (details.exception?.description ?? details.text).split('\n')[0].slice(0, 180))
      }
      if (msg.method === 'Network.responseReceived' && msg.params.type === 'Script' && msg.params.response.status >= 400) {
        const { status, url } = msg.params.response
        console.warn('脚本加载失败', status, new URL(url).pathname)
      }
      // 页面里的 window.confirm 会阻塞脚本，这里统一自动确认
      if (msg.method === 'Page.javascriptDialogOpening') {
        ws.send(
          JSON.stringify({
            id: nextId++,
            method: 'Page.handleJavaScriptDialog',
            params: { accept: true },
            sessionId: msg.sessionId,
          }),
        )
        return
      }
      if (msg.id && pending.has(msg.id)) {
        const { resolve, reject } = pending.get(msg.id)
        pending.delete(msg.id)
        if (msg.error) reject(new Error(JSON.stringify(msg.error)))
        else resolve(msg.result)
      }
    })

    const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
    const { sessionId } = await send('Target.attachToTarget', {
      targetId,
      flatten: true,
    })

    await send('Page.enable', {}, sessionId)
    await send('Runtime.enable', {}, sessionId)
    await send('Network.enable', {}, sessionId)

    // 装虚拟认证器
    await send('WebAuthn.enable', { enableUI: false }, sessionId)
    await send(
      'WebAuthn.addVirtualAuthenticator',
      {
        options: {
          protocol: 'ctap2',
          transport: 'internal',
          hasResidentKey: true,
          hasUserVerification: true,
          isUserVerified: true,
          automaticPresenceSimulation: true,
        },
      },
      sessionId,
    )

    await send('Page.navigate', { url: `${APP}/admin/setup` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.setup__title')`, '初始化页')

    // 1) 创建账号与密码
    await evaluate(sessionId, setInput('qingci', 'e2etest'))
    await evaluate(sessionId, setInput('清辞', '端到端测试'))
    await evaluate(sessionId, setPasswordInput(0, PASSWORD))
    await evaluate(sessionId, setPasswordInput(1, PASSWORD))
    await evaluate(sessionId, clickByText('创建账号'))
    await waitFor(sessionId, clickProbe('注册 Passkey'), '进入 Passkey 步骤')
    console.log('步骤 1 创建账号与密码：OK')

    // 2) 注册 Passkey（真实 navigator.credentials.create + 虚拟认证器）
    await evaluate(sessionId, setFirstTextInput('E2E 虚拟设备'))
    await evaluate(sessionId, clickByText('注册 Passkey'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('已注册 1 枚 Passkey')`,
      'Passkey 注册成功',
    )
    console.log('步骤 2 注册 Passkey：OK')

    // 3) 绑定 TOTP
    await evaluate(sessionId, clickByText('下一步：绑定 TOTP'))
    // 注意：<code> 元素始终存在（未就绪时显示占位文案），因此必须等二维码真正生成
    await waitFor(
      sessionId,
      `(() => { const qr = document.querySelector('.qr'); return !!qr && qr.src.startsWith('data:image'); })()`,
      'TOTP 二维码生成',
    )
    const secret = await evaluate(
      sessionId,
      `document.querySelector('.secret code').textContent.trim()`,
    )
    if (!secret || secret.includes('生成中')) throw new Error('未取到 TOTP 密钥')
    await evaluate(sessionId, setInput('000000', await freshTotpCode(secret)))
    await evaluate(sessionId, clickByText('确认绑定'))
    await waitFor(
      sessionId,
      `document.querySelectorAll('.codes li').length === 8`,
      '展示 8 组恢复码',
    )
    const codes = await evaluate(
      sessionId,
      `[...document.querySelectorAll('.codes li')].map((li) => li.textContent.trim())`,
    )
    console.log('步骤 3 绑定 TOTP：OK')
    console.log('步骤 4 恢复码数量：', codes.length)

    // 5) 进入安全设置并登出
    await send('Page.navigate', { url: `${APP}/admin/security` }, sessionId)
    await waitFor(
      sessionId,
      `document.querySelector('.shell--admin .head')?.innerText.includes('账号安全') && document.querySelectorAll('.device').length > 0`,
      '安全设置页展示已注册设备',
    )
    const deviceCount = await evaluate(
      sessionId,
      `document.querySelectorAll('.device').length`,
    )
    console.log('步骤 5 安全设置列出 Passkey 数量：', deviceCount)

    await evaluate(sessionId, clickByText('退出登录'))
    await waitFor(sessionId, `!!document.querySelector('.login__title')`, '登出后回到登录页')
    console.log('步骤 6 登出：OK')

    // 6) Passkey 断言登录：**不再要求第二因子**（附录 A D50）
    await evaluate(sessionId, clickByText('使用 Passkey 登录'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.shell') && !document.querySelector('.login__title')`,
      'Passkey 登录后直接进入后台',
    )
    if (await evaluate(sessionId, `document.body.innerText.includes('动态码')`)) {
      throw new Error('Passkey 登录后不应再要求动态码')
    }
    console.log('步骤 7 Passkey 断言登录：OK（直接进入，无需动态码）')

    // 7) 密码 + 动态码登录（第二条独立路径）
    await send('Page.navigate', { url: `${APP}/admin/security` }, sessionId)
    await waitFor(sessionId, clickProbe('退出登录'), '安全设置页的退出登录按钮')
    await evaluate(sessionId, clickByText('退出登录'))
    await waitFor(sessionId, `!!document.querySelector('.login__title')`, '登出后回到登录页')
    await evaluate(sessionId, clickByText('密码登录'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.tabs__item.is-active') &&
        !!document.querySelector('.section input[type=password]')`,
      '切换到密码登录',
    )
    await evaluate(sessionId, setPasswordInput(0, PASSWORD))
    await evaluate(sessionId, CLICK_SECTION_PRIMARY)
    await waitFor(
      sessionId,
      `document.body.innerText.includes('密码已通过')`,
      '密码通过后要求第二因子',
    )
    await evaluate(sessionId, setInput('000000', await freshTotpCode(secret)))
    await evaluate(sessionId, clickByText('确认'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.shell') && !document.querySelector('.login__title')`,
      '第二因子通过并进入后台',
    )
    const finalPath = await evaluate(sessionId, 'location.pathname')
    console.log('步骤 8 密码 + 动态码登录：OK（落在', finalPath, '）')

    // 7) 发动态编辑器：500 字边界提示（规划书 9.5）
    await send('Page.navigate', { url: `${APP}/admin/shares/new` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.textarea')`, '发动态编辑器')

    await evaluate(sessionId, setTextarea('.textarea', '短内容'))
    await waitFor(sessionId, `document.querySelector('.post-body')?.textContent === '短内容'`, '动态正文实时预览')
    await evaluate(sessionId, clickByText('平静'))
    await waitFor(sessionId, `document.querySelector('.post-meta span')?.textContent === '平静'`, '预览所选心情')
    await evaluate(sessionId, clickByText('平静'))
    await waitFor(sessionId, `!document.querySelector('.post-meta span')`, '再次点击清除心情')
    const hintOnShort = await evaluate(
      sessionId,
      `!!document.querySelector('.boundary')`,
    )
    if (hintOnShort) throw new Error('未超过 500 字时不应出现改为博客的提示')

    await evaluate(sessionId, setTextarea('.textarea', '字'.repeat(600)))
    await waitFor(
      sessionId,
      `!!document.querySelector('.boundary')`,
      '超过 500 字时出现改为博客的提示',
    )
    const hintText = await evaluate(
      sessionId,
      `document.querySelector('.boundary').innerText.trim()`,
    )
    console.log('步骤 9 500 字边界提示：OK（', hintText.replace(/\s+/g, ' '), '）')

    // 8) 发布动态并在前台时间线看到（同时证明超 500 字只是提示、不阻断）
    const marker = '端到端动态内容'
    await evaluate(sessionId, setTextarea('.textarea', marker))
    await evaluate(sessionId, clickByText('发布'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('已发布')`,
      '动态发布成功',
    )
    await send('Page.navigate', { url: `${APP}/share` }, sessionId)
    await waitFor(
      sessionId,
      `document.body.innerText.includes(${JSON.stringify(marker)})`,
      '前台时间线显示该动态',
    )
    const moment = await evaluate(sessionId, "document.querySelector('.moment-date').href")
    if (!moment.startsWith(APP + '/share/moment/')) throw new Error('动态网址错误')
    await evaluate(sessionId, clickSelector('.moment-share'))
    await waitFor(sessionId, "document.querySelector('dialog[open] textarea')?.value === " + JSON.stringify(moment), '分享单条动态')
    for (const agent of ['WeChatShare', 'QQShare']) {
      const card = await (await fetch(moment, { headers: { 'User-Agent':agent } })).text()
      if (!card.includes('property="og:title" content="生活分享"') ||
          !card.includes('property="og:description" content="' + marker + '"') ||
          !card.includes('itemprop="image"') || !card.includes(moment)) throw new Error(agent + ' 动态预览失败')
    }
    await send('Page.navigate', { url: moment }, sessionId)
    await waitFor(sessionId, "document.querySelector('.entry__text')?.textContent.includes('端到端动态内容') && document.querySelectorAll('.entry').length === 1", '单条动态详情')
    console.log('步骤 10 发布动态、时间线、单条动态和分享预览通过')

    await checkAdminForms(sessionId)
    await checkSettingsNavigation(sessionId)
    await checkSettingsFailure(sessionId)
    await checkPerformance(sessionId)
    await checkBackground(sessionId)
    console.log('全局背景上传、预览、显示、滚动与清除：OK')

    // 9) 后台首页应重定向到仪表盘（规划书 10.4）
    await send('Page.navigate', { url: `${APP}/admin` }, sessionId)
    await waitFor(
      sessionId,
      `document.body.innerText.includes('快捷入口')`,
      '后台首页重定向到仪表盘',
    )
    const stats = await evaluate(
      sessionId,
      `document.querySelector('.stats').innerText.replace(/\\s+/g, ' ')`,
    )
    console.log('步骤 11 仪表盘：OK（', stats, '）')

    // 10) 从仪表盘的常用操作进入待办，工作区换页应保留同一个导航节点。
    await waitFor(sessionId, "!!document.querySelector('.admin-nav')", '加载管理导航')
    await evaluate(sessionId, `(() => {
      window.initialNav = document.querySelector('.admin-nav')
      document.querySelector('.actions a[href="/admin/todos"]').click()
    })()`)
    await waitFor(sessionId, `!!document.querySelector('.composer__title')`, '待办页')
    if (!await evaluate(sessionId, "window.initialNav === document.querySelector('.admin-nav') && window.initialNav.isConnected")) {
      throw new Error('切换工作区时重新挂载了管理导航')
    }
    const initialDate = await evaluate(sessionId, "document.querySelector('.dt__trigger').innerText")
    await evaluate(sessionId, "document.querySelector('.dt__trigger').click()")
    await waitFor(sessionId, "!!document.querySelector('.dt__panel')", '打开时间面板')
    await evaluate(sessionId, clickByText('明天'))
    await evaluate(sessionId, "document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape'}))")
    await waitFor(sessionId, "!document.querySelector('.dt__panel')", '取消日期')
    if (await evaluate(sessionId, "document.querySelector('.dt__trigger').innerText") !== initialDate) {
      throw new Error('取消日期后原值发生了变化')
    }
    await evaluate(sessionId, "document.querySelector('.dt__trigger').click()")
    await waitFor(sessionId, "!!document.querySelector('.dt__panel')", '重新打开时间面板')
    await evaluate(sessionId, clickByText('明天'))
    await evaluate(sessionId, "document.querySelector('.dt__quick-btn--confirm').click()")
    await waitFor(sessionId, `document.querySelector('.dt__trigger').innerText !== ${JSON.stringify(initialDate)}`, '确认日期')
    const todoMarker = '端到端待办'
    await evaluate(sessionId, setInput('要做点什么？', todoMarker))
    await evaluate(sessionId, clickByText('添加'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes(${JSON.stringify(todoMarker)})`,
      '待办出现在列表',
    )
    await evaluate(sessionId, clickByText('批量操作'))
    await waitFor(sessionId, "!!document.querySelector('.batch input')", '进入多选模式')
    await evaluate(sessionId, "document.querySelector('.batch input').click()")
    await evaluate(sessionId, clickByText('批量完成'))
    await waitFor(sessionId, "!!document.querySelector('.item--done') && !document.querySelector('.batch input')", '批量完成待办')
    await evaluate(sessionId, clickByText('待办中'))
    await waitFor(sessionId, `location.search.includes('status=0') && !!document.querySelector('[data-list-ready="true"]') && !document.querySelector('.item--done')`, '完成项从待办中过滤')
    await evaluate(sessionId, clickByText('已完成'))
    await waitFor(sessionId, `!!document.querySelector('.item--done')`, '切换到已完成')
    await evaluate(sessionId, "document.querySelector('.item--done .disclosure summary').focus()")
    await evaluate(sessionId, clickSelector('.item--done .disclosure summary'))
    await waitFor(sessionId, `!!document.querySelector('.item--done .disclosure[open]')`, '展开待办菜单')
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape' }, sessionId)
    await waitFor(sessionId, `!document.querySelector('.item--done .disclosure[open]')`, '关闭待办菜单')
    console.log('步骤 12 导航保留、日期、批量完成、状态筛选和待办菜单：OK')

    // 11) Ctrl + K 唤起快速笔记（规划书 10.2）
    const ctrlK = {
      modifiers: 2, // Ctrl
      key: 'k',
      code: 'KeyK',
      windowsVirtualKeyCode: 75,
    }
    await send('Input.dispatchKeyEvent', { type: 'keyDown', ...ctrlK }, sessionId)
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...ctrlK }, sessionId)
    await waitFor(
      sessionId,
      `!!document.querySelector('.dialog')`,
      'Ctrl+K 唤起快速笔记',
    )
    console.log('步骤 13 Ctrl+K 快速笔记：OK')

    // 12) 考试：创建刷题 → 导入题目 → 开放
    await send('Page.navigate', { url: `${APP}/admin/exams` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.composer__title')`, '考试列表')
    await evaluate(sessionId, setInput('考试名称，如「Python 基础练习」', '端到端刷题'))
    await evaluate(sessionId, clickByText('创建'))
    await waitFor(sessionId, `!!document.querySelector('.import__input')`, '考试详情页')
    console.log('步骤 14 创建刷题：OK')

    const questionPayload = JSON.stringify([
      {
        type: 1,
        stem: '以下哪个是 Python 的包管理工具？',
        options: [
          { key: 'A', text: 'pip' },
          { key: 'B', text: 'npm' },
        ],
        answer: 'A',
        analysis: 'pip 是 Python 的包管理工具。',
        score: 5,
      },
      {
        type: 3,
        stem: 'HTTP 是无状态协议。',
        options: [],
        answer: '对',
        analysis: 'HTTP 本身不保存状态。',
        score: 3,
      },
    ])
    await evaluate(sessionId, setTextarea('.import__input', questionPayload))
    await evaluate(sessionId, clickByText('导入 JSON'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('已导入 2 题')`,
      '题目导入成功',
    )
    console.log('步骤 15 导入题目：OK')

    await evaluate(sessionId, clickByText('开放'))
    await waitFor(sessionId, `document.body.innerText.includes('已开放')`, '考试已开放')
    const shareUrl = await evaluate(
      sessionId,
      `document.querySelector('.share__url').textContent.trim()`,
    )
    if (!shareUrl.startsWith(APP + '/exam/')) throw new Error('刷题分享链接缺少完整站点地址')

    // 13) 刷题页：作答并即时判定
    await send('Page.navigate', { url: shareUrl }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.card__stem')`, '刷题页')
    console.log('步骤 16 进入刷题页：OK')
    if (await evaluate(sessionId, "!!document.querySelector('link[rel=canonical],meta[property^=\"og:\"],.footer button[aria-haspopup=dialog]')")) {
      throw new Error('刷题令牌页不应生成公开分享预览')
    }

    // 17) 题内搜索（规划书第十二章：type=question + exam_token）
    //
    // 本机没有 Meilisearch（release CDN 不可达），所以这里断言的是
    // **前端接线是否正确**：搜索框提交后要么列出命中、要么给出可读的错误，
    // 不能白屏或抛异常。检索结果本身由后端测试覆盖。
    await evaluate(sessionId, setInputBySelector('.search__input', 'pip'))
    await evaluate(sessionId, clickByText('搜索题目'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.search__hits li') || document.body.innerText.includes('搜索服务暂不可用') || document.body.innerText.includes('搜索功能未启用')`,
      '题内搜索给出结果或可读错误',
    )
    const questionSearchState = await evaluate(
      sessionId,
      `(() => {
        const hits = document.querySelectorAll('.search__hits li');
        if (hits.length) return { branch: 'results', count: hits.length };
        return { branch: 'unavailable', text: document.body.innerText.replace(/\\s+/g, ' ').slice(0, 80) };
      })()`,
    )
    console.log('步骤 17 题内搜索接线：OK（', JSON.stringify(questionSearchState), '）')

    // 18) 刷题页：作答并即时判定
    await evaluate(sessionId, clickByText('pip'))
    await evaluate(sessionId, clickByText('提交作答'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('回答正确')`,
      '判题结果为回答正确',
    )
    const analysisShown = await evaluate(
      sessionId,
      `document.body.innerText.includes('pip 是 Python 的包管理工具')`,
    )
    if (!analysisShown) throw new Error('判题后未展示解析')
    console.log('步骤 18 刷题判题与解析展示：OK')

    // 14) 考试模式闭环：建考试（mode=2）→ 名单 → 题目 → 开放
    await send('Page.navigate', { url: `${APP}/admin/exams` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.composer__title')`, '考试列表')
    await evaluate(sessionId, setInput('考试名称，如「Python 基础练习」', '端到端考试'))
    await evaluate(sessionId, clickSelector('.composer__mode [role="combobox"]'))
    await waitFor(sessionId, `!!document.querySelector('.composer__mode [role="option"]:nth-child(2)')`, '考试模式选择')
    await evaluate(sessionId, clickSelector('.composer__mode [role="option"]:nth-child(2)'))
    await evaluate(sessionId, clickByText('创建'))
    await waitFor(sessionId, `!!document.querySelector('.import__input')`, '考试详情页')

    const examId = await evaluate(sessionId, `Number(location.pathname.split('/').pop())`)

    // 名单通过页面内 fetch 导入（等价于用 UI 上传同一份 CSV）
    const imported = await evaluate(
      sessionId,
      `(async () => {
        const csv = '姓名,学号\\n张三,20260001\\n';
        const form = new FormData();
        form.append('file', new File([csv], 'participants.csv', { type: 'text/csv' }));
        const res = await fetch('/api/v1/exam/exams/${examId}/import/participants', {
          method: 'POST',
          body: form,
        });
        const body = await res.json();
        return JSON.stringify(body.data ?? body);
      })()`,
    )
    if (!imported.includes('"imported":1')) {
      throw new Error(`名单导入失败：${imported}`)
    }

    await evaluate(
      sessionId,
      setTextarea(
        '.import__input',
        JSON.stringify([
          {
            type: 1,
            stem: '考试题：Python 的包管理工具是？',
            options: [
              { key: 'A', text: 'pip' },
              { key: 'B', text: 'npm' },
            ],
            answer: 'A',
            score: 5,
            // 三个标签是为了让单人报告页的知识点雷达图真的渲染出来
            // （少于 3 个维度时前端改用条形列表）
            knowledge_tags: ['Python', '工具', '基础'],
          },
        ]),
      ),
    )
    await evaluate(sessionId, clickByText('导入 JSON'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('已导入 1 题')`,
      '考试题目导入成功',
    )
    await evaluate(sessionId, clickByText('开放'))
    await waitFor(sessionId, `document.body.innerText.includes('已开放')`, '考试已开放')
    const examUrl = await evaluate(
      sessionId,
      `document.querySelector('.share__url').textContent.trim()`,
    )
    if (!examUrl.startsWith(APP + '/exam/')) throw new Error('考试分享链接缺少完整站点地址')
    console.log('步骤 19 创建考试模式并导入名单与题目：OK')

    // 15) 考生入口：名单校验 + 知情同意
    await send('Page.navigate', { url: examUrl }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.consent')`, '考试入口页')
    await evaluate(sessionId, setInput('请输入姓名', '张三'))
    await evaluate(sessionId, setInput('请输入学号', '20260001'))
    await evaluate(sessionId, clickSelector('.confirm input[type="checkbox"]'))
    // 先桩掉屏幕共享，保证确定性地走「拒绝授权」降级分支（见上方注释）
    await evaluate(sessionId, STUB_DISPLAY_MEDIA_REJECT)
    await evaluate(sessionId, clickByText('开始答题'))
    await waitFor(sessionId, `!!document.querySelector('.timer')`, '进入答题页（含倒计时）')
    console.log('步骤 20 名单校验与知情同意：OK')

    // 16) 监考：环境信息上报 + 屏幕共享被拒后降级为仅切屏检测
    await waitFor(sessionId, `!!document.querySelector('.proctor')`, '监考状态条出现')
    await waitFor(
      sessionId,
      `!!document.querySelector('.proctor--denied')`,
      '屏幕共享被拒后状态条转为 denied',
    )
    await waitFor(
      sessionId,
      `document.body.innerText.includes('监考将仅依赖切屏数据')`,
      '提示降级为仅切屏检测',
    )
    const proctorStrip = await evaluate(
      sessionId,
      `document.querySelector('.proctor').innerText.replace(/\\s+/g, ' ')`,
    )
    console.log('步骤 21 监考状态条与共享降级：OK（', proctorStrip, '）')

    // 17) 切屏与失焦上报
    //
    // headless 下无法真的切标签页，这里改写成「真实事件 + 真实监听器」：
    // 覆盖 visibilityState 后派发真正的 visibilitychange / blur 事件，
    // 因此走的是 useProctor 里同一套 sendBeacon 上报路径。
    const before = await evaluate(sessionId, READ_PROCTOR_COUNTERS)
    await evaluate(
      sessionId,
      `(() => {
        Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
        document.dispatchEvent(new Event('visibilitychange'));
        window.dispatchEvent(new Event('blur'));
        return true;
      })()`,
    )
    await waitFor(
      sessionId,
      `(() => {
        const c = ${READ_PROCTOR_COUNTERS};
        return !!c && c.tab >= ${before.tab + 1} && c.blur >= ${before.blur + 1};
      })()`,
      '切屏与失焦计数递增',
    )
    // sendBeacon 是异步投递，给它一点时间落库
    await sleep(600)
    await evaluate(
      sessionId,
      `(() => {
        Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
        return true;
      })()`,
    )
    const after = await evaluate(sessionId, READ_PROCTOR_COUNTERS)
    console.log(
      `步骤 22 切屏与失焦上报：OK（切屏 ${before.tab}→${after.tab}，失焦 ${before.blur}→${after.blur}）`,
    )

    // 18) 作答并通过页面确认框提交
    //
    // 刻意停留 1.2 秒再作答：这样「每题耗时」会累计到 ≥1 秒，
    // 报告页的耗时才有一个可断言的真实值（否则可能四舍五入成 0）。
    await sleep(1200)
    await evaluate(sessionId, clickByText('pip'))
    await evaluate(sessionId, clickByText('提交答卷'))
    await waitFor(sessionId, `!!document.querySelector('.dialog__actions .button--primary')`, '确认交卷')
    await evaluate(sessionId, clickSelector('.dialog__actions .button--primary'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('答卷已提交') || document.body.innerText.includes('成绩')`,
      '答卷提交成功',
    )
    console.log('步骤 23 考试作答与提交：OK')

    // 19) 后台监控面板能看到刚才的异常与设备信息
    await send('Page.navigate', { url: `${APP}/admin/exams/${examId}/monitor` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.table tbody tr')`, '监控面板出现考生行')
    const monitorText = await evaluate(
      sessionId,
      `document.querySelector('.table tbody tr').innerText.replace(/\\s+/g, ' ')`,
    )
    const monitorSummary = await evaluate(
      sessionId,
      `document.querySelector('.cards').innerText.replace(/\\s+/g, ' ')`,
    )
    if (!monitorText.includes('20260001')) {
      throw new Error(`监控面板缺少该考生：${monitorText}`)
    }
    if (!monitorText.includes('已完成')) {
      throw new Error(`监控面板未反映答卷状态：${monitorText}`)
    }
    // 异常列（第 8 列）应 >= 2：一次切屏 + 至少一次失焦
    const anomalyCell = await evaluate(
      sessionId,
      `(() => {
        const tds = document.querySelector('.table tbody tr').querySelectorAll('td');
        return Number(tds[7].textContent.trim());
      })()`,
    )
    if (!(anomalyCell >= 2)) {
      throw new Error(`异常次数应至少为 2，实际 ${anomalyCell}`)
    }
    console.log('步骤 24 监控面板聚合：OK（', monitorSummary, '）')

    // 20) 展开详情：环境信息与抓拍区
    await evaluate(sessionId, clickByText('详情'))
    await waitFor(sessionId, `!!document.querySelector('.detail__grid')`, '展开监控详情')
    const clientText = await evaluate(
      sessionId,
      `document.querySelector('.detail__block').innerText.replace(/\\s+/g, ' ')`,
    )
    // 无头 Chrome 的 UA 里应能解析出浏览器名，证明 ua-parser-js 链路通了
    if (!/Chrome|Chromium/.test(clientText)) {
      throw new Error(`环境信息里没有识别出浏览器：${clientText}`)
    }
    await checkExamTables(sessionId, '考试监控')
    console.log('步骤 25 监控详情环境信息：OK')

    // 21) 统计分析页（规划书 11.7 / 11.13）
    await send('Page.navigate', { url: `${APP}/admin/exams/${examId}/stats` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.cards')`, '统计分析页汇总卡')
    const statsCards = await evaluate(
      sessionId,
      `document.querySelector('.cards').innerText.replace(/\\s+/g, ' ')`,
    )
    // 1 人应考、1 人交卷且答对 → 参考率与及格率都是 100%
    // 注意卡片 DOM 顺序是「值在前、标签在后」，因此断言串是「100% 参考率」
    if (!statsCards.includes('100% 参考率')) {
      throw new Error(`参考率应为 100%：${statsCards}`)
    }
    // 未设置 pass_score 时按满分 5 的 60% = 3 计算
    if (!statsCards.includes('及格率（≥3）')) {
      throw new Error(`及格率标签未反映缺省及格线：${statsCards}`)
    }
    // 分数段分布与知识点掌握度两张图都要真的画出来（canvas 存在）
    await waitFor(
      sessionId,
      `document.querySelectorAll('.chart canvas').length >= 2`,
      '分数段与知识点图表渲染',
    )
    const statSections = await evaluate(
      sessionId,
      `[...document.querySelectorAll('.panel__title')].map((el) => el.textContent.trim())`,
    )
    if (!statSections.includes('题目分析') || !statSections.includes('知识点分析')) {
      throw new Error(`统计页缺少分析板块：${statSections.join('/')}`)
    }
    const questionRows = await evaluate(
      sessionId,
      `document.querySelectorAll('.table')[0].querySelectorAll('tbody tr').length`,
    )
    if (questionRows !== 1) {
      throw new Error(`题目分析应有 1 行，实际 ${questionRows}`)
    }
    await checkExamTables(sessionId, '考试统计')
    console.log('步骤 26 统计分析页：OK（', statsCards, '）')

    // 22) 单人成绩报告（规划书 11.7 / 11.13）
    const submissionId = await evaluate(
      sessionId,
      `(async () => {
        const res = await fetch('/api/v1/exam/exams/${examId}/submissions');
        const body = await res.json();
        return body.data.items[0].submission_id;
      })()`,
    )
    await send(
      'Page.navigate',
      { url: `${APP}/admin/exams/${examId}/report/${submissionId}` },
      sessionId,
    )
    await waitFor(sessionId, `!!document.querySelector('.facts')`, '成绩报告页')
    const reportCards = await evaluate(
      sessionId,
      `document.querySelector('.cards').innerText.replace(/\\s+/g, ' ')`,
    )
    if (!reportCards.includes('5 / 5')) {
      throw new Error(`报告总分应为 5 / 5：${reportCards}`)
    }
    if (!reportCards.includes('1 / 1')) {
      throw new Error(`报告名次应为 1 / 1：${reportCards}`)
    }
    // 3 个知识点 → 雷达图而非条形列表
    await waitFor(sessionId, `!!document.querySelector('.chart canvas')`, '知识点雷达图渲染')
    const reportFacts = await evaluate(
      sessionId,
      `document.querySelector('.facts').innerText.replace(/\\s+/g, ' ')`,
    )
    if (!reportFacts.includes('切屏')) {
      throw new Error(`报告缺少监考数据：${reportFacts}`)
    }
    const answerRows = await evaluate(
      sessionId,
      `document.querySelectorAll('.table tbody tr').length`,
    )
    if (answerRows !== 1) {
      throw new Error(`逐题明细应有 1 行，实际 ${answerRows}`)
    }
    // 「每题耗时」由考生端在保存作答时上报，报告页应显示真实秒数
    const answerDuration = await evaluate(
      sessionId,
      `(() => {
        const tds = document.querySelectorAll('.table tbody tr')[0].querySelectorAll('td');
        return tds[3].textContent.trim();
      })()`,
    )
    if (!/[0-9]+秒/.test(answerDuration)) {
      throw new Error(`逐题明细缺少答题耗时：${answerDuration}`)
    }
    await checkExamTables(sessionId, '个人报告')
    console.log('步骤 27 单人成绩报告：OK（', reportCards, '｜首题耗时', answerDuration, '）')

    // 23) 成绩与评判页提供报告入口
    await send(
      'Page.navigate',
      { url: `${APP}/admin/exams/${examId}/submissions` },
      sessionId,
    )
    await waitFor(sessionId, `!!document.querySelector('.item')`, '成绩列表')
    const reportLink = await evaluate(
      sessionId,
      `(() => {
        const link = [...document.querySelectorAll('a')]
          .find((el) => el.textContent.trim() === '成绩报告');
        return link ? link.getAttribute('href') : null;
      })()`,
    )
    if (!reportLink || !reportLink.includes('/report/')) {
      throw new Error(`成绩列表缺少报告入口：${reportLink}`)
    }
    console.log('步骤 28 成绩报告入口：OK（', reportLink, '）')

    // 24) 导出中心：三个格式都要真的能下下来
    await send('Page.navigate', { url: `${APP}/admin/exams/${examId}/export` }, sessionId)
    await waitFor(sessionId, `document.querySelectorAll('.option').length === 3`, '导出中心三个格式')
    const xlsx = await evaluate(
      sessionId,
      `(async () => {
        const res = await fetch('/api/v1/exam/exams/${examId}/export/xlsx');
        const buf = new Uint8Array(await res.arrayBuffer());
        return {
          status: res.status,
          magic: String.fromCharCode(buf[0], buf[1]),
          size: buf.length,
          disposition: res.headers.get('content-disposition') || '',
        };
      })()`,
    )
    if (xlsx.status !== 200 || xlsx.magic !== 'PK') {
      throw new Error(`Excel 导出不是有效的 zip：${JSON.stringify(xlsx)}`)
    }
    if (!xlsx.disposition.includes('attachment')) {
      throw new Error(`Excel 缺少下载头：${xlsx.disposition}`)
    }
    const csvHead = await evaluate(
      sessionId,
      `(async () => {
        const res = await fetch('/api/v1/exam/exams/${examId}/export/csv');
        const buf = new Uint8Array(await res.arrayBuffer());
        return { status: res.status, bom: buf[0] === 0xef && buf[1] === 0xbb && buf[2] === 0xbf };
      })()`,
    )
    if (!csvHead.bom) {
      throw new Error('CSV 缺少 UTF-8 BOM，Excel 打开会乱码')
    }
    console.log(
      `步骤 29 导出中心：OK（xlsx ${xlsx.size} 字节 / csv 带 BOM）`,
    )

    // 25) 单人报告 PDF 下载
    const pdf = await evaluate(
      sessionId,
      `(async () => {
        const res = await fetch('/api/v1/exam/exams/${examId}/report/${submissionId}/pdf');
        const buf = new Uint8Array(await res.arrayBuffer());
        return {
          status: res.status,
          magic: String.fromCharCode(...buf.slice(0, 5)),
          size: buf.length,
        };
      })()`,
    )
    if (pdf.status !== 200 || pdf.magic !== '%PDF-') {
      throw new Error(`PDF 导出无效：${JSON.stringify(pdf)}`)
    }
    console.log(`步骤 30 单人报告 PDF：OK（${pdf.size} 字节）`)

    // 26) 彻底删除：先结束 → 移入回收站 → 输入标题确认
    //
    // 状态流转用页面内 fetch（等价于点界面按钮），但**确认对话框走真实 UI**——
    // 「不可逆操作必须先看清代价再逐字输入标题」正是要验证的部分。
    await evaluate(
      sessionId,
      `(async () => {
        await fetch('/api/v1/exam/exams/${examId}', {
          method: 'PATCH',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ status: 2 }),
        });
        await fetch('/api/v1/exam/exams/${examId}', { method: 'DELETE' });
        return true;
      })()`,
    )
    await send('Page.navigate', { url: `${APP}/admin/exams?group=trash` }, sessionId)
    await waitFor(
      sessionId,
      `document.body.innerText.includes('端到端考试')`,
      '回收站出现该考试',
    )
    await evaluate(sessionId, clickByText('彻底删除'))
    await waitFor(sessionId, `!!document.querySelector('.dialog')`, '彻底删除确认框')
    // 预览是异步拉的，先等它到位再断言文案，否则只会读到「正在统计…」
    await waitFor(sessionId, `!!document.querySelector('.dialog__stats')`, '删除代价统计出现')
    const purgeText = await evaluate(
      sessionId,
      `document.querySelector('.dialog').innerText.replace(/\\s+/g, ' ')`,
    )
    if (!purgeText.includes('不可逆') || !purgeText.includes('作答记录')) {
      throw new Error(`确认框未展示删除代价：${purgeText}`)
    }
    // 标题没输对之前按钮必须禁用
    const disabledBefore = await evaluate(
      sessionId,
      `[...document.querySelectorAll('.dialog__actions button')].pop().disabled`,
    )
    if (!disabledBefore) {
      throw new Error('未输入标题时「确认彻底删除」不应可用')
    }
    await evaluate(sessionId, setInputBySelector('.dialog__input', '端到端考试'))
    await waitFor(
      sessionId,
      `![...document.querySelectorAll('.dialog__actions button')].pop().disabled`,
      '标题匹配后按钮可用',
    )
    await evaluate(sessionId, clickByText('确认彻底删除'))
    await waitFor(
      sessionId,
      `!document.querySelector('.dialog') && document.body.innerText.includes('已彻底删除')`,
      '彻底删除完成',
    )
    console.log('步骤 31 彻底删除（标题确认）：OK（', purgeText, '）')

    // 空测试库没有已发布文章，先通过真实接口创建一个确定的搜索命中。
    const seeded = await evaluate(sessionId, `(async () => {
      const post = async (url, body) => (await fetch(url, {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
      })).json()
      const created = await post('/api/v1/blog/admin/posts', {
        title: '端到端搜索测试', summary: '端到端正文',
        content: '## 测试章节\\n\\n端到端正文 [站内导航](/portal) [外部参考](https://example.org/docs) [旧引用](/blog/test-missing-page)'
      })
      if (created.code !== 0) return false
      const result = await post('/api/v1/blog/admin/posts/' + created.data.id + '/publish', { status: 1 })
      return result.code === 0 && created.data
    })()`)
    if (!seeded) throw new Error('无法发布测试文章')

    await checkEngagement(sessionId, seeded)
    await checkLinks(sessionId, seeded)

    // 27) 博客搜索页（规划书第十二章）
    //
    // 与题内搜索同理：本机没有 Meilisearch，这里验证的是**页面接线**——
    // 从列表页进入搜索页、查询串回填、提交后要么出结果要么给出可读错误。
    await send('Page.navigate', { url: `${APP}/blog` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.site-header__search')`, '文章列表页出现搜索入口')
    // 全站搜索弹窗提供文章搜索页入口，打开后焦点应在关键词输入框。
    await evaluate(sessionId, clickSelector('.site-header__search'))
    await waitFor(sessionId, `document.activeElement?.matches('dialog[open] input[type=search]') &&
      !!document.querySelector('dialog[open] a.all')`, '全站搜索已打开')
    await evaluate(sessionId, clickSelector('dialog[open] a.all'))
    await waitFor(sessionId, `!!document.querySelector('.input')`, '进入搜索页')
    await evaluate(sessionId, setInputBySelector('.input', '端到端'))
    await evaluate(sessionId, `document.querySelector('.input').focus()`)
    for (const type of ['keyDown', 'keyUp']) {
      await send('Input.dispatchKeyEvent', {
        type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: type === 'keyDown' ? '\r' : '',
      }, sessionId)
    }
    await waitFor(
      sessionId,
      `document.body.innerText.includes('共找到') ||
       document.body.innerText.includes('搜索服务暂不可用') ||
       document.body.innerText.includes('搜索功能未启用')`,
      '搜索页给出结果或可读错误',
    )
    const searchRequests = await evaluate(sessionId, `performance.getEntriesByType('resource')
      .filter(entry => new URL(entry.name).pathname === '/api/v1/search').length`)
    if (searchRequests !== 1) throw new Error('按一次回车触发了 ' + searchRequests + ' 次搜索请求')
    const blogSearchState = await evaluate(
      sessionId,
      `(() => {
        const count = document.querySelector('.count');
        if (!count) {
          return { branch: 'unavailable', text: document.body.innerText.replace(/\\s+/g, ' ').slice(0, 80) };
        }
        const em = document.querySelector('.item__title em, .item__snippet em');
        return {
          branch: 'results',
          count: count.innerText.replace(/\\s+/g, ' '),
          items: document.querySelectorAll('.item').length,
          highlighted: !!em,
          highlightText: em ? em.textContent : null,
        };
      })()`,
    )
    if (blogSearchState.branch === 'results') {
      // 结果分支：必须真的渲染出条目与高亮
      if (blogSearchState.items < 1) throw new Error('搜索有结果但没有渲染任何条目')
      if (!blogSearchState.highlighted) {
        throw new Error('命中标题没有渲染高亮 <em>，DOMPurify 可能把标签也清掉了')
      }
    }
    console.log('步骤 32 博客搜索页：OK（', JSON.stringify(blogSearchState), '）')

    // 28) AI 入口（规划书 10.3）
    //
    // 三步都是**双分支**：AI 启用时验证完整交互（解析→预填、摘要→应用），
    // 未启用时必须**整个入口不渲染**——「点了才发现不能用」是最差的交互。
    // 本机默认 AI_ENABLED=false，因此走的是隐藏分支；指向 OpenAI 兼容桩时可跑通启用分支。
    await send('Page.navigate', { url: `${APP}/admin/todos` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.composer__title')`, '待办页')
    if (await evaluate(sessionId, `!!document.querySelector('.nl')`)) {
      await evaluate(sessionId, setInputBySelector('.nl__input', '明天下午三点前交周报，高优先级'))
      await evaluate(sessionId, clickByText('AI 解析'))
      await waitFor(
        sessionId,
        `document.querySelector('.composer__title').value.length > 0`,
        'AI 解析预填了标题',
      )
      const filled = await evaluate(
        sessionId,
        `(() => {
          const title = document.querySelector('.composer__title').value;
          const priority = document.querySelector('.composer select').value;
          const due = document.querySelector('input[type="datetime-local"]').value;
          return { title, priority, due };
        })()`,
      )
      if (!filled.title) throw new Error('AI 解析没有预填标题')
      console.log('步骤 33 待办 AI 解析：OK（', JSON.stringify(filled), '）')
    } else {
      console.log('步骤 33 待办 AI 入口：OK（AI 未启用，入口已隐藏）')
    }

    await send('Page.navigate', { url: `${APP}/admin/notes` }, sessionId)
    await waitFor(sessionId, clickProbe('新建笔记'), '笔记页')
    await evaluate(sessionId, clickByText('新建笔记'))
    await waitFor(sessionId, `!!document.querySelector('.editor-textarea')`, '笔记编辑器打开')
    if (await evaluate(sessionId, `!!document.querySelector('.ai')`)) {
      await evaluate(sessionId, setTextarea('.editor-textarea', '用于生成摘要的笔记正文。'))
      await evaluate(sessionId, clickByText('摘要'))
      await waitFor(sessionId, `!!document.querySelector('.ai__result-text')`, 'AI 摘要结果出现')
      const summary = await evaluate(
        sessionId,
        `document.querySelector('.ai__result-text').innerText.trim()`,
      )
      await evaluate(sessionId, clickByText('插入到开头'))
      const content = await evaluate(sessionId, `document.querySelector('.editor-textarea').value`)
      if (!content.includes(summary)) {
        throw new Error(`摘要没有写入正文：${content}`)
      }
      console.log('步骤 34 笔记 AI 摘要：OK（', JSON.stringify(content.slice(0, 60)), '）')
    } else {
      console.log('步骤 34 笔记 AI 入口：OK（AI 未启用，入口已隐藏）')
    }

    await send('Page.navigate', { url: `${APP}/admin/posts/new` }, sessionId)
    await waitFor(sessionId, `!!document.querySelector('.field__textarea')`, '博客编辑器')
    await evaluate(
      sessionId,
      setTextarea('.field__textarea', '这是一段用于验证 AI 写作助手的正文内容，写得比较啰嗦。'),
    )
    if (await evaluate(sessionId, `!!document.querySelector('.ai')`)) {
      await evaluate(sessionId, clickByText('摘要'))
      await waitFor(sessionId, `!!document.querySelector('.ai__result-text')`, '写作助手结果出现')
      await evaluate(sessionId, clickByText('填入摘要字段'))
      const summaryValue = await evaluate(
        sessionId,
        `(() => {
          const inputs = [...document.querySelectorAll('.field__input')];
          const summary = inputs.find((el) => el.maxLength === 500);
          return summary ? summary.value : null;
        })()`,
      )
      if (!summaryValue) throw new Error('摘要字段没有被填入')
      console.log('步骤 35 博客写作助手：OK（', JSON.stringify(summaryValue), '）')
    } else {
      console.log('步骤 35 博客写作助手：OK（AI 未启用，入口已隐藏）')
    }
    // 36) 错误密码被拒绝（防爆破的可见行为）
    await send('Page.navigate', { url: `${APP}/admin/security` }, sessionId)
    await waitFor(sessionId, clickProbe('退出登录'), '安全设置页')
    await evaluate(sessionId, clickByText('退出登录'))
    await waitFor(sessionId, `!!document.querySelector('.login__title')`, '登出后回到登录页')
    await evaluate(sessionId, clickByText('密码登录'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.section input[type=password]')`,
      '切换到密码登录',
    )
    await evaluate(sessionId, setPasswordInput(0, 'definitely-wrong-password'))
    await evaluate(sessionId, CLICK_SECTION_PRIMARY)
    await waitFor(sessionId, `!!document.querySelector('.alert')`, '错误提示出现')
    const loginError = await evaluate(
      sessionId,
      `document.querySelector('.alert').textContent.trim()`,
    )
    if (!loginError.includes('账号或密码')) {
      throw new Error(`错误密码的提示不符合预期：${loginError}`)
    }
    console.log('步骤 36 错误密码被拒绝：OK（', loginError, '）')

    // 37) 修改密码
    await evaluate(sessionId, setPasswordInput(0, PASSWORD))
    await evaluate(sessionId, CLICK_SECTION_PRIMARY)
    await waitFor(sessionId, `document.body.innerText.includes('密码已通过')`, '密码通过')
    await evaluate(sessionId, setInput('000000', await freshTotpCode(secret)))
    await evaluate(sessionId, clickByText('确认'))
    await waitFor(sessionId, `!!document.querySelector('.shell')`, '进入后台')

    await send('Page.navigate', { url: `${APP}/admin/security` }, sessionId)
    await waitFor(sessionId, clickProbe('修改密码'), '安全设置页的修改密码按钮')
    await evaluate(sessionId, clickByText('修改密码'))
    await waitFor(
      sessionId,
      `document.querySelectorAll('input[type=password]').length >= 3`,
      '改密码表单展开',
    )
    await evaluate(sessionId, setPasswordInput(0, PASSWORD)) // 当前密码
    await evaluate(sessionId, setPasswordInput(1, NEW_PASSWORD)) // 新密码
    await evaluate(sessionId, setPasswordInput(2, NEW_PASSWORD)) // 确认新密码
    await evaluate(sessionId, clickByText('确认修改'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('密码已更新')`,
      '改密码成功提示',
    )
    console.log('步骤 37 修改密码：OK')

    // 38) 新密码生效、旧密码失效
    await evaluate(sessionId, clickByText('退出登录'))
    await waitFor(sessionId, `!!document.querySelector('.login__title')`, '登出')
    await evaluate(sessionId, clickByText('密码登录'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.section input[type=password]')`,
      '切换到密码登录',
    )
    await evaluate(sessionId, setPasswordInput(0, PASSWORD))
    await evaluate(sessionId, CLICK_SECTION_PRIMARY)
    await waitFor(sessionId, `!!document.querySelector('.alert')`, '旧密码被拒')
    console.log('步骤 38 旧密码失效：OK')

    await evaluate(sessionId, setPasswordInput(0, NEW_PASSWORD))
    await evaluate(sessionId, CLICK_SECTION_PRIMARY)
    await waitFor(sessionId, `document.body.innerText.includes('密码已通过')`, '新密码通过')
    await evaluate(sessionId, setInput('000000', await freshTotpCode(secret)))
    await evaluate(sessionId, clickByText('确认'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.shell') && !document.querySelector('.login__title')`,
      '用新密码登录成功',
    )
    console.log('步骤 39 新密码登录：OK')
    await checkAI({ sessionId, app: APP, send, evaluate, waitFor, setInputBySelector })

    // ---------- 后台页面截图（视觉验证）----------
    // 放在所有功能断言之后：截图只是采集证据，失败不应影响 E2E 的结论。
    try {
      mkdirSync(SHOT_DIR, { recursive: true })
      const shots = []
      for (const page of ADMIN_SHOTS) {
        if (page.width) {
          await send('Emulation.setDeviceMetricsOverride', { width: page.width, height: 960, deviceScaleFactor: 1, mobile: false }, sessionId)
        }
        await send('Page.navigate', { url: `${APP}${page.path}` }, sessionId)
        await sleep(1600)
        const probe = await evaluate(sessionId, SHOT_PROBE)
        const shot = await send(
          'Page.captureScreenshot',
          { format: 'png', captureBeyondViewport: false },
          sessionId,
        )
        if (page.width) await send('Emulation.clearDeviceMetricsOverride', {}, sessionId)
        writeFileSync(join(SHOT_DIR, `${page.name}.png`), Buffer.from(shot.data, 'base64'))
        shots.push({ ...page, ...probe })
      }
      writeFileSync(join(SHOT_DIR, 'report-admin.json'), JSON.stringify(shots, null, 2))
      console.log(`后台截图：OK（${shots.length} 页，已写入 ${SHOT_DIR}/）`)
    } catch (error) {
      console.log('后台截图：跳过（', error.message, '）')
    }

    console.log('RESULT: PASS')
  } finally {
    if (chrome.exitCode === null && chrome.signalCode === null) {
      const exited = new Promise(resolve => chrome.once('exit', resolve))
      chrome.kill()
      await exited
    }
    rmSync(profileDir, { recursive: true, force: true, maxRetries: 3 })
  }
}

/** 生成一个探测表达式：按钮存在且可点击。 */
function clickProbe(text) {
  return `[...document.querySelectorAll('button')].some((b) => b.textContent.includes(${JSON.stringify(
    text,
  )}))`
}

/**
 * 读取监考状态条上的切屏 / 失焦计数。
 *
 * 用数字而不是文案断言：无头浏览器自身就可能触发一次 blur，
 * 写死「1 次」会变成偶发失败。
 */
const READ_PROCTOR_COUNTERS = `(() => {
  const strip = document.querySelector('.proctor');
  if (!strip) return null;
  const text = strip.innerText;
  const pick = (label) => {
    const match = text.match(new RegExp(label + ' ([0-9]+) 次'));
    return match ? Number(match[1]) : 0;
  };
  return { tab: pick('切屏'), blur: pick('失焦') };
})()`

/**
 * 把 getDisplayMedia 换成必然拒绝。
 *
 * 无头 Chrome 没有屏幕可选，`getDisplayMedia` 会**既不 resolve 也不 reject**
 * （没有选源弹窗可点），状态会一直停在「准备中」，无法验证降级分支。
 * 因此显式替换成 NotAllowedError，确定性地走「考生拒绝授权」这条真实路径。
 */
const STUB_DISPLAY_MEDIA_REJECT = `(() => {
  Object.defineProperty(navigator.mediaDevices, 'getDisplayMedia', {
    configurable: true,
    value: () => Promise.reject(new DOMException('Permission denied', 'NotAllowedError')),
  });
  return true;
})()`

main().catch((error) => {
  console.error('RESULT: FAIL -', error.message)
  process.exitCode = 1
})
