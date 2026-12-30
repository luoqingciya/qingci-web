/** 首页模块 API（规划书 7.3）。 */
import type { PlatformModules } from './platform'
import { http } from './client'
import type { AboutContent, SiteConfig, SiteConfigUpdate } from './types/home'

export function fetchBootstrap() {
  return http.get<{ config: SiteConfig; modules: PlatformModules }>('/home/bootstrap')
}

export function fetchSiteConfig(): Promise<SiteConfig> {
  return http.get<SiteConfig>('/home/config')
}

export function fetchAbout(): Promise<AboutContent> {
  return http.get<AboutContent>('/home/about')
}

export function updateSiteConfig(payload: SiteConfigUpdate): Promise<SiteConfig> {
  return http.put<SiteConfig>('/home/config', payload)
}
