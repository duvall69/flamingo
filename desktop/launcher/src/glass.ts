/** The glass behind the rail and the panel: Windows blurs what is behind them, in the shapes the page gives it. */
import { invoke } from '@tauri-apps/api/core'

let watch: ResizeObserver | undefined
let last = ''

async function place(frame: HTMLElement): Promise<void> {
  const rail = frame.querySelector<HTMLElement>('.rail')?.getBoundingClientRect()
  if (!rail) return
  const all = frame.getBoundingClientRect()
  // The panel fills what the first column leaves, as far from the edges as the rail.
  const first = Number.parseFloat(getComputedStyle(frame).gridTemplateColumns) * (all.width / frame.offsetWidth)
  const rtl = getComputedStyle(frame).direction === 'rtl'
  const gap = rail.top - all.top
  const shapes = frame.classList.contains('is-maximized') ? [] : [
    [rail.left, rail.top, rail.right, rail.bottom],
    rtl ? [all.left + gap, rail.top, all.right - first, rail.bottom] : [all.left + first, rail.top, all.right - gap, rail.bottom],
  ].map(edges => [...edges, 32].map(value => value * devicePixelRatio))
  const now = JSON.stringify(shapes)
  if (now === last) return
  last = now
  const glass = await invoke<boolean>('window_glass', { shapes }).catch(() => false)
  if (now === last) document.documentElement.toggleAttribute('data-glass', glass)
}

/** Follows the frame's size from here on. */
export function followGlass(frame: HTMLElement | null): void {
  watch?.disconnect()
  if (!frame) return
  watch = new ResizeObserver(() => void place(frame))
  watch.observe(frame)
}
