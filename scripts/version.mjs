// Keep the version baked into the binaries, footer and offline installer in sync.
// No npm install or Rust toolchain is required for the packaging job.
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('..', import.meta.url)))
const read = path => readFileSync(path, 'utf8')
const [command = '--check', requested, ...extra] = process.argv.slice(2)
const writing = command === '--set'
const stable = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/
if ((!writing && command !== '--check') || extra.length || (writing && !stable.test(requested))) {
  console.error('用法：node scripts/version.mjs [--check [vX.Y.Z] | --set vX.Y.Z]')
  process.exit(2)
}

const workspace = 'backend/Cargo.toml'
const version = read(workspace).match(/^version = "([^"]+)"$/m)?.[1]
if (!stable.test('v' + version)) throw new Error('无法识别 backend/Cargo.toml 中的版本')
const tag = writing ? requested : 'v' + version
const number = tag.slice(1)
const updates = new Map()

function sync(path, replace) {
  const before = read(path)
  const after = replace(before)
  if (before !== after) updates.set(path, after)
}

sync(workspace, text => text.replace(/^version = ".*"$/m, 'version = "' + number + '"'))
sync('backend/Cargo.lock', text => {
  for (const name of ['qingci-gateway', 'qingci_accel']) {
    const pattern = new RegExp('^name = "' + name + '"\\nversion = "[^"]+"$', 'm')
    if (!pattern.test(text)) throw new Error('Cargo.lock 中缺少 ' + name)
    text = text.replace(pattern, 'name = "' + name + '"\nversion = "' + number + '"')
  }
  return text
})
for (const file of ['frontend/package.json', 'frontend/package-lock.json']) {
  sync(file, text => {
    const pkg = JSON.parse(text)
    const lock = file.endsWith('-lock.json')
    if (pkg.version === number && (!lock || pkg.packages[''].version === number)) return text
    pkg.version = number
    if (lock) pkg.packages[''].version = number
    return JSON.stringify(pkg, null, 2) + '\n'
  })
}
for (const [path, pattern] of [
  ['.env.example', /(?<=^IMAGE_TAG=)v[\d.]+$/gm],
  ['allinone-manage.sh', /(?<=else release_tag=)v[\d.]+/g],
  ['docker-setup.sh', /(?<=^release_tag=)v[\d.]+/gm],
  ['docker-compose.yml', /(?<=qingci-web-)v[\d.]+/g],
  ['docs/deploy-guide.md', /(?<=示例使用 |qingci-web-|^version=)v[\d.]+/gm],
]) {
  sync(path, text => {
    if (!text.match(pattern)) throw new Error('找不到版本字段，请检查 ' + path)
    return text.replace(pattern, tag)
  })
}

if (writing) {
  for (const [path, text] of updates) writeFileSync(path, text)
  console.log('已同步 %s 到 %d 个文件。请单独编写 docs/release-notes.md。', tag, updates.size)
} else {
  const errors = [...updates.keys()]
  const prerelease = requested?.startsWith(tag + '-') &&
    /^[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*$/.test(requested.slice(tag.length + 1))
  if (requested && requested !== tag && !prerelease) {
    errors.push('Git 标签 ' + requested)
  }
  if (read('docs/release-notes.md').match(/^## (\S+)/)?.[1] !== tag) errors.push('docs/release-notes.md')
  if (errors.length) {
    console.error('以下文件或标签与 %s 不一致\n%s', tag, errors.join('\n'))
    process.exitCode = 1
  } else console.log('版本一致 %s', tag)
}
