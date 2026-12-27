import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { API_PREFIX } from './src/api/base.ts'

const gateway = { target: 'http://127.0.0.1:8001', changeOrigin: false }

// 开发环境与线上保持同一分流规则，保留原始 Host 供 Rust 同源校验。
// /uploads 一并代理，便于本地直接预览封面图与抓拍图。
export default defineConfig({
  plugins: [vue()],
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
          if (
            id.includes('markdown-it') ||
            id.includes('highlight.js') ||
            id.includes('dompurify')
          ) {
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
