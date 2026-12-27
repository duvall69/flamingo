import { getLanguage, t } from '../../i18n'

/** Names that fit on one line of a narrow column. The full one is below, with what the option does, and in the tooltip. */
const short: Record<string, [english: string, portuguese: string]> = {
  console: ['Console', 'Console'],
  upscaler: ['Upscaler', 'Upscaler'],
  upscaler_mode: ['Mode', 'Modo'],
  render_scale: ['Render res.', 'Res. de render'],
  upscaler_sharpening: ['Sharpness', 'Nitidez'],
  ray_reconstruction: ['Ray Reconstruction', 'Ray Reconstruction'],
  ray_regeneration_quality: ['Quality', 'Qualidade'],
  ray_regeneration_reflections: ['Reflections', 'Reflexos'],
  ray_regeneration_water: ['Water', 'Água'],
  ray_regeneration_shadows: ['Far shadows', 'Sombras ao longe'],
  ray_regeneration_light: ['Indirect light', 'Luz indireta'],
  dlssPreset: ['DLSS model', 'Modelo DLSS'],
  reflex: ['Reflex', 'Reflex'],
  raw_reflections: ['Raw reflections', 'Reflexos brutos'],
  frame_generation: ['Frame gen', 'Frame gen'],
  frame_generator: ['Type', 'Tipo'],
  frame_rate: ['FPS limit', 'Limite de FPS'],
  texture_detail: ['Textures', 'Texturas'],
  texture_sharpness: ['Tex. sharpness', 'Nitidez text.'],
  anisotropic_filtering: ['Aniso 16×', 'Aniso 16×'],
  draw_scale: ['Draw distance', 'Distância'],
  crowd_density: ['Pedestrians', 'Peões'],
  traffic_density: ['Traffic', 'Trânsito'],
  sun_shadow_sharpness: ['Sun shadows', 'Sombras do sol'],
  full_reflections: ['Full reflections', 'Reflexos totais'],
  aim_vignette: ['Aim vignette', 'Vinheta ao mirar'],
  dark_edges: ['Dark edges', 'Bordas escuras'],
  chromatic_aberration: ['Chromatic ab.', 'Aberração crom.'],
  display_mode: ['Mode', 'Modo'],
  gameDisplay: ['Monitor', 'Monitor'],
  ultrawide: ['Ultrawide', 'Ultrawide'],
  noLetterbox: ['No letterbox', 'Sem barras'],
  perf_overlay: ['Overlay', 'Painel'],
  panel_scale: ['Size', 'Tamanho'],
  panel_position: ['Position', 'Posição'],
  panel_transparency: ['Transparency', 'Transparência'],
  panel_key: ['Key', 'Tecla'],
  perf_alerts: ['Alerts', 'Alertas'],
  menu_scale: ['Size', 'Tamanho'],
  overlay_opacity: ['Opacity', 'Opacidade'],
  menu_key: ['Key', 'Tecla'],
  first_person_key: ['1st person key', 'Tecla 1.ª pessoa'],
  motion_blur: ['Motion blur', 'Desfoque mov.'],
  depth_of_field: ['Depth of field', 'Prof. de campo'],
  taa: ['TAA', 'TAA'],
  gpuCrashDiagnostics: ['GPU diagnostics', 'Diagnóstico GPU'],
  gpuCrashAuto: ['Crash details', 'Detalhes de falhas'],
  keyboardDriving: ['Vehicle keys', 'Teclas do carro'],
  motion_blur_scale: ['Blur strength', 'Força do desfoque'],
  motion_blur_limit: ['Blur limit', 'Limite do desfoque'],
  subrenderWorkers: ['Render threads', 'Threads'],
  prepareMode: ['Shader prep', 'Preparação'],
  cardBudget: ['VRAM', 'VRAM'],
  streamBudget: ['Textures', 'Texturas'],
  dstorageCacheGb: ['DirectStorage', 'DirectStorage'],
  aimSensitivity: ['Aim', 'Mira'],
  sensitivity: ['Wheel', 'Roda'],
  wheelWeaponSwitch: ['Wheel switches weapons', 'Roda troca de arma'],
  vehicleAutoCenter: ['Vehicle camera', 'Câmara do carro'],
  left_stick_sensitivity: ['L stick sens.', 'Sens. analóg. E'],
  left_stick_curve: ['L stick curve', 'Curva analóg. E'],
  right_stick_sensitivity: ['R stick sens.', 'Sens. analóg. D'],
  right_stick_curve: ['R stick curve', 'Curva analóg. D'],
  uiScale: ['Interface size', 'Interface'],
  autoRuntimes: ['Auto-install runtimes', 'Instalar runtimes'],
  rememberWindowState: ['Keep window size', 'Guardar janela'],
  menuMouse: ['Mouse in menus', 'Rato nos menus'],
  gasRiseMs: ['Gas ramp', 'Rampa do acel.'],
  buttons: ['Buttons', 'Botões'],
  trigger_vibration: ['Trigger rumble', 'Vibr. gatilhos'],
  language: ['Language', 'Idioma'],
  desktopShortcut: ['Shortcut', 'Atalho'],
  autoMinimize: ['While playing', 'Ao jogar'],
}

/** Every option by its short name, if it has one. Searching looks for the whole name, so there it stays. */
/** The short name of an option, or the full one in the player's language. */
export function shortName(key: string, full: string): string {
  const which = { en: 0, 'pt-BR': 1 }[getLanguage() as string]
  return (which === undefined ? undefined : short[key]?.[which]) ?? t(full)
}

export function shortenLabels(host: ParentNode): void {
  const language = getLanguage()
  if (language !== 'en' && language !== 'pt-BR') return
  const which = language === 'en' ? 0 : 1
  for (const row of host.querySelectorAll<HTMLElement>('.setting-row[data-row-key]')) {
    const name = short[row.dataset.rowKey!]?.[which]
    const label = row.querySelector<HTMLElement>('.setting-label')
    if (!name || !label || label.childElementCount || label.textContent === name) continue
    label.title = label.textContent ?? ''
    label.textContent = name
  }
}
