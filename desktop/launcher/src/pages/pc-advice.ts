import { matchesPreset, presetForPc } from '../graphics-presets'
import { outputSize, renderDimensions } from '../controls'
import { t } from '../i18n'
import { compactGpuName, formatChoiceLabel, isNvidiaGpu, tx } from '../render'
import { state } from '../state'
import { esc } from '../ui'
import { shortName } from './settings/short'

/** What was found in this PC and the settings for it. The player presses the button: nothing changes by itself. */
export function renderPcAdvice(): string {
  const hw = state.hardware
  const preset = presetForPc()
  if (!hw || !preset) return ''
  const { launch, settings } = preset
  const value = (key: string) => settings[key] ?? 'default'
  const output = outputSize('series-x', launch.resolution!, hw, state.config.launch.ultrawide)
  const drawn = renderDimensions('series-x', output, value('upscaler_mode'), value('upscaler'), isNvidiaGpu(), hw)
  const lines: [name: string, found: string, gives: string[]][] = [
    [t('Graphics'), `${compactGpuName(hw.gpu)}, ${t('{0} GB', Math.round(hw.vramBytes! / 2 ** 30))}`, [
      `${formatChoiceLabel(value('upscaler'))} ${formatChoiceLabel(value('upscaler_mode'))}`,
      `${shortName('texture_detail', 'Texture quality')}: ${formatChoiceLabel(value('texture_detail'))}`,
      `${shortName('ray_reconstruction', 'Ray Reconstruction')}: ${formatChoiceLabel(value('ray_reconstruction'))}`,
      `${shortName('frame_generation', 'Frame generation')}: ${value('frame_generation')}`]],
    [t('CPU'), hw.logicalCores ? t('{0} threads', hw.logicalCores) : t('Not reported'), [
      `${shortName('draw_scale', 'Draw distance')}: ${value('draw_scale')}`, `${shortName('crowd_density', 'Pedestrian density')}: ${value('crowd_density')}`, `${shortName('traffic_density', 'Traffic density')}: ${value('traffic_density')}`]],
    [t('Screen'), hw.displayWidth && hw.displayHeight ? `${hw.displayWidth}×${hw.displayHeight}` : t('Not reported'), [
      `${t('Resolution')}: ${output.replace('x', '×')}`, ...(drawn ? [`${shortName('render_scale', 'Render resolution')}: ${drawn}`] : [])]],
  ]
  const used = matchesPreset(preset) && state.config.launch.resolution === launch.resolution
    && (state.config.launch.cardBudget ?? null) === launch.cardBudget
  return `<section class="pc-advice" aria-labelledby="pc-advice-title">
    <div><b id="pc-advice-title">${tx('Recommended for this PC')}</b>
    ${used ? `<em>${tx('In use')}</em>`
      : `<button type="button" class="btn sm primary" id="use-advised" data-action="graphics-preset" data-profile="pc">${tx('Use these settings')}</button>`}</div>
    <dl>${lines.map(([name, found, gives]) => `<div><dt>${esc(name)} <bdi>${esc(found)}</bdi></dt>${gives.map(text => `<dd>${esc(text)}</dd>`).join('')}</div>`).join('')}</dl>
  </section>`
}
