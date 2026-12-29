import { t } from './i18n'
import { flushSettingWrites, forkDefaultProfile, saveConfig } from './persistence'
import { dlssFgStackState, isNvidiaGpu, settingValue } from './render'
import { state } from './state'
import type { LaunchOptions, Values, Hardware } from './types'
import { views } from './views'

export type GraphicsPreset = {
  launch: Partial<LaunchOptions>
  settings: Values
}

// One mix for each size of graphics card. The 16 GB one, Original, leaves the quality to the game itself; the others go up
// and down from it. Two things are not the game's there: crowds and traffic stay low up to 16 GB, for they cost the
// processor, whatever the card, and the textures of people and cars are a step lower, for they fill the card's memory.
const detailKeys = [
  'bvh_quality', 'global_illumination_quality', 'directional_shadow_quality', 'local_shadow_quality', 'shadow_soft_shadows',
  'shadow_grass_shadows', 'volumetrics_quality', 'reflection_quality', 'mirror_quality', 'ambient_lighting_quality',
  'ped_max_texture_quality', 'ped_prop_max_texture_quality', 'vehicle_max_texture_quality', 'rt_local_shadows', 'rt_lod_light_shadows',
  'vrs_enabled', 'timecycle_quality', 'alpha_transmission', 'grass_lod', 'tex_lod_scale_buildings', 'tex_lod_scale_objects', 'imposter_quality',
] as const
const detail = (values: string): Values => {
  const list = values.split(' ')
  return Object.fromEntries(detailKeys.map((key, index) => [key, list[index]]))
}

// Light, shadows and reflections never go below what the game itself has on the console: below that, shadows turn black and light on metal and floors flickers. What a
// smaller card saves is the size of the picture, textures, distance and the detail of the rays' world.
const profiles = [
  { id: 'gb-8', gb: 8, label: 'Essential', cards: 'RTX 4060 · RX 7600', height: 1080, mode: 'quality', textures: '1 level down', draw: '60%', density: '10%',
    cleaner: 'quality', detail: detail('medium medium high high high medium medium medium medium medium medium medium medium low off on medium medium 0.5 0.5 0.75 low') },
  { id: 'gb-12', gb: 12, label: 'Balanced', cards: 'RTX 4070 · RX 7700 XT', height: 1440, mode: 'quality', textures: 'full', draw: '80%', density: '10%',
    cleaner: 'quality', detail: detail('high medium high high high medium high medium medium medium high high high low off on medium medium 0.75 0.75 0.75 low') },
  { id: 'gb-16', gb: 16, label: 'Original', cards: 'RTX 5060 Ti · RX 9060 XT', height: 1440, mode: 'quality', textures: 'full', draw: '100%', density: '10%',
    cleaner: 'performance', detail: detail('default default default default default default default default default default high high high default default default default default default default default default') },
  { id: 'gb-20', gb: 20, label: 'Ultra', cards: 'RTX 4090 · RX 7900 XTX', height: 2160, mode: 'quality', textures: 'full', draw: '100%', density: '50%',
    cleaner: 'quality', detail: detail('ultra high high high high high default high high high ultra ultra ultra medium on off high high 1.5 1 1 high') },
]

/** The picture's size: the profile's, or the screen's if that is smaller, and never below 1080p. A wide screen keeps its own shape. */
// A profile may go one size above the screen's: a 1440p picture is sharper on a 1080p screen, too.
function sizeFor(height: number, above = true): string {
  const { displayWidth: w, displayHeight: h } = state.hardware ?? {}
  if (w && h && (w / h > 1.9 || w / h < 1.5)) return 'default'
  const own = Math.max(1080, h ?? height)
  const most = !above || (h && h < 1080) ? own : own >= 1440 ? 2160 : 1440
  return most >= 2160 && height >= 2160 ? '3840x2160' : most >= 1440 && height >= 1440 ? '2560x1440' : '1920x1080'
}

/** The most of a small card's memory the game may take, in MB: an eighth stays free for Windows and the rest. */
const limitFor = (gb: number) => gb * 896

/** Whether a mix was made for a card with more memory than this one has. */
export function isForBiggerCard(id: string): boolean {
  const bytes = state.hardware?.vramBytes
  return !!bytes && profiles.some(item => item.id === id && bytes < (item.gb - 0.75) * 2 ** 30)
}

/** The mix made for a card with this much memory. (Cards report a little less than what is on the box.) */
export function presetForCard(bytes: number): string {
  return (profiles.filter(({ gb }) => bytes >= (gb - 0.75) * 2 ** 30).at(-1) ?? profiles[0]).id
}

/** How fast a card is, from 1 to 4, by its name: as the newest generation counts, an older one a step less for each. */
export function cardSpeed({ gpu, arch, vramBytes }: Hardware): number {
  const name = (gpu ?? '').replace(/\s+/g, '').toLowerCase()
  const steps: Record<string, number> = { 5: 1, 6: 2, 7: 3, 8: 4, 9: 4 }
  const older: Record<string, number> = { turing: 2, ampere: 1, rdna2: 1 }
  const rtx = name.match(/rtx\d0([5-9])0/)?.[1]
  // RX 9060 and 9070 have the step in the third digit, all before them in the second. An RX 7800 is no 4080.
  const rx = name.match(/rx90([5-9])0/)?.[1] ?? name.match(/rx[67]([5-9])\d0/)?.[1]?.replace('8', '7')
  const step = rtx ?? rx
  const speed = step ? steps[step] - (older[arch] ?? 0) - (name.includes('laptop') ? 1 : 0)
    : (vramBytes ?? 0) >= 19 * 2 ** 30 ? 3 : 2
  return Math.max(1, speed)
}

const ownMemory = (bytes: number) => Math.round(bytes / 2 ** 30)

const least = (a: string, b: string) => Number.parseInt(a) <= Number.parseInt(b) ? a : b

/** Settings put together for this PC: memory gives the textures, the card's speed the picture and the rays, the processor how far and how full the world is. */
export function presetForPc() {
  const hw = state.hardware
  if (!hw?.vramBytes || state.hardwarePending || !state.settingsLoaded) return
  const memory = profiles.find(item => item.id === presetForCard(hw.vramBytes!))!
  const speed = cardSpeed(hw)
  const light = profiles[Math.min(profiles.indexOf(memory), [0, 0, 2, 2, 3][speed])]
  const threads = hw.logicalCores
  const height = memory.gb === 8 || speed === 1 ? 1080 : speed === 4 ? 2160 : 1440
  return buildPresets([{
    // Its own memory, so that a 6 GB card is not given the limit of one with 8.
    ...memory, gb: ownMemory(hw.vramBytes), id: 'pc', label: 'For this PC', height,
    // At 4K a card with less than 20 GB is not one of the fastest.
    mode: speed === 1 || (sizeFor(height, false).endsWith('x2160') && memory.gb < 20) ? 'balanced' : 'quality',
    textures: hw.vramBytes < 7 * 2 ** 30 ? '2 levels down' : memory.textures,
    draw: least(memory.draw, !threads || threads >= 16 ? '100%' : threads >= 12 ? '80%' : '60%'),
    density: speed === 4 && threads >= 24 ? '50%' : '10%',
    cleaner: speed >= 3 ? 'quality' : 'performance', detail: light.detail,
  }], speed > 1 && memory.gb > 8)[0]
}

// Detail overrides adapted on 2026-12-17 from recompdev/tequila v0.3.0
// (49973e7, GPL-3.0) and larp-more-better v0.6.3 (GPL-3.0-or-later).
// Only the console selector owns these detail overrides.
const proDetail: Values = {
  bvh_quality: 'ultra',
  rt_directional_shadows: 'low',
  rt_lod_light_shadows: 'on',
  rt_dynamic_shadows: 'on',
  global_illumination_quality: 'high',
  reflection_quality: 'ultra',
  full_reflections: 'on',
  mirror_quality: 'high',
  directional_shadow_quality: 'high',
  local_shadow_quality: 'high',
  shadow_soft_shadows: 'high',
  directional_screen_space_shadow_quality: '2',
  lighting_quality: 'high',
  particle_quality: 'high',
  subsurface_scatter_quality: 'high',
  tessellation: 'high',
  texture_quality: 'high',
  volumetrics_quality: 'high',
  water_quality: 'high',
  async_compute_enabled: 'on',
  damage_models_enabled: 'on',
  decal_quality: 'high',
  decoration_resolution_shift: '0',
  deepsurface_quality: 'high',
  fur_display_quality: 'high',
  hair_gpu_memory_budget: 'high',
  hair_simulation_quality: 'high',
  texture_streaming_quality: 'high',
  ped_max_texture_quality: 'ultra',
  ped_prop_max_texture_quality: 'ultra',
  pom_quality: 'high',
  shadow_alpha_shadow_quality: 'high',
  shadow_alpha_tinted_shadows: 'on',
  shadow_grass_shadows: 'high',
  shadow_long_shadows: 'on',
  shadow_particle_shadows: 'on',
  tree_tessellation_enabled: 'off',
  vehicle_max_texture_quality: 'ultra',
  vehicle_hd_count: '2',
  volumetrics_lighting_quality: 'medium',
  volumetrics_raymarch_resolution_unclamped: 'on',
  water_lighting_quality: 'high',
  water_simulation_quality: 'high',
  water_surface_wave_sim_quality: 'high',
  weapon_max_texture_quality: 'high',
  map_msaa: 'on',
  vrs_enabled: 'off',
  timecycle_quality: 'medium',
}

// Previous 0.9.0 Pro values so existing Pro profiles keep generation-specific
// ownership without flagging unchanged settings or clearing manual upgrades.
const legacyProDetail: Values = Object.fromEntries(
  Object.entries({
    ...proDetail,
    reflection_quality: 'high',
    volumetrics_quality: 'medium',
    texture_streaming_quality: 'medium',
    ped_max_texture_quality: 'high',
    ped_prop_max_texture_quality: 'high',
    weapon_max_texture_quality: 'medium',
    vrs_enabled: 'on',
  }).filter(([key]) => key !== 'full_reflections'),
)

function currentProTracked(): boolean {
  return beforePro != null
    && beforePro.profile === state.config.activeProfile
    && beforePro.dataDir === state.config.paths?.dataDir
}

function proDetailScore(detail: Values): number {
  return Object.entries(detail).filter(([key, value]) => settingValue(key) === value).length
}

function activeProDetail(): Values | undefined {
  if (state.config.launch.console !== 'series-x') return undefined
  // Pro is stored as Series X plus overrides, with no separate profile ID.
  // A majority distinguishes a customized Pro from isolated Series X tweaks.
  const current = proDetailScore(proDetail)
  if (currentProTracked()) {
    return current > Object.keys(proDetail).length / 2 ? proDetail : undefined
  }
  const legacy = proDetailScore(legacyProDetail)
  if (legacy > current && legacy > Object.keys(legacyProDetail).length / 2) {
    return legacyProDetail
  }
  return current > Object.keys(proDetail).length / 2 ? proDetail : undefined
}

export function activeConsoleProfile() {
  if (state.config.launch.console !== 'series-x') return 'series-s'
  return activeProDetail() ? 'ps5-pro' : 'series-x'
}

export function consoleProfileEdit(id: string): GraphicsPreset {
  const pro = id === 'ps5-pro'
  const owned = pro ? proDetail : activeProDetail()
  if (!owned) {
    return { launch: { console: id }, settings: {} }
  }
  const nvidia = isNvidiaGpu()
  const dlss = nvidia && ['default', 'dlss'].includes(settingValue('upscaler'))
  const settings: Values = {
    ...owned,
    ray_reconstruction: nvidia ? 'on' : 'default',
    reflex: nvidia ? 'boost' : 'default',
  }
  if (!pro) {
    // What the chosen graphics profile says stays as it is.
    const kept = graphicsPresets().find(matchesPreset)?.settings ?? {}
    for (const [key, value] of Object.entries(settings)) {
      if (settingValue(key) !== value || (key in kept && key !== 'ray_reconstruction')) delete settings[key]
      else settings[key] = key === 'reflex' && dlss ? 'on' : 'default'
    }
  }
  return { launch: { console: pro ? 'series-x' : id }, settings }
}

export function presetOverrides() {
  const pins = state.config.linux?.pins
  return (['upscaler', 'upscaler_mode', 'frame_generation'] as const).filter(key => pins?.[key])
}

export function smartFrameGeneration(enabled = true): GraphicsPreset {
  // Keep the saved unlocker preference for the next DLSS launch.
  if (!enabled) return { launch: {}, settings: { frame_generation: 'default' } }
  const multiplier = state.config.linux?.pins.frame_generation ?? '2x'
  const { provider, streamlineReady, mfgReady } = dlssFgStackState(multiplier, 'dlss')
  // Never trade away the player's neural rendering preference in an automatic preset.
  const unlock = provider === 'unlocker' && streamlineReady && mfgReady && settingValue('neural_rendering') !== 'on'
  const dlss = streamlineReady && (provider === 'native' || provider === 'int8' || unlock)
  return {
    launch: { useMfgUnlocker: unlock },
    settings: { frame_generator: dlss ? 'dlss' : 'fsr', frame_generation: '2x' },
  }
}

export function graphicsPresets() {
  return buildPresets(profiles)
}

function buildPresets(list: typeof profiles, rays = true) {
  const nvidia = isNvidiaGpu()
  const fg = smartFrameGeneration()
  const pins = presetOverrides()
  // A limit the player chose stays, if it is the lower one; one that came from another profile goes with it.
  const limit = state.config.launch.cardBudget ?? null
  const card = ownMemory(state.hardware?.vramBytes ?? 0)
  const own = [...profiles.map(({ gb }) => gb), card].some(gb => gb < 16 && limitFor(gb) === limit) ? null : limit
  // Only an RTX and the RX 9000 have something that cleans the rays.
  const cleans = nvidia || state.hardware?.arch === 'rdna4'
  return list.map(profile => {
    const settings: Values = {
      ...fg.settings,
      upscaler: nvidia ? 'dlss' : 'fsr', upscaler_mode: profile.mode, render_scale: 'default',
      texture_detail: profile.textures,
      draw_scale: profile.draw, lod_scale: 'default',
      crowd_density: profile.density, traffic_density: profile.density,
      // It costs an 8 GB card too much: there the player turns it on.
      ray_reconstruction: cleans && rays && profile.gb > 8 ? 'on' : 'off',
      ray_regeneration_quality: profile.cleaner,
      ...profile.detail,
    }
    for (const key of pins) delete settings[key]
    const cardBudget = profile.gb < 16 ? Math.min(limitFor(profile.gb), own ?? Infinity) : own
    const launch = { ...fg.launch, cardBudget, console: 'series-x', resolution: sizeFor(profile.height) }
    return { ...profile, memory: `${profile.gb} GB${profile.gb >= 20 ? '+' : ''}`, launch, settings }
  })
}

// Frame generation and what cleans the rays are independently adjustable, and runtime availability can change.
export function matchesPreset({ settings }: GraphicsPreset): boolean {
  return !state.hardwarePending &&
    Object.entries(settings).every(([key, value]) =>
      ['frame_generation', 'frame_generator', 'ray_reconstruction'].includes(key) || settingValue(key) === value)
}

export function needsMoreVram(id: string): boolean {
  const bytes = state.hardware?.vramBytes
  return id === 'ps5-pro' && bytes != null && bytes > 0 && bytes < 11.5 * 2 ** 30
}

export function applyPreset({ launch, settings }: GraphicsPreset, label?: string): void {
  if (Object.keys(launch).length) {
    Object.assign(state.config.launch, launch)
    void saveConfig(Object.keys(settings).length ? undefined : label).catch(() => undefined) // saveConfig reports the error.
  }
  void applyPresetSettings(settings, label)
}

export function applyPresetSettings(settings: Values, label?: string): Promise<void> {
  if (!Object.keys(settings).length) return Promise.resolve()
  for (const [key, value] of Object.entries(settings)) {
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  return flushSettingWrites(label)
}

let historyEntry: { profile: string; dataDir: string; id?: string; undo?: GraphicsPreset } | undefined

export function clearPresetHistory(): void {
  historyEntry = undefined
}

export function presetHistory(currentId?: string) {
  if (currentId && state.settingsLoaded) {
    const { activeProfile: profile, paths: { dataDir } } = state.config
    if (historyEntry?.profile !== profile || historyEntry?.dataDir !== dataDir) {
      historyEntry = { profile, dataDir, id: currentId }
    } else historyEntry.id = currentId
  }
  if (historyEntry?.profile === state.config.activeProfile && historyEntry?.dataDir === state.config.paths.dataDir) {
    return historyEntry
  }
}

// Capture only keys owned by that action, including missing INI overrides.
export function presetUndo(edit: GraphicsPreset): GraphicsPreset {
  const launch = state.config.launch
  return {
    launch: Object.fromEntries(Object.keys(edit.launch).map(key => [key, launch[key as keyof LaunchOptions]])),
    settings: Object.fromEntries(Object.keys(edit.settings).map(key => [key, settingValue(key, 'saved')])),
  }
}

// Keep the original custom mix across tier changes and launcher restarts.
// The immediate Undo action still belongs to the most recent edit.
const sessionMixes = new Map<string, string>()

function mixKey(): string {
  const { activeProfile, paths } = state.config
  return 'vodka.custom-preset.v1:' + JSON.stringify([paths.dataDir, activeProfile])
}

function rememberCustom(undo: GraphicsPreset): void {
  const key = mixKey()
  const snapshot = JSON.stringify(undo)
  try {
    localStorage.setItem(key, snapshot)
    sessionMixes.delete(key)
  } catch {
    // Storage may be disabled. Keep restoration available during this session.
    sessionMixes.set(key, snapshot)
  }
}

export function customPreset(): GraphicsPreset | undefined {
  const key = mixKey()
  try {
    const saved = JSON.parse(sessionMixes.get(key) ?? localStorage.getItem(key) ?? 'null')
    if (typeof saved?.launch?.useMfgUnlocker !== 'boolean' || !saved.settings) return
    // Only restore keys still owned by a tier, excluding current Linux pins.
    const settings: Values = {}
    for (const name of Object.keys(graphicsPresets()[0].settings)) {
      if (!Object.hasOwn(saved.settings, name) && ['upscaler', 'upscaler_mode', 'frame_generation'].includes(name)) continue
      const value = saved.settings[name]
      if (typeof value !== 'string' || !value || /[\r\n\0]/.test(value)) return
      settings[name] = value
    }
    const limit = saved.launch.cardBudget
    const cardBudget = Number.isInteger(limit) && limit >= 512 ? limit : null
    const { useMfgUnlocker, resolution } = saved.launch
    const size = typeof resolution === 'string' && /^(default|\d{3,4}x\d{3,4})$/.test(resolution) ? { resolution } : {}
    return { launch: { useMfgUnlocker, cardBudget, ...size }, settings }
  } catch {
    return undefined
  }
}

export function applyWithUndo(edit: GraphicsPreset, label: string, tier?: string): void {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const undo = presetUndo(edit)
  const id = tier ?? presetHistory()?.id ?? graphicsPresets().find(matchesPreset)?.id
  const leavingCustom = tier && !graphicsPresets().some(matchesPreset)
  if (state.config.activeProfile === 'Default') forkDefaultProfile()
  if (leavingCustom) rememberCustom(undo)
  historyEntry = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, id, undo }
  applyPreset(edit, label)
  views.refreshSettingsViewPreservingFocus()
}

// The saved values the console row's Pro replaced, given back once when the row leaves Pro.
// Only keys still at their Pro value use them.
let beforePro: { profile: string; dataDir: string; settings: Values } | undefined

export function applyConsoleProfile(id: string): void {
  if (!['series-s', 'series-x', 'ps5-pro'].includes(id)) return
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const edit = consoleProfileEdit(id)
  const entering = id === 'ps5-pro' && activeConsoleProfile() !== 'ps5-pro'
  const replaced = entering ? presetUndo(edit).settings : undefined
  const { activeProfile, paths: { dataDir } } = state.config
  if (id !== 'ps5-pro' && beforePro?.profile === activeProfile && beforePro.dataDir === dataDir) {
    // Only keys still at their Pro value are in the edit; edits made under Pro stay.
    for (const key of Object.keys(edit.settings)) {
      const value = beforePro.settings[key]
      if (value && value !== 'default') edit.settings[key] = value
    }
    // Once: no control returns to Pro after the row leaves it, so later values would be stale.
    beforePro = undefined
  }
  applyWithUndo(edit, t('Console profile'))
  // After the edit, which may have forked the Default profile.
  if (replaced) beforePro = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, settings: replaced }
}

export function applyGraphicsPreset(id: string): void {
  if (id === 'custom') {
    const saved = customPreset()
    if (saved && graphicsPresets().some(matchesPreset)) applyWithUndo(saved, t('Custom'))
    return
  }
  const preset = id === 'pc' ? presetForPc() : graphicsPresets().find(item => item.id === id)
  if (preset) applyWithUndo(preset, t(preset.label), id)
}

export function undoGraphicsPreset(): void {
  const entry = presetHistory()
  if (!entry?.undo || state.editingProfile) return
  for (const key of presetOverrides()) delete entry.undo.settings[key]
  applyPreset(entry.undo, t('Undo'))
  entry.undo = undefined
  views.refreshSettingsViewPreservingFocus()
}

export function experimentalOverrides(): string[] {
  // A Pro profile can have extra overrides. Keep its curated detail intact.
  const owned = activeProDetail()
  return [...state.definitions.values()]
    .filter(({ advanced, key }) => advanced && settingValue(key) !== 'default' && settingValue(key) !== owned?.[key])
    .map(def => def.key)
}

export function resetExperimental(): void {
  const settings = Object.fromEntries(experimentalOverrides().map(key => [key, 'default']))
  applyPreset({ launch: {}, settings }, t('Reset'))
  views.refreshSettingsViewPreservingFocus()
}
