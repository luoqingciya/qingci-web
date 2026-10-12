import { describe, expect, it } from 'vitest'

import {
  FIRST_SNAPSHOT_DELAY_MS,
  HEARTBEAT_INTERVAL_MS,
  SNAPSHOT_HEIGHT,
  SNAPSHOT_LIMIT,
  SNAPSHOT_MAX_INTERVAL_MS,
  SNAPSHOT_MIN_INTERVAL_MS,
  SNAPSHOT_WIDTH,
  TAB_HIDDEN_CAPTURE_DELAY_MS,
  collectClientInfo,
  fitRect,
  nextSnapshotDelay,
} from './useProctor'

const CHROME_WINDOWS =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36'
const SAFARI_IPHONE =
  'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1'

describe('监控节奏常量', () => {
  it('与规划书 11.5 一致', () => {
    expect(HEARTBEAT_INTERVAL_MS).toBe(15_000)
    expect(FIRST_SNAPSHOT_DELAY_MS).toBe(30_000)
    expect(SNAPSHOT_MIN_INTERVAL_MS).toBe(60_000)
    expect(SNAPSHOT_MAX_INTERVAL_MS).toBe(180_000)
    expect(TAB_HIDDEN_CAPTURE_DELAY_MS).toBe(3_000)
    expect(SNAPSHOT_LIMIT).toBe(30)
  })

  it('抓拍画布为 640×360', () => {
    expect(SNAPSHOT_WIDTH).toBe(640)
    expect(SNAPSHOT_HEIGHT).toBe(360)
  })
})

describe('nextSnapshotDelay', () => {
  it('落在 60–180 秒区间内', () => {
    for (const value of [0, 0.25, 0.5, 0.75, 1]) {
      const delay = nextSnapshotDelay(() => value)
      expect(delay).toBeGreaterThanOrEqual(SNAPSHOT_MIN_INTERVAL_MS)
      expect(delay).toBeLessThanOrEqual(SNAPSHOT_MAX_INTERVAL_MS)
    }
  })

  it('区间端点正确', () => {
    expect(nextSnapshotDelay(() => 0)).toBe(SNAPSHOT_MIN_INTERVAL_MS)
    expect(nextSnapshotDelay(() => 1)).toBe(SNAPSHOT_MAX_INTERVAL_MS)
  })
})

describe('fitRect', () => {
  it('16:9 源正好铺满，不留边', () => {
    expect(fitRect(1920, 1080)).toEqual({ x: 0, y: 0, width: 640, height: 360 })
  })

  it('更宽的源上下留黑边', () => {
    // 21:9 超宽屏：按宽度贴合，高度不足 360
    const rect = fitRect(2560, 1080)
    expect(rect.width).toBe(640)
    expect(rect.height).toBe(270)
    expect(rect.x).toBe(0)
    expect(rect.y).toBe(45)
  })

  it('更高的源左右留黑边', () => {
    // 竖屏：按高度贴合，宽度不足 640
    const rect = fitRect(1080, 1920)
    expect(rect.height).toBe(360)
    expect(rect.width).toBe(203)
    expect(rect.y).toBe(0)
    expect(rect.x).toBe(219)
  })

  it('小源也归一化到目标框：所有抓拍尺寸一致', () => {
    // 抓拍统一成 640×360 便于面板整齐排列；窗口共享可能只有 320×180
    expect(fitRect(320, 180)).toEqual({ x: 0, y: 0, width: 640, height: 360 })
  })

  it('尺寸未知时退化为铺满，不产生 0 宽高', () => {
    expect(fitRect(0, 0)).toEqual({ x: 0, y: 0, width: 640, height: 360 })
  })
})

describe('collectClientInfo', () => {
  it('解析 Windows Chrome 并补上 desktop 设备类型', () => {
    const info = collectClientInfo('tok-1', CHROME_WINDOWS)

    expect(info.submission_token).toBe('tok-1')
    expect(info.os_name).toBe('Windows')
    expect(info.os_version).toBe('10')
    expect(info.browser_name).toBe('Chrome')
    expect(info.browser_version).toBe('131.0.0.0')
    // ua-parser 对桌面端不给 device.type，按规划书 11.6 补成 desktop
    expect(info.device_type).toBe('desktop')
    expect(info.user_agent).toBe(CHROME_WINDOWS)
  })

  it('识别移动端设备类型', () => {
    const info = collectClientInfo('tok-2', SAFARI_IPHONE)

    expect(info.os_name).toBe('iOS')
    expect(info.device_type).toBe('mobile')
  })

  it('时区与语言可空但字段存在', () => {
    const info = collectClientInfo('tok-3', CHROME_WINDOWS)

    expect(info).toHaveProperty('timezone')
    expect(info).toHaveProperty('language')
    expect(info).toHaveProperty('fingerprint')
    expect(info).toHaveProperty('pixel_ratio')
  })

  it('空 UA 不抛错', () => {
    const info = collectClientInfo('tok-4', '')

    expect(info.submission_token).toBe('tok-4')
    expect(info.user_agent).toBeNull()
  })
})
