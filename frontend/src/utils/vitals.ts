import { onCLS, onINP, onLCP } from 'web-vitals'
import { API_BASE } from '../api/client'

// Public pages only. No location, referrer, credentials, identifiers or DOM data.
export function collectVitals() {
  const send = (metric: 'lcp' | 'inp' | 'cls' | 'asset', value: number) => {
    if (!Number.isFinite(value) || value < 0) return
    void fetch(API_BASE + '/analytics/vitals', {
      method: 'POST', credentials: 'omit', keepalive: true, referrerPolicy: 'no-referrer',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ metric, value: Math.min(120000, Math.round(value)) }),
    }).catch(() => {})
  }
  onLCP(e => send('lcp', e.value))
  onCLS(e => send('cls', e.value * 1000))
  onINP(e => send('inp', e.value))
  let errors = 0
  window.addEventListener('error', event => {
    if (errors >= 3 || !(event.target instanceof HTMLScriptElement || event.target instanceof HTMLImageElement ||
      event.target instanceof HTMLLinkElement)) return
    errors++
    send('asset', 1)
  }, true)
}
