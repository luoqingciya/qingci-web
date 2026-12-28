export const settingsSections = [
  { key: 'general', label: '基础与品牌', short: '品牌', keywords: '站点名称 签名 副标题 图标 favicon', fields: ['site_name', 'tagline', 'favicon'] },
  { key: 'appearance', label: '外观与主题', short: '主题', keywords: '全局背景 主色调 强调色', fields: ['theme'] },
  { key: 'home', label: '首页布局', short: '首页', keywords: '首页模式 挂件 轮播图', fields: ['home_mode', 'home_widgets', 'hero_images'] },
  { key: 'about', label: '关于页', short: '关于', keywords: '关于我 Markdown', fields: ['about_content'] },
  { key: 'footer', label: '页脚与备案', short: '页脚', keywords: '页脚文案 社交链接 ICP 公安备案', fields: ['footer_text', 'social_links', 'icp', 'police'] },
  { key: 'modules', label: '平台模块', short: '模块', keywords: '模块开关', fields: ['modules'] },
] as const

export type SettingsTab = (typeof settingsSections)[number]['key']

export function settingsTab(value: unknown): SettingsTab {
  if (value === 'compliance') return 'footer'
  return settingsSections.find(tab => tab.key === value)?.key ?? 'general'
}
