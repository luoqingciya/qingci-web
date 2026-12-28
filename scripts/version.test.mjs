import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'

test('同步版本不覆盖发版说明，拦截错误标签及版本漂移', t => {
  const root = mkdtempSync(join(tmpdir(), 'qingci-version-'))
  t.after(() => rmSync(root, { recursive: true }))
  for (const path of [
    'scripts/version.mjs', 'backend/Cargo.toml', 'backend/Cargo.lock',
    'frontend/package.json', 'frontend/package-lock.json', '.env.example',
    'allinone-manage.sh', 'docker-setup.sh', 'docker-compose.yml',
    'docs/release-notes.md', 'docs/deploy-guide.md',
  ]) {
    cpSync(new URL('../' + path, import.meta.url), join(root, path))
  }
  const read = file => readFileSync(join(root, file), 'utf8')
  const run = (...args) => spawnSync(process.execPath, ['scripts/version.mjs', ...args], {
    cwd: root, encoding: 'utf8',
  })
  const notes = read('docs/release-notes.md')
  assert.equal(run('--set', 'v1.2').status, 2)
  assert.equal(run('--set', 'v91.2.3').status, 0)
  assert.equal(read('docs/release-notes.md'), notes)
  assert.match(run('--check').stderr, /release-notes/)
  assert.equal(JSON.parse(read('frontend/package-lock.json')).packages[''].version, '91.2.3')
  assert.match(read('backend/Cargo.lock'), /name = "qingci-gateway"\nversion = "91\.2\.3"/)
  assert.match(read('.env.example'), /^IMAGE_TAG=v91\.2\.3$/m)
  writeFileSync(join(root, 'docs/release-notes.md'), '## v91.2.3 · Test\n')
  assert.equal(run('--check', 'v91.2.3').status, 0)
  assert.equal(run('--check', 'v91.2.3-rc.1').status, 0)
  assert.equal(run('--check', 'v91.2.3-').status, 1)
  assert.equal(run('--check', 'v91.2.4').status, 1)
  writeFileSync(join(root, '.env.example'), 'IMAGE_TAG=v91.2.2\n')
  const result = run('--check')
  assert.equal(result.status, 1)
  assert.match(result.stderr, /\.env\.example/)
  assert.equal(read('.env.example'), 'IMAGE_TAG=v91.2.2\n')
})
