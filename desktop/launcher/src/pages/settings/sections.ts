import { controllerGroups, keybindGroups, settingsTabs } from '../../controls'
import type { Definition, SettingsTab } from '../../types'

export type Section = { id: SettingsTab; label: string; keys: string[] }

export const parents: Partial<Record<SettingsTab, SettingsTab>> = {
  keybinds: 'controls', buttons: 'controls', experimental: 'advanced', version: 'launcher',
}

export type Group = [string, string[]]
export const groups: Partial<Record<SettingsTab, Group[]>> = {
  graphics: [
    ['Preset', ['preset']],
    ['Image quality', ['upscaler', 'upscaler_mode', 'render_scale', 'upscaler_sharpening']],
    ['Ray Reconstruction', ['ray_reconstruction']],
    ['AMD Ray Regeneration', ['ray_regeneration_quality', 'ray_regeneration_reflections', 'ray_regeneration_water', 'ray_regeneration_shadows', 'ray_regeneration_light']],
    ['NVIDIA only', ['raw_reflections', 'dlssPreset', 'reflex']],
    ['Smoothness', ['frame_generation', 'frame_generator', 'frame_rate']],
    ['Distance and crowds', ['draw_scale', 'crowd_density', 'traffic_density']],
    ['Textures', ['texture_detail', 'texture_sharpness', 'anisotropic_filtering']],
    ['Shadows and reflections', ['sun_shadow_sharpness', 'full_reflections']],
    ['Effects', ['motion_blur', 'depth_of_field', 'color_filter', 'lens_flares', 'vignette', 'aim_vignette', 'dark_edges', 'heat_haze', 'film_grain', 'chromatic_aberration']],
  ],
  display: [
    ['Screen', ['display_mode', 'gameDisplay', 'aspectRatio', 'resolution', 'ultrawide', 'noLetterbox', 'vsync', 'gamma']],
    ['Performance overlay (F9)', ['perf_overlay', 'panel_scale', 'panel_position', 'panel_transparency', 'panel_key', 'perf_alerts']],
    ['Settings menu (F10)', ['menu_scale', 'overlay_opacity', 'menu_key', 'first_person_key']],
  ],
  controls: [
    ['General', ['enabled']],
    ['Mouse', ['nativeAim', 'aimSensitivity', 'sensitivity', 'invertY', 'menuMouse', 'wheelWeaponSwitch']],
    ['Keyboard', ['keybinds', 'prompts', 'nativeActions', 'aircraftBumperYaw', 'aircraftTenkeyless', 'autoPadLayout', 'keyboardDriving', 'vehicleAutoCenter', 'gasRiseMs', 'sprintMode']],
    ['DualSense', ['dsInput', 'dsTriggers', 'dsTriggerStrength', 'dsHaptics', 'dsLightbar', 'controller_connection', 'controller_vibration_strength', 'controller_haptics_boost', 'controller_trigger_strength', 'controller_trigger_aim', 'controller_trigger_shoot', 'controller_trigger_brake', 'controller_trigger_gas', 'controller_trigger_stiffness']],
    ['Sound and light', ['controller_speaker', 'controller_speaker_volume', 'controller_mute_button', 'controller_speaker_phone', 'controller_cop_scanner', 'controller_light_bar', 'controller_light_bar_color', 'controller_light_bar_jason', 'controller_light_bar_lucia', 'controller_wanted_stars']],
    ['Touchpad', ['controller_touchpad', 'controller_touchpad_sensitivity', 'controller_touchpad_invert', 'controller_swipe_up', 'controller_swipe_up_hold', 'controller_swipe_down', 'controller_swipe_down_hold', 'controller_swipe_left', 'controller_swipe_left_hold', 'controller_swipe_right', 'controller_swipe_right_hold']],
    ['Controller', ['buttons', 'trigger_vibration', 'left_stick_sensitivity', 'left_stick_curve', 'right_stick_sensitivity', 'right_stick_curve']],
  ],
  buttons: controllerGroups.map(({ label, keys }): Group => [label, keys]),
  game: [
    ['General', ['gameLanguage', 'skipIntro']],
    ['Camera', ['first_person', 'first_person_button', 'first_person_fov']],
    ['Fixes', ['weatherFix', 'rainFix', 'rain_fix']],
    ['Owned content', ['ultimateEdition', 'viceCityPack']],
  ],
  launcher: [
    ['Appearance', ['language', 'uiScale', 'theme']],
    ['Behavior', ['autoMinimize', 'autoRuntimes', 'rememberWindowState', 'playtime', 'desktopShortcut', 'version']],
    ['Folders', ['gameDir', 'larpExe', 'dataDir', 'cacheDir', 'bindings']],
  ],
  advanced: [
    ['Rendering', ['taa', 'motion_blur_scale', 'motion_blur_limit']],
    ['Performance', ['subrenderWorkers', 'prepareMode', 'gpuCrashDiagnostics', 'gpuCrashAuto']],
    ['Memory', ['cardBudget', 'streamBudget', 'dstorageCacheGb']],
    ['Presentation', ['allowTearing']],
    ['Overrides', ['experimental', 'driverProfile']],
  ],
}

/** The graphics options are five pages, by what they are for. */
export type GraphicsPage = 'image' | 'rays' | 'smoothness' | 'detail' | 'effects'
export const graphicsPages: { id: GraphicsPage; label: string; groups: string[] }[] = [
  { id: 'image', label: 'Image', groups: ['Preset', 'Image quality'] },
  { id: 'rays', label: 'Ray tracing', groups: ['Ray Reconstruction', 'AMD Ray Regeneration', 'NVIDIA only'] },
  { id: 'smoothness', label: 'Smoothness', groups: ['Smoothness'] },
  { id: 'detail', label: 'Detail', groups: ['Distance and crowds', 'Textures', 'Shadows and reflections'] },
  { id: 'effects', label: 'Effects', groups: ['Effects'] },
]

export function graphicsKeys(page: GraphicsPage): string[] {
  const { groups: titles } = graphicsPages.find(item => item.id === page)!
  return groups.graphics!.filter(([label]) => titles.includes(label)).flatMap(([, keys]) => keys)
}

export function graphicsPageOf(key: string): GraphicsPage {
  return graphicsPages.find(({ id }) => graphicsKeys(id).includes(key))?.id ?? 'image'
}

// Options that only work with files their own makers do not publish: this
// launcher offers no such file, so it does not show them.
export const unofficial = (key: string): boolean =>
  ['shaderReplace', 'useMfgUnlocker', 'mfgUnlocker', 'dlssInt8', 'frame_warp', 'frame_warp_reach'].includes(key) || key.startsWith('neural_rendering')

export function settingsSections(definitions: Iterable<Definition>, overrides: readonly string[] = []): Section[] {
  const sections = settingsTabs.map(tab => {
    const keys = groups[tab.id]!.flatMap(([, keys]) => keys).filter(key => !unofficial(key))
    if (tab.id === 'launcher') keys.push(...overrides.map(id => 'runner-' + id))
    return { ...tab, keys }
  })
  return [...sections,
    { id: 'keybinds', label: 'Key bindings', keys: keybindGroups.flatMap(group => group.actions.map(action => action.key)) },
    { id: 'buttons', label: 'Controller buttons', keys: controllerGroups.flatMap(group => group.keys) },
    { id: 'experimental', label: 'Engine overrides', keys: [...definitions].filter(def => def.advanced && !unofficial(def.key)).map(def => def.key) },
    { id: 'version', label: 'Version', keys: [] },
  ]
}

// Only When::Start settings must wait for another launch. When::Reset
// settings can also take effect when the game recreates its renderer.
export const startOnly = new Set([
  'resolution', 'depth_of_field', 'vignette', 'aim_vignette', 'dark_edges',
  'heat_haze', 'reflection_quality', 'rt_local_shadows', 'enabled', 'prompts', 'texture_sharpness',
  'anisotropic_filtering', 'full_reflections', 'raw_reflections',
])
