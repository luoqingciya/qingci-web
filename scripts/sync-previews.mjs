// The Rust gateway owns the UA list. Keep standalone frontend/server Docker builds self-contained.
import { readFileSync, writeFileSync } from 'node:fs'

const read = path => readFileSync(path, 'utf8')
const agents = read('backend/gateway/src/preview-agents.txt').trim()
if (!agents.split('|').every(name => /^[\w /-]+$/.test(name))) throw Error('预览代理名无效')
function sync(path, next) {
  if (process.argv.includes('--check')) {
    if (read(path) !== next) throw Error(path + ' 需要运行 node scripts/sync-previews.mjs')
  } else writeFileSync(path, next)
}

sync('frontend/preview-agents.json', JSON.stringify(agents) + '\n')
for (const path of ['deploy/allinone/qingci-locations.conf', 'deploy/openresty/qingci-locations.conf', 'deploy/docker/default.conf']) {
  const old = read(path)
  const pattern = /^([ \t]*)# BEGIN qingci preview routes\n[\s\S]*?^[ \t]*# END qingci preview routes$/m
  if (!pattern.test(old)) throw Error('未找到预览规则 ' + path)
  sync(path, old.replace(pattern, (_, pad) => [
    '# BEGIN qingci preview routes',
    'set $qc_page_agent "$uri|$http_user_agent";',
    'if ($qc_page_agent ~* "^/(?:[^./|]+/?|(?:archive|moment)/[0-9]+/?)?[|].*(' + agents + ')") {',
    '    rewrite ^ /social-card/_/meta? last;',
    '}',
    'set $qc_post "$host|$uri";',
    'if ($qc_post ~* "^blog[.][^|]+[|]/[^./|]+/?$") {',
    '    rewrite ^ /social-card/_/resolve? last;',
    '}',
    '# END qingci preview routes',
  ].map(line => pad + line).join('\n')))
}
