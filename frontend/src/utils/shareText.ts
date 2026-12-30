export type CopyFormat = 'url' | 'markdown' | 'title'
export function shareText(format: CopyFormat, { title, url }: { title: string; url: string }) {
  const text = title.replace(/\s+/g, ' ').trim()
  if (format === 'markdown') return '[' + text.replace(/[\\[\]_*`]/g, '\\$&') + '](<' + url + '>)'
  if (format === 'title') return text + '\n' + url
  return url
}
