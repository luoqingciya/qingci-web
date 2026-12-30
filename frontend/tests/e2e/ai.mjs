import { createServer } from 'node:http'
import { once } from 'node:events'
import { execFile } from 'node:child_process'
import { readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { tmpdir } from 'node:os'

async function checkClient(token, base) {
  const home = join(tmpdir(), 'ai-cli')
  for (const name of ['Cargo.toml', 'Cargo.lock', 'main.rs', 'install.sh', 'install.ps1']) {
    const res = await fetch(base + '/client/' + name)
    const path = '../backend/gateway/client/' + (name === 'main.rs' ? 'src/' : '') + name
    if (!res.ok || (await res.text()) !== await readFile(path, 'utf8')) throw new Error('CLI 源码校验失败 ' + name)
  }
  const binary = process.env.QINGCI_TEST_AI_CLI
  if (!binary) return
  const exec = (args, input = '') => new Promise((resolve, reject) => {
    const child = execFile(binary, args, {
      env: { ...process.env, AIGW_HOME: home, AIGW_URL: base, AIGW_API_KEY: token, AIGW_MODEL: 'demo' },
      timeout: 10000,
    }, (error, output) => error ? reject(error) : resolve(output.trim()))
    child.stdin.end(input)
  })
  if (!(await exec(['ls'])).includes('demo')) throw new Error('CLI 模型列表异常')
  const path = join(home, 'sample.pdf')
  await writeFile(path, '%PDF-1.4')
  if (await exec(['@demo', '-f', path], '附件和管道') !== '本地模型已连接') throw new Error('CLI 流式回答异常')
  if (await exec(['-c', '继续']) !== '本地模型已连接') throw new Error('CLI 续聊异常')
}

// Exercise both auth paths against a local fake upstream. No external inference traffic.
export async function checkAI({ sessionId, app, send, evaluate, waitFor, setInputBySelector }) {
  let attachment = false
  let continuation = false
  const mock = createServer((req, res) => {
    if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'local-model' }] }))
    if (req.url !== '/v1/chat/completions') { res.writeHead(404); res.end(); return }
    let input = ''
    req.on('data', b => { input += b })
    req.on('end', () => {
      const body = JSON.parse(input)
      const current = body.messages.at(-1)?.content
      if (Array.isArray(current)) {
        if (current.some(c => c.type === 'file') && current.some(c => c.text === '附件和管道')) attachment = true
        if (current.some(c => c.text === '继续') && body.messages[1]?.content === '本地模型已连接') continuation = true
      }
      if (!body.stream || body.model !== 'local-model') { res.writeHead(400); res.end(); return }
      res.setHeader('Content-Type', 'text/event-stream')
      res.write('data: ' + JSON.stringify({ choices: [{ delta: { content: '本地' } }] }) + '\n\n')
      res.end('data: ' + JSON.stringify({ choices: [{ delta: { content: '模型已连接' } }] }) + '\n\ndata: [DONE]\n\n')
    })
  })
  mock.listen(0, '127.0.0.1')
  await once(mock, 'listening')
  const evaluateHere = expression => evaluate(sessionId, expression)
  const wait = (expr, title) => waitFor(sessionId, expr, title)
  const click = (text, scope = '') => wait(`(() => {
    const b = [...document.querySelectorAll('${scope} button')].find(b=>b.textContent.trim()===${JSON.stringify(text)} && !b.disabled)
    if(!b) return false
    b.click(); return true
  })()`, text)
  const input = (selector, value) => wait(setInputBySelector(selector, value), selector)
  const navigate = path => send('Page.navigate', { url: app + path }, sessionId)
  const checkWidth = async () => {
    await wait('document.documentElement.scrollWidth <= innerWidth + 1', 'AI 网关无横向溢出')
  }
  const ask = async () => {
    await wait('!!document.querySelector("textarea[aria-label=输入消息]")', '对话输入框')
    await evaluateHere(`(() => {
      const q = document.querySelector('textarea[aria-label=输入消息]')
      q.value='确认网关';q.dispatchEvent(new Event('input',{bubbles:true}))
    })()`)
    await click('发送', '.composer')
    await wait("document.querySelector('.answer')?.textContent.includes('本地模型已连接')", '流式 Markdown 回答')
    await checkWidth()
  }
  try {
    await navigate('/admin/ai-gateway')
    await click('添加上游', '.toolbar')
    await click('Ollama', 'dialog')
    await input('dialog input[type=url]', 'http://127.0.0.1:' + mock.address().port + '/v1')
    await click('保存', 'dialog')
    await click('测连通', '.item')
    await wait("document.body.innerText.includes('local-model')", '读取模型样例')
    await click('模型路由', '.form-tabs')
    await click('添加路由', '.toolbar')
    await input('dialog input[maxlength="80"]', 'demo')
    await input('dialog input[maxlength="160"]', 'local-model')
    await click('保存', 'dialog')
    await wait("document.querySelector('.item')?.textContent.includes('demo')", '默认路由')
    await click('对话测试', '.form-tabs')
    await ask()
    await send('Emulation.setDeviceMetricsOverride', { width: 375, height: 812, deviceScaleFactor: 1, mobile: true }, sessionId)
    await click('访问密钥', '.form-tabs')
    await click('生成密钥', '.toolbar')
    await input('dialog input[maxlength="80"]', 'browser-test')
    await checkWidth()
    await click('生成密钥', 'dialog')
    await click('显示', 'dialog')
    const token = await evaluateHere("document.querySelector('dialog pre code').textContent")
    if (!token?.startsWith('gw-')) throw new Error('未生成设备密钥')
    await navigate('/chat')
    await input('.signin input[type=password]', token)
    await click('开始对话', '.signin')
    await ask()
    await checkClient(token, app + '/api/v1/ai')
    if (process.env.QINGCI_TEST_AI_CLI && !(attachment && continuation)) throw new Error('未收到预期的附件和对话历史')
    console.log('步骤 40 AI 网关、管理对话、手机端密钥对话及客户端：OK')
  } finally {
    mock.close()
    mock.closeAllConnections()
    await send('Emulation.clearDeviceMetricsOverride', {}, sessionId)
  }
}
