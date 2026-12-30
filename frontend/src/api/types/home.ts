export interface SocialLink {
  name: string
  url: string
}

export type HomeWidget = 'clock' | 'quote' | 'random'

/** 外观设置（规划书未定义，属视觉改版新增）。 */
export interface SiteTheme {
  /** 背景图；留空则用内置的夜空渐变 */
  background_image: string | null
  /** 背景图模糊半径（px） */
  background_blur: number
  /** 遮罩浓度（%），越高前景文字越清楚 */
  background_dim: number
  /** 背景是否固定（滚动时不动） */
  background_fixed: boolean
  /** 旧配置无此键时显示全部，空数组表示全部关闭。 */
  home_widgets?: HomeWidget[]
  /** 主色 #RRGGBB；留空用默认樱粉 */
  accent: string | null
  /** 副色 #RRGGBB，用于渐变 */
  accent_secondary: string | null
}

export interface SharingDefaults {
  title_template: string
  summary: string
  cover: string
}

export interface SiteConfig {
  sharing?: SharingDefaults
  site_name: string
  tagline: string | null
  /** 站点图标（favicon）：站内路径或完整 URL；留空用内置默认 */
  favicon: string | null
  hero_images: string[]
  footer_text: string | null
  social_links: SocialLink[]
  theme: SiteTheme
  icp_enabled: boolean
  icp_number: string | null
  icp_link: string | null
  police_enabled: boolean
  police_number: string | null
  police_link: string | null
  police_icon: string | null
  updated_at: string | null
}

/** 关于页内容（对应 GET /api/v1/home/about 的 data）。 */
export interface AboutContent {
  about_content: string
  updated_at: string | null
}

/** 站点配置的可更新字段。 */
export type SiteConfigUpdate = Partial<Omit<SiteConfig, 'updated_at' | 'sharing'>>
