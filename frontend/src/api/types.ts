/** 与后端统一响应格式对应的类型定义。 */

export interface SocialLink {
  name: string
  url: string
}

/** 站点配置公开视图（对应 GET /api/home/config 的 data）。 */
export interface SiteConfig {
  site_name: string
  tagline: string | null
  hero_images: string[]
  footer_text: string | null
  social_links: SocialLink[]
  icp_enabled: boolean
  icp_number: string | null
  icp_link: string | null
  police_enabled: boolean
  police_number: string | null
  police_link: string | null
  police_icon: string | null
  updated_at: string | null
}

/** 关于页内容（对应 GET /api/home/about 的 data）。 */
export interface AboutContent {
  about_content: string
  updated_at: string | null
}

/** 站点配置的可更新字段。 */
export type SiteConfigUpdate = Partial<
  Omit<SiteConfig, 'updated_at'>
>
