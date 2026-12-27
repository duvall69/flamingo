//! What stands on the Flamingo screen of the pause menu: its tabs, their sections and rows, in order, as F10 has them. A new option needs one word here.
//!
//! A row names an option by its key in `settings.ini`; what it is called is F10's. One that does nothing on this PC (NVIDIA's on an AMD card) has no
//! row, and a section or tab without rows is left out.

pub(super) struct Section {
    pub(super) title: &'static str,
    pub(super) rows: &'static [&'static str],
}

pub(super) struct Tab {
    pub(super) title: &'static str,
    pub(super) sections: &'static [Section],
    /// The settings of keyboard and mouse (`bindings.ini`) above them.
    pub(super) controls: bool,
}

const fn section(title: &'static str, rows: &'static [&'static str]) -> Section {
    Section { title, rows }
}

const fn tab(title: &'static str, sections: &'static [Section]) -> Tab {
    Tab { title, sections, controls: false }
}

pub(super) const TABS: &[Tab] = &[
    tab(
        "Image",
        &[
            section("Upscaling", &["upscaler", "upscaler_mode", "render_scale", "upscaler_sharpening", "upscaler_sharpener"]),
            section("Smoothness", &["frame_generation", "frame_generator", "reflex", "frame_warp"]),
        ],
    ),
    tab(
        "Ray Tracing",
        &[
            section("Ray Reconstruction", &["ray_reconstruction"]),
            section(
                "AMD Ray Regeneration",
                &["ray_regeneration_quality", "ray_regeneration_reflections", "ray_regeneration_water", "ray_regeneration_shadows", "ray_regeneration_light"],
            ),
            section("Rays", &["bvh_quality", "rt_directional_shadows", "rt_local_shadows", "rt_dynamic_shadows", "rt_lod_light_shadows"]),
        ],
    ),
    tab(
        "Quality",
        &[
            section("Shadows", &["directional_shadow_quality", "sun_shadow_sharpness", "local_shadow_quality", "shadow_soft_shadows", "shadow_long_shadows"]),
            section("Light", &["global_illumination_quality", "lighting_quality", "volumetrics_quality"]),
            section("Reflections", &["reflection_quality", "full_reflections", "water_quality", "mirror_quality"]),
        ],
    ),
    tab(
        "Detail",
        &[
            section("Distance and crowds", &["draw_scale", "crowd_density", "traffic_density"]),
            section("Textures", &["texture_detail", "texture_sharpness", "anisotropic_filtering"]),
        ],
    ),
    tab(
        "Effects",
        &[
            section("Lens", &["motion_blur", "depth_of_field", "lens_flares", "chromatic_aberration", "film_grain", "color_filter"]),
            section("Screen edges", &["vignette", "aim_vignette", "dark_edges"]),
            section("Weather", &["heat_haze", "rain_fix"]),
        ],
    ),
    tab(
        "Screen",
        &[
            section("Screen", &["display_mode", "resolution", "output_size", "frame_rate", "live_vsync"]),
            section("Brightness and HDR", &["gamma", "hdr"]),
            section("Camera", &["first_person", "first_person_fov"]),
        ],
    ),
    tab(
        "Overlays",
        &[
            section("Performance (F9)", &["perf_overlay", "panel_scale", "panel_position", "panel_side", "panel_transparency", "perf_alerts", "panel_key"]),
            section("Settings menu (F10)", &["menu_theme", "menu_scale", "overlay_opacity", "menu_key"]),
        ],
    ),
    Tab { title: "Mouse & Keyboard", sections: &[section("Camera", &["first_person_key"])], controls: true },
    tab(
        "Controller",
        &[
            section("Sticks", &["left_stick_sensitivity", "left_stick_curve", "right_stick_sensitivity", "right_stick_curve"]),
            section("Buttons and vibration", &["first_person_button", "trigger_vibration"]),
        ],
    ),
];
