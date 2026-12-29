// 只比较即将提交的字段，允许调用方提交局部配置。
export function changedKeys(before: Record<string, unknown>, after: Record<string, unknown>) {
  return Object.keys(after).filter(key => before[key] !== after[key]
    && JSON.stringify(before[key]) !== JSON.stringify(after[key]))
}
