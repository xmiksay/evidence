import { onBeforeUnmount } from 'vue'

export function fmtDateTime(s: string | null | undefined): string {
  if (!s) return '–'
  const d = new Date(s)
  return isNaN(d.getTime()) ? s : d.toLocaleString('cs-CZ')
}

export function fmtDate(s: string | null | undefined): string {
  if (!s) return '–'
  const d = new Date(s)
  return isNaN(d.getTime()) ? s : d.toLocaleDateString('cs-CZ')
}

/** Debounced callback, cancelled on unmount. */
export function useDebounce<A extends unknown[]>(fn: (...a: A) => void, ms: number) {
  let t: ReturnType<typeof setTimeout> | undefined
  onBeforeUnmount(() => clearTimeout(t))
  return (...a: A) => {
    clearTimeout(t)
    t = setTimeout(() => fn(...a), ms)
  }
}

/** Opens HTML in a new window. Call `prepareWindow()` synchronously in the click handler
 *  (to avoid popup blockers), then `fill` it once the content arrives. */
export function prepareWindow(): Window | null {
  const w = window.open('', '_blank')
  if (w) {
    w.document.write('<!doctype html><title>Načítání…</title><p style="font-family:sans-serif">Načítání…</p>')
  }
  return w
}

export function fillWindow(w: Window | null, html: string) {
  if (!w) {
    const blob = new Blob([html], { type: 'text/html' })
    window.open(URL.createObjectURL(blob), '_blank')
    return
  }
  w.document.open()
  w.document.write(html)
  w.document.close()
}

/** Saves a downloaded file in the browser. */
export function saveFile(f: { blob: Blob; filename: string }) {
  const url = URL.createObjectURL(f.blob)
  const a = document.createElement('a')
  a.href = url
  a.download = f.filename
  document.body.appendChild(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 10_000)
}

export function confirmAction(msg: string): boolean {
  return window.confirm(msg)
}

export const ROLE_LABELS = { viewer: 'Čtenář', editor: 'Editor', admin: 'Správce' } as const

export function fmtSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ['kB', 'MB', 'GB']
  let v = bytes / 1024
  let i = 0
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${v.toLocaleString('cs-CZ', { maximumFractionDigits: v < 10 ? 1 : 0 })} ${units[i]}`
}
