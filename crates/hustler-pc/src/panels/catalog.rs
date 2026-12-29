//! The pages of the menu (F10) as VODKA has them: which options stand together, what they are called there and how they are changed. What an option
//! does, and when, is the settings' own (`larp_game::settings`); none that is missing here is lost, see [`rest`].
use std::borrow::Cow;

use larp_game::settings::{Choice, Setting};

/// Options under a heading.
pub(super) struct Group {
    pub(super) title: &'static str,
    pub(super) note: Option<&'static str>,
    /// It begins a part of the page.
    pub(super) major: bool,
    pub(super) keys: &'static [&'static str],
}

const fn group(title: &'static str, keys: &'static [&'static str]) -> Group {
    Group { title, note: None, major: false, keys }
}

const OVERRIDES: Group = Group {
    title: "Engine overrides",
    note: Some("Console settings that were never tested on PC. Some do nothing, and some can break the picture."),
    major: true,
    keys: &[],
};

/// The pages, from left to right.
pub(super) const PAGES: [(&str, &[Group]); 10] = [
    ("Image", &[IMAGE, EXPERIMENTAL]),
    ("Ray tracing", &[RAYS, RAYS_AMD]),
    ("Smoothness", &[SMOOTHNESS]),
    ("Detail", &[DISTANCE, TEXTURE, REFLECTED]),
    ("Effects", &[EFFECTS]),
    ("Screen", &[SCREEN, BRIGHTNESS, CAMERA, OVERLAYS]),
    ("Controls", &[
        group("Mouse", &["AimSensitivity", "StickSensitivity", "InvertY", "WheelWeaponSwitch"]),
        group("Keyboard", &["SprintMode", "NativeActions", "AutoPadLayout", "Prompts"]),
        group("Driving", &["KeyboardDriving", "VehicleAutoCenter"]),
    ]),
    ("Key bindings", &[
        group("On foot", &["MoveUp", "MoveDown", "MoveLeft", "MoveRight", "A", "X", "LS", "RS", "Dive", "Sprint"]),
        group("Combat", &["RT", "LT", "B", "LB", "RB", "QuickThrow", "SwitchShoulder", "Focus"]),
        group("Vehicles", &["Y", "Handbrake", "Horn", "Headlights", "VehicleAim"]),
        group("Aircraft", &[
            "AircraftYawLeft", "AircraftYawRight", "AircraftPitchForward", "AircraftPitchBack", "AircraftGear",
        ]),
        group("Phone and menus", &["DpadRight", "DpadUp", "View", "Menu", "DpadDown", "DpadLeft"]),
        group("Minigames", &["RightStickMouse", "LookUp", "LookDown", "LookLeft", "LookRight"]),
        group("Defaults", &["ResetDefaults"]),
    ]),
    // (And the buttons, see [`rest`].)
    ("Controller", &[CONTROLLER]),
    ("Advanced", &[RENDERING, OVERRIDES, SHADOWS, LIGHTING, WATER, TEXTURES, WORLD]),
];

/// Where a key goes that no group has: which page, and under which heading.
pub(super) fn rest(key: &str, control: bool) -> (usize, &'static str) {
    let Some(button) = key.strip_prefix("controller_remap_") else {
        return if control { (7, "Other keys") } else { (9, "Others") };
    };
    // (A set's buttons begin with its name; on foot they have none.)
    let sets = [("drive_", "Buttons while driving"), ("fly_", "Buttons while flying"), ("boat_", "Buttons in a boat"), ("drone_", "Buttons with a drone")];
    (8, sets.iter().find(|(set, _)| button.starts_with(set)).map_or("Buttons on foot", |(_, title)| title))
}

/// How an option is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Stepper,
    Switch,
    Slider,
}

struct Entry {
    label: &'static str,
    kind: Kind,
    visible: fn(&dyn Fn(&str) -> f64) -> bool,
    descending: bool,
}

/// (Without a name here it keeps the settings' own.)
const fn row(label: &'static str) -> Entry {
    Entry { label, kind: Kind::Stepper, visible: |_| true, descending: false }
}

impl Entry {
    const fn when(mut self, visible: fn(&dyn Fn(&str) -> f64) -> bool) -> Self {
        self.visible = visible;
        self
    }

    const fn slider(mut self) -> Self {
        self.kind = Kind::Slider;
        self
    }

    const fn reverse(mut self) -> Self {
        self.descending = true;
        self
    }
}

// Each key stands in one place, for the group and for what is known of it.
macro_rules! options {
    ($($group:ident($title:literal) { $($key:literal => $row:expr,)+ })+) => {
        $(const $group: Group = group($title, &[$($key),+]);)+

        fn entry(key: &str) -> Option<Entry> {
            match key {
                $($($key => Some(const { $row }),)+)+
                _ => None,
            }
        }
    };
}

options! {
    IMAGE("Image quality") {
        "upscaler" => row("Upscaling"),
        "upscaler_mode" => row("Upscaling mode").when(|v| v("upscaler") > 0.0 && v("render_scale") == 0.0),
        "render_scale" => row("Render resolution").slider().when(|v| v("upscaler") > 0.0),
        "upscaler_sharpening" => row("Sharpness").slider().when(|v| v("upscaler") > 0.0),
        "upscaler_sharpener" => row("Sharpening filter").when(|v| v("upscaler") > 0.0 && v("upscaler_sharpening") > 0.0),
    }
    RAYS("Ray Reconstruction") {
        "ray_reconstruction" => row("Ray Reconstruction"),
    }
    RAYS_AMD("AMD Ray Regeneration") {
        "ray_regeneration_quality" => row("Quality").when(|v| v("ray_reconstruction") > 0.0),
        "ray_regeneration_reflections" => row("Reflections").when(|v| v("ray_reconstruction") > 0.0),
        "ray_regeneration_water" => row("Water").when(|v| v("ray_reconstruction") > 0.0),
        "ray_regeneration_shadows" => row("Distant shadows").when(|v| v("ray_reconstruction") > 0.0),
        "ray_regeneration_light" => row("Indirect light").when(|v| v("ray_reconstruction") > 0.0),
    }
    SMOOTHNESS("Smoothness") {
        "frame_generation" => row("Frame generation"),
        "frame_generator" => row("Frame generation type").when(|v| v("frame_generation") > 0.0),
        "frame_generation_parallel" => row("Frame generation in parallel").when(|v| v("frame_generation") > 0.0),
        "reflex" => row("NVIDIA Reflex"),
        "frame_warp" => row("Reflex Frame Warp"),
    }
    DISTANCE("Distance and crowds") {
        "draw_scale" => row("Draw distance").slider(),
        "crowd_density" => row("Pedestrian density").slider(),
        "traffic_density" => row("Traffic density").slider(),
    }
    TEXTURE("Textures") {
        "texture_detail" => row("Texture quality").reverse(),
        "texture_sharpness" => row("Texture sharpness").reverse(),
        "anisotropic_filtering" => row("16x anisotropic filtering"),
    }
    REFLECTED("Shadows and reflections") {
        "sun_shadow_sharpness" => row(""),
        "full_reflections" => row("Full-detail reflections"),
    }
    EFFECTS("Effects") {
        "motion_blur" => row("Motion blur"),
        "depth_of_field" => row("Depth of field"),
        "color_filter" => row("Colour filter").slider(),
        "lens_flares" => row("Lens flares").slider(),
        "vignette" => row("Vignette"),
        "aim_vignette" => row("Aim and speed vignette"),
        "dark_edges" => row("Dark screen edges"),
        "heat_haze" => row("Heat haze"),
        "film_grain" => row("Film grain"),
        "chromatic_aberration" => row("Chromatic aberration"),
        "rain_fix" => row("Rain fix"),
    }
    EXPERIMENTAL("Experimental") {
        "neural_rendering" => row("Neural Rendering"),
        "neural_rendering_scale" => row("Neural Rendering resolution").slider().when(|v| v("neural_rendering") > 0.0),
    }
    SCREEN("Screen") {
        "display_mode" => row("Display mode"),
        "resolution" => row("Resolution"),
        "frame_rate" => row("Frame rate limit"),
        "output_size" => row(""),
        "live_vsync" => row(""),
    }
    BRIGHTNESS("Brightness and HDR") {
        "gamma" => row("Gamma").slider().when(|v| v("hdr") == 0.0),
        "hdr" => row("HDR"),
    }
    CAMERA("Camera") {
        "first_person" => row("First-person view"),
        "first_person_fov" => row("First-person field of view").slider().when(|v| v("first_person") > 0.0),
    }
    OVERLAYS("Overlays") {
        "menu_key" => row("Settings menu key"),
        "first_person_key" => row("First-person key"),
        "perf_overlay" => row("Performance overlay"),
        "panel_scale" => row("Performance overlay size").slider(),
        "panel_key" => row("Performance overlay key"),
        "panel_position" => row("Performance overlay position"),
        "menu_scale" => row("Settings menu size").slider(),
        "panel_transparency" => row("Performance overlay transparency").slider(),
        "overlay_opacity" => row("Settings menu opacity").slider(),
        "menu_theme" => row("Menu colours"),
        "perf_alerts" => row("Performance alerts"),
        "panel_side" => row(""),
    }
    CONTROLLER("Sticks and first person") {
        "left_stick_sensitivity" => row("Left stick sensitivity").slider(),
        "left_stick_curve" => row("Left stick response"),
        "right_stick_sensitivity" => row("Right stick sensitivity").slider(),
        "right_stick_curve" => row("Right stick response"),
        "first_person_button" => row(""),
        "trigger_vibration" => row("Trigger vibration"),
    }
    RENDERING("Rendering") {
        "scaling_mode" => row("Render scale").slider().when(|v| v("upscaler") == 0.0),
        "taa" => row("Temporal anti-aliasing"),
        "motion_blur_limit" => row("Motion blur limit").when(|v| v("motion_blur") > 0.0),
        "motion_blur_scale" => row("Motion blur strength").when(|v| v("motion_blur") > 0.0),
        "sync_interval" => row("Sync interval"),
    }
    SHADOWS("Shadows and ray tracing") {
        "directional_shadow_quality" => row("Sun shadows"),
        "local_shadow_quality" => row("Local light shadows"),
        "rt_directional_shadows" => row("Ray-traced sun shadows"),
        "rt_local_shadows" => row("Ray-traced local shadows"),
        "rt_lod_light_shadows" => row("Ray-traced distant lights"),
        "rt_dynamic_shadows" => row("Ray-traced moving shadows"),
        "bvh_quality" => row("Ray-tracing detail"),
        "directional_screen_space_shadow_quality" => row("On-screen sun shadows"),
        "world_height_shadow_quality" => row("Terrain shadows"),
        "shadow_alpha_shadow_quality" => row("See-through shadows"),
        "shadow_alpha_tinted_shadows" => row("Tinted shadows"),
        "shadow_grass_shadows" => row("Grass shadows"),
        "shadow_long_shadows" => row("Long shadows"),
        "shadow_particle_shadows" => row("Particle shadows"),
        "shadow_soft_shadows" => row("Soft shadows"),
    }
    LIGHTING("Lighting and fog") {
        "global_illumination_quality" => row("Global illumination"),
        "volumetrics_quality" => row("Fog and light shafts"),
        "lighting_quality" => row("Lighting"),
        "volumetrics_lighting_quality" => row("Fog lighting"),
        "volumetrics_raymarch_quality" => row("Fog detail"),
        "volumetrics_raymarch_resolution_unclamped" => row("Uncapped fog resolution"),
        "ambient_lighting_quality" => row("Ambient lighting"),
        "particle_lighting_quality" => row("Particle lighting"),
        "alpha_transmission" => row("Light through thin surfaces"),
        "subsurface_scatter_quality" => row("Light under the skin"),
        "lens_flares_screen_res_div_exponent" => row("Lens flare resolution").reverse(),
        "timecycle_quality" => row("Time of day"),
    }
    WATER("Water and reflections") {
        "water_quality" => row("Water"),
        "reflection_quality" => row("Reflections"),
        "mirror_quality" => row("Mirrors"),
        "water_lighting_quality" => row("Water lighting"),
        "water_reflection_res_x" => row("Water reflection width"),
        "water_reflection_res_y" => row("Water reflection height"),
        "water_reflection_ssr" => row("On-screen reflections on water"),
        "water_simulation_quality" => row("Water movement"),
        "water_surface_wave_sim_quality" => row("Surface waves"),
        "water_tessellation_quality" => row("Water surface detail"),
        "ssro_sample_count" => row("Reflection and shading samples"),
    }
    TEXTURES("Textures and distance") {
        "grass_lod" => row("Grass distance").slider(),
        "lod_scale" => row("Object distance").slider(),
        "tex_lod_scale_global" => row("Texture distance").slider(),
        "tex_lod_scale_mat_high" => row("High-detail material distance").slider(),
        "tex_lod_scale_mat_med" => row("Medium-detail material distance").slider(),
        "tex_lod_scale_mat_low" => row("Low-detail material distance").slider(),
        "tex_lod_scale_buildings" => row("Building texture distance").slider(),
        "tex_lod_scale_objects" => row("Object texture distance").slider(),
        "tex_lod_scale_hd" => row("Detailed model texture distance").slider(),
        "tex_lod_scale_orphan_hd" => row("Standalone model texture distance").slider(),
        "tex_lod_scale_lod" => row("Distant model textures").slider(),
        "tex_lod_scale_slod1" => row("Far model textures, level 1").slider(),
        "tex_lod_scale_slod2" => row("Far model textures, level 2").slider(),
        "tex_lod_scale_slod3" => row("Far model textures, level 3").slider(),
        "tex_lod_scale_slod4" => row("Far model textures, level 4").slider(),
        "texture_quality" => row("Engine texture quality"),
        "texture_streaming_quality" => row("Texture streaming"),
        "max_tex_upgrades_per_frame" => row("Texture upgrades per frame"),
        "manual_mip_bias" => row("Texture detail bias").reverse(),
        "decoration_resolution_shift" => row("Decoration texture resolution").reverse(),
        "small_cull_threshold" => row("Small object cutoff").reverse(),
        "imposter_quality" => row("Distant stand-ins"),
        "sharpen_intensity" => row("Engine sharpening").slider(),
    }
    WORLD("World and people") {
        "particle_quality" => row("Particles"),
        "tree_quality" => row("Trees"),
        "vehicle_hd_count" => row("High-detail vehicles").slider(),
        "vehicle_lod_bias" => row("Vehicle detail bias"),
        "vehicle_max_texture_quality" => row("Vehicle texture limit"),
        "damage_models_enabled" => row("Damage models"),
        "ped_max_texture_quality" => row("Character texture limit"),
        "ped_prop_max_texture_quality" => row("Accessory texture limit"),
        "weapon_max_texture_quality" => row("Weapon texture limit"),
        "hair_gpu_memory_budget" => row("Hair memory budget"),
        "hair_simulation_quality" => row("Hair movement"),
        "fur_display_quality" => row("Fur"),
        "tree_tessellation_enabled" => row("Extra tree geometry"),
        "tessellation" => row("Surface detail"),
        "pom_quality" => row("Surface depth"),
        "decal_quality" => row("Decals"),
        "deepsurface_quality" => row("Snow, mud and sand"),
        "map_msaa" => row("Smooth map edges"),
        "vrs_enabled" => row("Variable-rate shading"),
        "async_compute_enabled" => row("Asynchronous compute"),
        "transfer_queues_enabled" => row("Transfer queues"),
        "desired_fps" => row("Desired frame rate"),
        "graphics_quality_preset" => row("Engine graphics preset"),
    }
}

/// What an option is called.
pub(super) fn label(of: &Setting) -> &'static str {
    entry(of.key).map(|e| e.label).filter(|l| !l.is_empty()).unwrap_or(of.label)
}

/// What the player should know before they choose it.
pub(super) fn notice(key: &str) -> Option<&'static str> {
    (key == "full_reflections").then_some("Heavy on the graphics card: a ray for every pixel, and not for every four.")
}

/// "d-pad up" as "D-pad up".
pub(super) fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

pub(super) fn choice(key: &str, text: &'static str) -> Cow<'static, str> {
    Cow::Borrowed(match (key, text) {
        ("panel_key", "pageup") => "Page Up",
        ("controller_connection", "usb") => "USB",
        (key, _) if key.starts_with("controller_edge_") => return capital(text).into(),
        ("panel_key", "pagedown") => "Page Down",
        ("panel_key", "scrolllock") => "Scroll Lock",
        ("panel_key", "printscreen") => "Print Screen",
        ("panel_key" | "menu_key" | "first_person_key", name) => {
            let mut label = name.to_owned();
            label[..1].make_ascii_uppercase();
            return label.into();
        }
        ("panel_position", "top-left") => "Top left",
        ("panel_position", "top-center") => "Top center",
        ("panel_position", "top-right") => "Top right",
        ("panel_position", "middle-left") => "Middle left",
        ("panel_position", "middle-right") => "Middle right",
        ("panel_position", "bottom-center") => "Bottom center",
        ("panel_position", "bottom-left") => "Bottom left",
        ("panel_position", "bottom-right") => "Bottom right",
        ("upscaler", "off") => "TAAU",
        ("upscaler_mode", "native") => "Native (DLAA)",
        ("render_scale", "mode") => "By mode",
        ("upscaler_sharpening", "1") => "1.0",
        ("texture_detail", "1 level down") => "Half",
        ("texture_detail", "2 levels down") => "Quarter",
        ("decoration_resolution_shift" | "lens_flares_screen_res_div_exponent", shift) => match shift {
            "0" => "Full",
            "1" => "Half",
            "2" => "Quarter",
            "3" => "1/8",
            "4" => "1/16",
            _ => shift,
        },
        ("controller_speaker", "on") => "Controller only",
        ("controller_speaker", "both") => "Controller and main output",
        ("resolution", _) => return text.replace('x', "×").into(),
        ("hdr_peak_brightness" | "hdr_paper_white", _) => return format!("{text} nits").into(),
        ("first_person_fov" | "frame_warp_reach", _) => return format!("{text}°").into(),
        (_, "dlss") => "DLSS",
        (_, "fsr") => "FSR",
        (_, "xess") => "XeSS",
        (_, "rcas") => "RCAS",
        (_, "cas") => "CAS",
        (_, "nis") => "NIS",
        (_, "off") => "Off",
        (_, "on") => "On",
        (_, "boost") => "Boost",
        (_, "mini") => "Mini",
        (_, "simple") => "Simple",
        (_, "full") => "Full",
        ("texture_sharpness", "sharp") => "Sharp",
        ("texture_sharpness", "soft") => "Soft",
        (_, "native") => "Native",
        (_, "ultra quality") => "Ultra quality",
        (_, "quality") => "Quality",
        (_, "balanced") => "Balanced",
        (_, "performance") => "Performance",
        (_, "ultra performance") => "Ultra performance",
        (_, "borderless") => "Borderless",
        (_, "windowed") => "Windowed",
        ("neural_rendering_style", "natural") => "Natural",
        ("neural_rendering_style", "standard") => "Standard",
        ("neural_rendering_style", "cinematic") => "Cinematic",
        ("menu_theme", "light") => "Light",
        ("menu_theme", "dark") => "Dark",
        (_, "linear") => "Linear",
        (_, "quadratic") => "Quadratic",
        (_, "auto") => "Auto",
        (_, "always") => "Always",
        (_, "low") => "Low",
        (_, "medium") => "Medium",
        (_, "high") => "High",
        (_, "ultra") => "Ultra",
        (key, _) if key.starts_with("controller_") => return capital(text).into(),
        _ => text,
    })
}

/// Numbers to slide along, at most one ("off") among them not one.
fn numbers(choices: &[Choice]) -> bool {
    let numbers = choices.iter().filter(|c| c.text.trim_end_matches('%').parse::<f64>().is_ok()).count();
    numbers >= 5 && numbers + 1 >= choices.len()
}

pub(super) fn kind(of: &Setting) -> Kind {
    match of.choices {
        [a, b] if (a.text, b.text) == ("off", "on") => Kind::Switch,
        choices => match entry(of.key) {
            Some(e) if e.kind == Kind::Slider => Kind::Slider,
            _ if choices.iter().all(|c| c.text.ends_with('%')) && numbers(choices) => Kind::Slider,
            _ => Kind::Stepper,
        },
    }
}

/// Its choices from the least to the most.
pub(super) fn order(of: &Setting) -> Vec<usize> {
    let mut indices: Vec<_> = (0..of.choices.len()).collect();
    // Names without an order of size: as the launcher has them.
    if matches!(of.key, "panel_key" | "panel_position" | "panel_side" | "menu_key" | "first_person_key" | "first_person_button") {
        return indices;
    }
    indices.sort_by(|&a, &b| of.choices[a].value.total_cmp(&of.choices[b].value));
    if entry(of.key).is_some_and(|e| e.descending) {
        indices.reverse();
    }
    // The game has its full size as nought, before all the fractions.
    if of.key == "scaling_mode" {
        indices.rotate_left(1);
    }
    indices
}

/// Whether it does something with what the others are.
pub(super) fn relevant(key: &str, value: &dyn Fn(&str) -> f64) -> bool {
    entry(key).is_none_or(|e| (e.visible)(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_game::settings::SETTINGS;

    #[test]
    fn every_key_stands_once_and_is_an_option_or_a_control() {
        let mut seen = std::collections::HashSet::new();
        for (page, groups) in PAGES {
            for key in groups.iter().flat_map(|g| g.keys) {
                assert!(seen.insert(*key), "{key} stands twice");
                let control = super::super::controls::leaf_keys().any(|k| k == *key);
                assert!(control || SETTINGS.iter().any(|s| s.key == *key), "{page}: there is no {key}");
            }
        }
        let left: Vec<_> = SETTINGS.iter().filter(|s| !(s.at_launch() || s.ini_only() || seen.contains(s.key) || s.key.starts_with("controller_remap_"))).map(|s| s.key).collect();
        assert!(left.is_empty(), "nobody has given these a place: {left:?}");
    }

    #[test]
    fn right_is_more_and_every_choice_is_there() {
        for of in SETTINGS {
            let mut all = order(of);
            all.sort_unstable();
            assert_eq!(all, (0..of.choices.len()).collect::<Vec<_>>(), "{}", of.key);
        }
        let of = |key: &str| SETTINGS.iter().find(|s| s.key == key).unwrap();
        let steps = |key: &str| order(of(key)).into_iter().map(|i| choice(key, of(key).choices[i].text).into_owned()).collect::<Vec<_>>();
        assert_eq!(steps("texture_detail"), ["Quarter", "Half", "Full"]);
        assert_eq!(steps("upscaler_mode").last().unwrap(), "Native (DLAA)");
        assert_eq!((kind(of("full_reflections")), kind(of("draw_scale")), kind(of("upscaler"))), (Kind::Switch, Kind::Slider, Kind::Stepper));
        assert!(notice("full_reflections").is_some() && notice("upscaler").is_none());
    }

    #[test]
    fn what_does_nothing_now_is_not_shown() {
        let ours = |scale: f64| move |key: &str| if key == "render_scale" { scale } else { 1.0 };
        assert!(!relevant("upscaler_mode", &|_| 0.0) && relevant("upscaler_mode", &ours(0.0)) && !relevant("upscaler_mode", &ours(0.7)));
        assert!(!relevant("render_scale", &|_| 0.0) && relevant("render_scale", &ours(0.0)));
        assert!(relevant("scaling_mode", &|_| 0.0) && !relevant("scaling_mode", &|_| 1.0));
        assert!(!relevant("ray_regeneration_water", &|_| 0.0) && relevant("vignette", &|_| 0.0));
    }
}
