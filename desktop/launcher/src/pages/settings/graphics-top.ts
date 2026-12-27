import type { ConfigFit } from '../../budget'
import { customPreset, graphicsPresets, isForBiggerCard, matchesPreset } from '../../graphics-presets'
import { outputSize } from '../../controls'
import { t } from '../../i18n'
import { compactGpuName, displayChoice, el, formatChoiceLabel, formatSliderReadout, replaceContent, settingValue, tx } from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'
import { renderFitHint } from '../../vram-fit'
import { settingCopy } from './copy'
import { presetControls } from './presets'
import { renderPcAdvice } from '../pc-advice'

const customHint = 'Your own mix of the settings below.'

function verdict(fit: ConfigFit, preset?: string, tooBig = false): string {
  if (!fit.budget_gb) return t('Quality preset')
  const gpu = compactGpuName(state.hardware?.gpu)
  if (fit.verdict === 'over' || tooBig) {
    return preset ? t('{0} needs more VRAM than your {1} has', preset, gpu) : t('Your mix needs more VRAM than your {0} has', gpu)
  }
  // Compute advice also makes the verdict tight, without any shortage of memory.
  if (fit.reasons.some(reason => !reason.params.length)) {
    return preset ? t('{0} only just fits your {1}', preset, gpu) : t('Your mix only just fits your {0}', gpu)
  }
  return preset ? t('{0} fits your {1}', preset, gpu) : t('Your mix fits your {0}', gpu)
}

export function renderGraphicsTop(fit: ConfigFit): string {
  const { current, group, undo } = presetControls(true)
  return `${renderPcAdvice()}<div class="presets-line">${group}${undo}</div>
    <p class="verdict">${esc(verdict(fit, current && t('{0} profile', t(current.label)), !!current && isForBiggerCard(current.id)))} ${renderFitHint(fit)}</p>`
}

/** Describe a preset, or the player's own mix, in the side panel. */
export function showPreset(id?: string): void {
  const info = el('row-info')
  if (!info) return
  const presets = graphicsPresets()
  const preset = id === 'custom' ? undefined : presets.find(item => item.id === id) ?? presets.find(matchesPreset)
  const saved = id === 'custom' && presets.some(matchesPreset) ? customPreset() : undefined
  const value = (key: string) => preset?.settings[key] ?? saved?.settings[key] ?? settingValue(key)
  const textures = value('texture_detail')
  const facts: [string, string][] = [
    ...(preset?.launch.cardBudget ? [['cardBudget', t('{0} MB', preset.launch.cardBudget)] as [string, string]] : []),
    ...(preset ? [['resolution', outputSize('series-x', preset.launch.resolution!, state.hardware, state.config.launch.ultrawide)] as [string, string]] : []),
    ['upscaler_mode', formatChoiceLabel(preset || saved ? value('upscaler_mode') : displayChoice('upscaler_mode'))],
    ['texture_detail', formatChoiceLabel(textures === 'default' ? 'full' : textures)],
    ...['draw_scale', 'crowd_density', 'traffic_density'].map(key => [key, formatSliderReadout(key, value(key)).text] as [string, string]),
    ...['directional_shadow_quality', 'global_illumination_quality', 'reflection_quality', 'ray_reconstruction']
      .map(key => [key, formatChoiceLabel(value(key))] as [string, string]),
  ]
  document.querySelector('.setting-row.focused')?.classList.remove('focused')
  info.dataset.preset = preset?.id ?? 'custom'
  const hint = saved ? tx('Restore custom settings') : preset ? (preset.id === 'gb-16' ? tx('The quality the game itself asks for.') + ' ' : '') + tx('For graphics cards with {0} of memory.', preset.memory) : tx(customHint)
  info.innerHTML = `<h2>${tx(preset?.label ?? 'Custom')}</h2><p>${hint}</p>
    <dl class="costs">${facts.map(([key, text]) => `<div><dt>${tx(settingCopy[key].label)}</dt><dd>${esc(text)}</dd></div>`).join('')}</dl>`
}

export function drawGraphicsTop(fit: ConfigFit, show: boolean): void {
  const host = el('graphics-top')
  if (!host) return
  host.hidden = !show
  replaceContent(host, show ? renderGraphicsTop(fit) : '')
}
