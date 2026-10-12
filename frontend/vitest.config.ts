import { defineConfig } from 'vitest/config'

// 前端单测（规划书 17.1）：覆盖关键 composable 与工具函数。
// 这里只跑纯函数逻辑，不需要 DOM 环境；涉及 DOM 的行为由浏览器端冒烟验证覆盖。
export default defineConfig({
  test: {
    environment: 'node',
    include: ['src/**/*.test.ts'],
    reporters: 'dot',
  },
})
