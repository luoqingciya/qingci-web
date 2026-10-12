/**
 * 浏览器端认证全链路 E2E（Passkey + TOTP）。
 *
 * 通过 CDP 给无头 Chrome 装一个虚拟认证器（virtual authenticator），真实走完：
 *   创建账号 → 注册 Passkey → 绑定 TOTP → 拿到 8 组恢复码
 *   → 安全设置列出设备 → 登出 → Passkey 断言登录 → TOTP 第二因子 → 进入后台
 *
 * 验证的是 usePasskey.ts 的真实代码路径：base64url ↔ ArrayBuffer 转换、
 * navigator.credentials.create/get 的参数形状、以及回传后端的响应结构——
 * 这些无法用后端单测覆盖。
 *
 * 前置条件（缺一不可）：
 *   1. 后端已在 127.0.0.1:8000 运行，前端 dev server 已在 localhost:5173 运行；
 *   2. **数据库 users 表为空**（脚本走的是首次初始化流程）；
 *   3. 环境变量 CHROME 指向 Chrome 可执行文件。
 *
 * 用法：
 *   CHROME=/path/to/chrome node tests/e2e/auth-flow.mjs
 *
 * 注意：必须用 localhost 访问。RP_ID / RP_ORIGIN 配置为 localhost，
 * 用 127.0.0.1 访问时 rp.id 与 origin 不匹配，navigator.credentials 会抛 SecurityError。
 */
import { spawn } from 'node:child_process'
import { createHmac } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const CHROME = process.env.CHROME
// 必须用 localhost：RP_ID / RP_ORIGIN 配置为 localhost，
// 用 127.0.0.1 访问时 rp.id 与 origin 不匹配，navigator.credentials 会抛 SecurityError。
const APP = 'http://localhost:5173'
const PORT = 9333

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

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
    }, 20000)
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

/** 轮询等待页面满足条件。 */
async function waitFor(sessionId, expression, label, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    if (await evaluate(sessionId, expression)) return
    await sleep(200)
  }
  const text = await evaluate(sessionId, 'document.body.innerText.slice(0, 400)')
  throw new Error(`等待「${label}」超时，当前页面：${text}`)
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

async function main() {
  // 每次运行使用全新的浏览器 profile，避免残留 Cookie 影响「未登录」前置条件
  const profileDir = mkdtempSync(join(tmpdir(), 'qingci-e2e-'))
  const chrome = spawn(
    CHROME,
    [
      '--headless',
      '--disable-gpu',
      '--no-sandbox',
      `--remote-debugging-port=${PORT}`,
      `--user-data-dir=${profileDir}`,
      'about:blank',
    ],
    { stdio: 'ignore' },
  )

  try {
    // 等 CDP 端口就绪
    let version
    for (let i = 0; i < 40; i += 1) {
      try {
        const res = await fetch(`http://127.0.0.1:${PORT}/json/version`)
        version = await res.json()
        break
      } catch {
        await sleep(300)
      }
    }
    if (!version) throw new Error('无法连接 CDP')

    ws = new WebSocket(version.webSocketDebuggerUrl)
    await new Promise((resolve, reject) => {
      ws.addEventListener('open', resolve, { once: true })
      ws.addEventListener('error', reject, { once: true })
    })
    ws.addEventListener('message', (event) => {
      const msg = JSON.parse(event.data)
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

    // 1) 创建账号
    await evaluate(sessionId, setInput('qingci', 'e2etest'))
    await evaluate(sessionId, setInput('青瓷', '端到端测试'))
    await evaluate(sessionId, clickByText('创建账号'))
    await waitFor(sessionId, clickProbe('注册 Passkey'), '进入 Passkey 步骤')
    console.log('步骤 1 创建账号：OK')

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
    await evaluate(sessionId, setInput('000000', totpCode(secret)))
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
    console.log('步骤 4 恢复码数量：', codes.length, '示例：', codes[0])

    // 5) 进入安全设置并登出
    await send('Page.navigate', { url: `${APP}/admin/security` }, sessionId)
    await waitFor(
      sessionId,
      `document.body.innerText.includes('安全设置') && document.querySelectorAll('.device').length > 0`,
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

    // 6) Passkey 断言登录 + 第二因子
    await evaluate(sessionId, clickByText('使用 Passkey 登录'))
    await waitFor(
      sessionId,
      `document.body.innerText.includes('Passkey 已通过')`,
      '进入第二因子环节',
    )
    console.log('步骤 7 Passkey 断言登录：OK（需第二因子）')

    await evaluate(sessionId, setInput('000000', totpCode(secret)))
    await evaluate(sessionId, clickByText('确认'))
    await waitFor(
      sessionId,
      `!!document.querySelector('.shell') && !document.querySelector('.login__title')`,
      '第二因子通过并进入后台',
    )
    const finalPath = await evaluate(sessionId, 'location.pathname')
    console.log('步骤 8 TOTP 第二因子登录：OK（落在', finalPath, '）')
    console.log('RESULT: PASS')
  } finally {
    try {
      chrome.kill()
    } catch {
      /* 忽略 */
    }
  }
}

/** 生成一个探测表达式：按钮存在且可点击。 */
function clickProbe(text) {
  return `[...document.querySelectorAll('button')].some((b) => b.textContent.includes(${JSON.stringify(
    text,
  )}))`
}

main().catch((error) => {
  console.error('RESULT: FAIL -', error.message)
  process.exitCode = 1
})
