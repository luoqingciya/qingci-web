import { readFile, writeFile } from 'node:fs/promises'
import agents from './preview-agents.json' with { type: 'json' }
import { join } from 'node:path'
import { promisify } from 'node:util'
import { gzip } from 'node:zlib'
import { defineConfig, type Plugin } from 'vite'
import vue from '@vitejs/plugin-vue'
import { API_PREFIX } from './src/api/base.ts'

const gateway = { target: 'http://127.0.0.1:8001', changeOrigin: false }
const compress = promisify(gzip)

// 对应三个部署模板的分享预览分流，本地用 /blog 和 /share 代替子域。
function socialPreview(): Plugin {
  const previewAgent = new RegExp(agents, 'i')
  const publicPath = /^\/(?:about|portal|cube|share(?:\/moment\/\d+)?|blog(?:\/(?:[^./]+|archive\/\d+))?)?\/?$/
  return {
    name: 'qingci-social-preview',
    configureServer(server) {
      server.middlewares.use(async (req, res, next) => {
        const page = req.url || '/'
        const path = page.split('?')[0]!
        delete req.headers['x-qingci-page']
        if (path.startsWith('/social-card/_/')) {
          res.statusCode = 404
          res.end()
          return
        }
        if (publicPath.test(path) && previewAgent.test(req.headers['user-agent'] || '')) {
          delete req.headers.cookie
          delete req.headers.authorization
          req.headers['x-qingci-page'] = page
          req.url = '/social-card/_/meta'
        } else if (/^\/blog\/[^./]+\/?$/.test(path)) {
          try {
            const result = await fetch(gateway.target + '/social-card/_/resolve', {
              headers: { host: req.headers.host || 'localhost', 'x-qingci-page': page },
              redirect: 'manual', signal: AbortSignal.timeout(2000),
            })
            const target = result.headers.get('location')
            await result.body?.cancel()
            if (result.status === 301 && target) {
              res.writeHead(301, { location: target, 'cache-control': 'no-store', vary: 'User-Agent' })
              res.end()
              return
            }
          } catch { /* 后端离线时保留本地 SPA */ }
        }
        next()
      })
    },
  }
}

// 只压缩最终落盘的静态产物。保留原件供不接受 gzip 的客户端使用。
function precompressAssets(): Plugin {
  return {
    name: 'qingci-precompress-assets',
    apply: 'build',
    async writeBundle({ dir }, bundle) {
      if (!dir) return
      // Rust owns the public metadata. The web image owns its hashed entry
      // files, including preloads. SSI combines them without another request.
      const html = await readFile(join(dir, 'index.html'), 'utf8')
      const entries = html.match(/(?:<script type="module"[^>]*><\/script>|<link rel="(?:modulepreload|stylesheet)"[^>]*>)/g)
      if (!entries?.some(line => line.startsWith('<script')) || !entries.some(line => line.includes('stylesheet'))) {
        throw new Error('构建缺少入口脚本或样式')
      }
      await writeFile(join(dir, 'qc-entry.html'), entries.join('\n'))
      await Promise.all(Object.keys(bundle).map(async (name) => {
        if (!/^assets\/[^/]+\.(?:css|js|svg|wasm)$/.test(name)) return
        const file = join(dir, name)
        const source = await readFile(file)
        if (source.length < 1024) return
        const compressed = await compress(source, { level: 9 })
        if (compressed.length < source.length) await writeFile(file + '.gz', compressed)
      }))
    },
  }
}

// 开发环境与线上保持同一分流规则，保留原始 Host 供 Rust 同源校验。
// /uploads 一并代理，便于本地直接预览封面图与抓拍图。
export default defineConfig({
  plugins: [vue(), socialPreview(), precompressAssets()],
  server: {
    // 显式绑定 IPv4 回环：Vite 默认只监听 [::1]，会导致 127.0.0.1:5173 不可达，
    // 而 WebAuthn 的 RP_ORIGIN 固定为 http://localhost:5173，两种写法都必须能通。
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    proxy: {
      '^/(sitemap\\.xml|feed\\.xml|robots\\.txt|social-card/)': gateway,
      [`${API_PREFIX}/shell/ws`]: { ...gateway, ws: true },
      '/s/': gateway,
      '/go/': gateway,
      [`${API_PREFIX}/`]: gateway,
      // 旧路径和未知版本直接返回 404，避免回落到 SPA 的 index.html。
      '^/api(?:/|[?]|$)': { ws: true, bypass: () => false },
      '/uploads': gateway,
    },
  },
  build: {
    outDir: 'dist',
    sourcemap: false,
    chunkSizeWarningLimit: 800,
    // 手动分包：框架与重组件各自成块，改业务代码不再击穿 vendor 的长期缓存；
    // 同时让「按子域名分发路由」的各入口只下载自己用得到的库。
    rollupOptions: {
      output: {
        // 手动分包：框架与重组件各自成块，改业务代码不再击穿 vendor 的长期缓存
        manualChunks(id: string) {
          // 启动时总会用到的请求模块合并为一个文件。
          if (/\/src\/api\/(client|home)\.ts$/.test(id)) return 'site-api'
          if (!id.includes('node_modules')) return undefined
          if (id.includes('@xterm/')) return 'vendor-xterm'
          if (id.includes('echarts') || id.includes('zrender')) return 'vendor-echarts'
          // 搜索结果只需要清洗高亮文本，无需连带下载 Markdown 解析器和代码高亮。
          if (id.includes('dompurify')) return 'vendor-sanitize'
          if (id.includes('markdown-it') || id.includes('highlight.js')) {
            return 'vendor-markdown'
          }
          if (id.includes('axios')) return 'vendor-http'
          // 首页图标和公共绘制函数合并，后台专用图标仍按路由加载。
          if (id.includes('@lucide/')) {
            if (!id.includes('/icons/') || /\/(arrow-down|arrow-right|arrow-up-right|book-open|compass|messages-square|chevron-down)\.mjs$/.test(id)) {
              return 'vendor-vue'
            }
            return undefined
          }
          if (id.includes('/vue/') || id.includes('/@vue/') || id.includes('/vue-router/') || id.includes('/pinia/')) return 'vendor-vue'
          return undefined
        },
      },
    },
  },
})
