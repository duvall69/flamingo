import { icons, launchFields, outputSize, renderDimensions } from '../../controls'
import { activeConsoleProfile, needsMoreVram, customPreset, graphicsPresets, matchesPreset, presetHistory } from '../../graphics-presets'
import { t } from '../../i18n'
import {
  getFieldDimState, isBusyProcess, isNvidiaGpu, renderSegmentedHtml, runtimeInstallStatus,
  selectedFrameGenProvider, selectedRuntimes, settingValue, tx,
} from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'
import { bestPreset } from '../../vram-fit'

export const consoleField = launchFields.find(field => field.key === 'console')!

export function renderConsoleProfileControl(): string {
  const current = activeConsoleProfile()
  const lowVram = needsMoreVram('ps5-pro')
  const options = consoleField.choices!.map(([value, label]) =>
    lowVram && value === 'ps5-pro' ? { value, label, title: 'Needs 12 GB VRAM' } : { value, label })
  const control = renderSegmentedHtml('option', 'console', current, options, state.hardwarePending || !state.settingsLoaded)
  const undo = state.tab === 'Settings' && current === 'ps5-pro' && presetHistory()?.undo?.launch.console
  return `<div class="console-choice">${control}
    ${lowVram && current === 'ps5-pro' ? `<div class="quick-hint reason">${tx('Needs 12 GB VRAM')}</div>` : ''}
    ${undo ? `<button type="button" class="link-btn" data-action="undo-preset">${tx('Undo')}</button>` : ''}
  </div>`
}

function renderDlssRuntimeCallouts(): string {
  if (!state.runtimesChecked) return ''
  const dlssAvailable = isNvidiaGpu() && !getFieldDimState('ray_reconstruction').disabled
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const wantsXess = settingValue('upscaler') === 'xess' || (fgActive && settingValue('frame_generator') === 'xess')
  const features = [
    { enabled: isNvidiaGpu() && ['default', 'dlss'].includes(settingValue('upscaler')), id: 'dlss', label: 'DLSS' },
    { enabled: wantsXess, id: 'xess', label: 'Intel XeSS 3.0.2' },
    { enabled: dlssAvailable && settingValue('ray_reconstruction') === 'on', id: 'dlss-rr', label: t('DLSS Ray Reconstruction') },
  ]
  const unavailable = !state.config.paths.larpExe
  const disabled = unavailable || state.runtimeBusy || !!state.runtimeAuto?.active || isBusyProcess() || state.updateInstalling
  return features
    .filter(({ enabled, id }) => enabled && state.packages.some(pkg => pkg.id === id && pkg.status === 'Missing'))
    .map(({ id, label }) => {
      const status = runtimeInstallStatus(id, label)
      if (status === '') return ''
      const action = status ? '' : `
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-runtime="${esc(id)}" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
            ${icons.download}<span>${tx('Install {0}', label)}</span>
          </button>
        </div>`
      return `
        <div class="callout" role="note">
          <div class="callout-body">
            <span class="callout-icon">${icons.info}</span>
            <p class="callout-text">${status ?? tx('Install {0} to use this option.', label)}</p>
          </div>
          ${action}
        </div>`
    })
    .join('')
}

export { renderDlssRuntimeCallouts }

/** What a profile is for and does, in a few short lines. */
function presetFacts({ memory, cards, launch, settings }: ReturnType<typeof graphicsPresets>[number]): string {
  const output = outputSize('series-x', launch.resolution!, state.hardware, state.config.launch.ultrawide)
  const drawn = renderDimensions('series-x', output, settings.upscaler_mode ?? 'quality', settings.upscaler ?? 'fsr', isNvidiaGpu(), state.hardware)
  const [from, to] = [drawn, output].map(size => size.split(/[x×]/)[1])
  return `<small>${esc(memory)}</small><small>${from && from !== to ? from + 'p → ' : ''}${to}p</small>${cards.split(' · ').map(card => `<small>${esc(card)}</small>`).join('')}`
}

// The graphics header and the compact search result share the same actions and state.
export function presetControls(compact: boolean) {
  const presets = graphicsPresets()
  const current = presets.find(matchesPreset)
  const history = presetHistory(current?.id)
  const entry = current ?? presets.find(item => item.id === history?.id) ?? presets.find(item => item.id === (bestPreset() ?? 'gb-8'))
  const pending = state.hardwarePending || !state.settingsLoaded
  const restore = !pending && current && customPreset()
  const recommended = bestPreset()
  const buttons = presets.map(item => {
    const art = compact ? '' : `<canvas width="264" height="264" data-art="${item.id}" aria-hidden="true"></canvas>`
    return `<button type="button" class="${compact ? 'seg-btn' : 'look'}" role="radio" id="graphics-${item.id}"
      data-action="graphics-preset" data-profile="${item.id}" title="${item.id === 'gb-16' ? tx('The quality the game itself asks for.') + ' ' : ''}${tx('For graphics cards with {0} of memory.', item.memory)}${item.id === recommended ? ' · ' + tx('Recommended for your card') : ''}" aria-checked="${item === current}"
      tabindex="${item === entry ? 0 : -1}"${pending ? ' disabled' : ''}>${art}<span>${tx(item.label)}</span>${compact ? presetFacts(item) : ''}${item.id === recommended ? `<i class="best" aria-label="${tx('Recommended for your card')}"></i>` : ''}</button>`
  }).join('')
  const custom = `<button type="button" class="${compact ? 'seg-btn' : 'look'} custom" role="radio" id="graphics-custom"
    data-action="graphics-preset" data-profile="custom" aria-checked="${!current && !pending}" tabindex="-1"
    ${restore ? `title="${tx('Restore custom settings')}"` : 'disabled'}><span>${tx('Custom')}</span></button>`
  const group = `<div class="${compact ? 'segmented' : 'looks'}" role="radiogroup" aria-label="${tx('Quality preset')}">${buttons}${custom}</div>`
  const undo = history?.undo
    ? `<button type="button" class="link-btn" id="undo-preset" data-action="undo-preset"${pending ? ' disabled' : ''}>${tx('Undo')}</button>` : ''
  return { current, group, undo }
}

export function renderPresetRow(): string {
  const { group, undo } = presetControls(true)
  return `<div class="setting-row" data-row-key="preset">
    <div class="setting-info"><span class="setting-label">${tx('Quality preset')}</span></div>
    <div class="setting-control-cell">${group}${undo}</div></div>`
}
