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
  // Derive internal routing from the same public paths in all three layouts.
  const outside = path.includes('openresty')
  const upstream = path.includes('/docker/') ? '$api_host' : '127.0.0.1'
  const guard = outside ? '/opt/qingci-web/deploy/openresty/qingci-' : '/etc/nginx/snippets/'
  const root = outside ? '    root /opt/qingci-web/frontend/dist;' : undefined
  const edge = /^([ \t]*)# BEGIN qingci edge\n[\s\S]*?^[ \t]*# END qingci edge$/m
  if (!edge.test(old)) throw Error('未找到网关配置 ' + path)
  const next = old.replace(edge, (_, pad) => [
    '# BEGIN qingci edge',
    'location = /qc-entry.html {',
    root,
    '    internal;',
    '    access_log off;',
    '}',
    'location = /social-card/_/page {',
    root,
    '    internal;',
    '    ssi on;',
    '    proxy_intercept_errors on;',
    '    error_page 500 502 503 504 = /index.html;',
    '    proxy_pass http://' + upstream + ':8001/social-card/_/page;',
    '    proxy_set_header Host $http_host;',
    '    proxy_set_header X-Real-IP $remote_addr;',
    '    proxy_set_header X-Forwarded-For $remote_addr;',
    '    proxy_set_header X-Qingci-Page $request_uri;',
    '    proxy_set_header Accept-Encoding "";',
    '    proxy_set_header Cookie "";',
    '    proxy_set_header Authorization "";',
    outside ? '    include ' + guard + 'base-headers.conf;' : '    include ' + guard + 'security-headers.conf;',
    outside ? '    set $qc_camera "";' : undefined,
    outside ? '    if ($host = www.example.com) { set $qc_camera self; }' : undefined,
    outside ? '    add_header Permissions-Policy "geolocation=(), microphone=(), camera=($qc_camera), payment=(), usb=()" always;' : undefined,
    '    include ' + guard + 'csp.conf;',
    '}',
    '# END qingci edge',
  ].filter(Boolean).map(line => pad + line).join('\n'))
  sync(path, next.replace(pattern, (_, pad) => [
    '# BEGIN qingci preview routes',
    'set $qc_page_agent "$uri|$http_user_agent";',
    'if ($qc_page_agent ~* "^/(?:[^./|]+/?|(?:archive|moment)/[0-9]+/?)?[|].*(' + agents + ')") {',
    '    rewrite ^ /social-card/_/meta? last;',
    '}',
    'set $qc_post "$host|$uri";',
    'if ($qc_post ~* "^(?!admin[.]|exam[.])[^|]+[|]/(?:about|portal|cube|archive(?:/[0-9]+)?|moment/[0-9]+)?/?$") {',
    '    rewrite ^ /social-card/_/page? last;',
    '}',
    'if ($qc_post ~* "^blog[.][^|]+[|]/[^./|]+/?$") {',
    '    rewrite ^ /social-card/_/page? last;',
    '}',
    '# END qingci preview routes',
  ].map(line => pad + line).join('\n')))
}
