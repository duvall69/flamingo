/** The groups of the open page, under its name in the column: a click goes there, and scrolling marks where one is. */
import { t } from '../../i18n'
import { el } from '../../render'
import type { Tab } from '../../types'

const titles = (host: ParentNode): HTMLElement[] =>
  [...host.querySelectorAll<HTMLElement>('.adv-section-title, .pad-extras > summary')].filter(title => title.textContent?.trim())

/** What the column shows beside a page of the launcher. */
export function besideSection(section: Tab): void {
  const categories = el('settings-tabs')!
  categories.hidden = section === 'System'
  el('side-title')!.textContent = t(section === 'System' ? 'System' : 'Settings')
  if (section === 'Settings') return
  clearParts()
  for (const tab of categories.querySelectorAll('[aria-selected="true"]')) tab.setAttribute('aria-selected', 'false')
}

function clearParts(): void {
  for (const old of document.querySelectorAll('#settings-tabs .parts')) old.remove()
}

export function drawParts(host: HTMLElement, filtering: boolean): void {
  clearParts()
  const heads = titles(host)
  for (const head of heads) {
    const count = head.parentElement!.querySelectorAll('.setting-row').length
    head.querySelector('.part-count')?.remove()
    if (count) head.insertAdjacentHTML('beforeend', `<span class="part-count" aria-hidden="true">(${count})</span>`)
  }
  const page = document.querySelector<HTMLElement>('#settings-tabs [aria-selected="true"]')
  if (filtering || !page || heads.length < 2) return
  const list = document.createElement('div')
  list.className = 'parts'
  heads.forEach((head, index) => {
    const part = document.createElement('button')
    part.type = 'button'
    part.dataset.part = String(index)
    part.textContent = head.firstChild?.textContent ?? ''
    part.onclick = () => {
      const scroller = el('settings-scroll')!
      const details = head.closest('details')
      if (details) details.open = true
      scroller.scrollTop += head.getBoundingClientRect().top - scroller.getBoundingClientRect().top - 8
      mark(index)
    }
    list.append(part)
  })
  page.after(list)
  followParts()
}

function mark(index: number): void {
  for (const part of document.querySelectorAll<HTMLElement>('#settings-tabs .parts [data-part]')) {
    part.classList.toggle('here', part.dataset.part === String(index))
  }
}

export function followParts(): void {
  const scroller = el('settings-scroll')
  const host = el('settings-content')
  if (!scroller || !host) return
  const top = scroller.getBoundingClientRect().top + 40
  const passed = titles(host).filter(head => head.getBoundingClientRect().top <= top).length
  mark(Math.max(0, passed - 1))
}
