//! `Modloader/config/dynamic_hud.json` - the handful of numbers the dashboards run on, plus the
//! two layouts ([`crate::layout`]) that say where every frame, window, needle and lamp goes.
//!
//! Values are taken as written; only a non-finite number falls back to its default, because NaN
//! would silently hide a gauge.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::layout::{LargeLayout, SmallLayout};

pub(crate) const PATH: &str = "Modloader/config/dynamic_hud.json";

/// Which pre-release cockpit to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Dashboard {
    /// Draw nothing at all - the mod installs no hook, so the battle HUD is stock.
    Vanilla,
    /// The later pre-release cockpit, the small `avion_main` frame that ships in the game files.
    Small,
    /// The earlier pre-release cockpit, reconstructed from a video still - the large frame that
    /// needs `Media/Tex/Midground6.png` and `Media/Tex/Midground6.res`.
    Large,
}

impl Default for Dashboard {
    fn default() -> Self {
        Dashboard::Small
    }
}

/// Which of `DrawBattleShipPanel`'s three full-panel composites the mod skips. `None` is the
/// default: the game's own rendering, untouched. Skipping a composite only removes the game's own
/// draw of a panel onto the screen, which is safe on the `large` dashboard (it composites both
/// panels itself) but hides the stock panels on `small` and `vanilla`.
///
/// `both` is `pre` + `post` and stays for compatibility; `all` adds `mid`, the one a real battle
/// actually runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum XraySkip {
    /// Run all three (the game's own rendering) - the default.
    #[default]
    None,
    /// Skip only the draw before the schematic (`DrawVertices1` with the screen-rect shader).
    Pre,
    /// Skip only the draw after the part loop, the composite of a normal battle. **This one also
    /// sets the target's coordinate space**, which the panel's own text is drawn in: skipping it
    /// leaves the text tiny in the target's top-left corner (verified in play 2026-11-29).
    Mid,
    /// Skip only the draw on the empty-profile branch.
    Post,
    /// Skip `pre` and `post`, which leaves the panels showing their raw part textures.
    Both,
    /// Skip all three.
    All,
}

impl XraySkip {
    pub(crate) fn skips_pre(self) -> bool {
        matches!(self, XraySkip::Pre | XraySkip::Both | XraySkip::All)
    }

    pub(crate) fn skips_mid(self) -> bool {
        matches!(self, XraySkip::Mid | XraySkip::All)
    }

    pub(crate) fn skips_post(self) -> bool {
        matches!(self, XraySkip::Post | XraySkip::Both | XraySkip::All)
    }

    pub(crate) fn skips(self, site: crate::hud::CompositeSite) -> bool {
        match site {
            crate::hud::CompositeSite::Pre => self.skips_pre(),
            crate::hud::CompositeSite::Mid => self.skips_mid(),
            crate::hud::CompositeSite::Post => self.skips_post(),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            XraySkip::None => "none",
            XraySkip::Pre => "pre",
            XraySkip::Mid => "mid",
            XraySkip::Post => "post",
            XraySkip::Both => "both",
            XraySkip::All => "all",
        }
    }
}

/// What the `large` dashboard does about the ship panels' backdrop.
///
/// The plate is the game's **own** clear of the panel's render target: `DrawBattleShipPanel` calls
/// `D3DEngine_SetVertexColor` (`0x1400837a0`, really a target clear) with `0xff323c3c` at
/// `0x1402fdffd`. `transparent` turns that colour's alpha to zero, so the target holds only the
/// schematic and the text; `vanilla` leaves the stock dark plate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PanelClear {
    /// Clear the panel to transparent black - the default, and what removes the backdrop.
    #[default]
    Transparent,
    /// Leave the game's `0xff323c3c` clear alone.
    Vanilla,
}

impl PanelClear {
    pub(crate) fn name(self) -> &'static str {
        match self {
            PanelClear::Transparent => "transparent",
            PanelClear::Vanilla => "vanilla",
        }
    }

    pub(crate) fn patches_the_clear(self) -> bool {
        self == PanelClear::Transparent
    }
}

/// Which palette `DrawBattleShipPanel` paints the part silhouettes with.
///
/// 1.163's own palette only colours three `m_category` bits (armour white, fuel blue, ammo yellow)
/// and paints every other part dark grey. The pre-release overview coloured more subsystems (bright
/// green engines, orange guns, pink crew/generator modules) on a lighter grey hull; `prerelease`
/// rebuilds that palette in the same per-part colour block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PanelPalette {
    /// The game's own x-ray palette - the default.
    #[default]
    Vanilla,
    /// The pre-release subsystem palette: armour white, fuel blue, ammo yellow, guns orange, engines
    /// green, crew/generator modules pink, hull and other parts a lighter neutral grey.
    Prerelease,
}

impl PanelPalette {
    pub(crate) fn name(self) -> &'static str {
        match self {
            PanelPalette::Vanilla => "vanilla",
            PanelPalette::Prerelease => "prerelease",
        }
    }

    pub(crate) fn is_prerelease(self) -> bool {
        self == PanelPalette::Prerelease
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub enabled: bool,
    /// `vanilla` (nothing drawn), `small` (the `avion_main` frame, default) or `large` (the
    /// reconstructed earlier dashboard).
    pub dashboard: Dashboard,
    /// The engine temperature that fills the temperature dial (vanilla overheat threshold 500.0;
    /// hf_tuning's per-engine thresholds are baked into patched instructions and cannot be read).
    pub engine_temp_max: f32,
    /// The hottest engine temperature that lights the overheat blinker. Kept separate from
    /// `engine_temp_max` on purpose: at the full scale the engine is already forced into overheat and
    /// cools on the next tick, so a lamp there flashes for one frame (vanilla's own overheat point is
    /// below the dial's full scale).
    pub overheat_lamp_temp: f32,
    /// The thrust multiplier of the afterburner (Shift); the thrust dial reads the current thrust
    /// as a fraction of `bank thrust * this`.
    pub afterburner_multiplier: f32,
    /// Extra horizontal nudge of the dashboard frame, relative to the battle ship panel (pixels).
    pub frame_offset_x: f32,
    /// Extra vertical nudge of the dashboard frame, relative to the battle ship panel (pixels).
    pub frame_offset_y: f32,
    /// How long a needle takes to cover the distance to a new value: `value += (target - value) *
    /// (1 - exp(-dt / seconds))`, so a full-scale move is ~95 % done after three of these. `0` or
    /// less snaps, which is the 1.2.0 behaviour.
    pub needle_smoothing_seconds: f32,
    /// `large` only: draw the two x-ray panels' own dark backdrop (`true`), or draw them
    /// additively like the stock battle ship panels (`false`, default), so a panel adds only its
    /// bright content - the ship schematic and its text - instead of covering the frame art.
    pub xray_background: bool,
    /// `large` only: which of the panel's two in-panel composite draws stay switched off.
    pub xray_skip: XraySkip,
    /// `large` only: what happens to the ship panels' own backdrop - `transparent` (default) turns
    /// the game's clear colour transparent so only the schematic and the text show, `vanilla` leaves
    /// the dark plate.
    pub xray_clear: PanelClear,
    /// `large` only: draw the numbers the x-ray panels print inside themselves (`true`, default) or
    /// skip the 14 text draws, leaving only the schematics. The values move onto the lower gauge pair
    /// (target fuel and FSS charges) instead.
    pub xray_text: bool,
    /// `small` and `large`: draw the pre-release-style bloom halo around the x-ray ship panels -
    /// blurred, additive copies of each panel image (the game's own bloom never sees the HUD layer,
    /// so the panels get none). Off by default, which is the stock unbloomed look.
    pub xray_bloom: bool,
    /// How bright the bloom halo is, as a multiple of the panel image's own brightness: `1.0` adds a
    /// blurred copy of equal energy, `0.0` nothing.
    pub xray_bloom_strength: f32,
    /// How soft the bloom halo is, in panel pixels (the 350 x 300 schematic space): the standard
    /// deviation of the wide blur. It scales with the panel where the panel is drawn enlarged, so
    /// the halo keeps the same proportion to the schematic in both dashboards.
    pub xray_bloom_radius: f32,
    /// The part palette of the x-ray panels: `"vanilla"` (default, the game's own four colours) or
    /// `"prerelease"` (the pre-release subsystem palette). Applies to the game's own panel draws, so
    /// it reaches `vanilla` too.
    pub xray_palette: PanelPalette,
    /// One line per battle with the raw values and the frame position.
    pub verbose_logging: bool,
    /// Installs the draw probes: every sprite whose artwork is at least 100 px on a side, plus the
    /// one-vertex draws right after a ship panel starts rendering. Diagnostic only, off by default -
    /// it hooks two hot renderer functions and can write thousands of lines.
    pub probe_draws: bool,
    /// The `small` cockpit: the `avion_main` frame, its screen cut-out and its four dials.
    pub small: SmallLayout,
    /// The `large` cockpit: the frame, the two ship-panel windows, the eight dials and the lamps.
    pub large: LargeLayout,
    /// Keys the mod does not know.
    #[serde(flatten)]
    pub unknown: std::collections::HashMap<String, serde_json::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            dashboard: Dashboard::default(),
            engine_temp_max: 500.0,
            overheat_lamp_temp: 300.0,
            afterburner_multiplier: 2.0,
            frame_offset_x: 0.0,
            frame_offset_y: 0.0,
            needle_smoothing_seconds: 0.1,
            xray_background: false,
            xray_skip: XraySkip::default(),
            xray_clear: PanelClear::default(),
            xray_text: true,
            xray_bloom: false,
            xray_bloom_strength: 1.0,
            xray_bloom_radius: 6.0,
            xray_palette: PanelPalette::default(),
            verbose_logging: false,
            probe_draws: false,
            small: SmallLayout::default(),
            large: LargeLayout::default(),
            unknown: Default::default(),
        }
    }
}

impl Config {
    /// The config with non-finite numbers replaced by their defaults.
    pub(crate) fn sanitised(&self) -> Config {
        let defaults = Config::default();
        let finite = |value: f32, fallback: f32| {
            if value.is_finite() {
                value
            } else {
                fallback
            }
        };
        let mut config = self.clone();
        config.engine_temp_max = finite(self.engine_temp_max, defaults.engine_temp_max);
        config.overheat_lamp_temp = finite(self.overheat_lamp_temp, defaults.overheat_lamp_temp);
        config.afterburner_multiplier =
            finite(self.afterburner_multiplier, defaults.afterburner_multiplier);
        config.frame_offset_x = finite(self.frame_offset_x, defaults.frame_offset_x);
        config.frame_offset_y = finite(self.frame_offset_y, defaults.frame_offset_y);
        config.needle_smoothing_seconds = finite(
            self.needle_smoothing_seconds,
            defaults.needle_smoothing_seconds,
        );
        config.xray_bloom_strength = finite(self.xray_bloom_strength, defaults.xray_bloom_strength);
        config.xray_bloom_radius = finite(self.xray_bloom_radius, defaults.xray_bloom_radius);
        config.small = self.small.sanitised();
        config.large = self.large.sanitised();
        config
    }
}

impl Dashboard {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Dashboard::Vanilla => "vanilla",
            Dashboard::Small => "small",
            Dashboard::Large => "large",
        }
    }
}

static CURRENT: OnceLock<Config> = OnceLock::new();

/// The live config for the hook. Defaults before `install` is called.
pub(crate) fn get() -> &'static Config {
    CURRENT.get_or_init(Config::default)
}

/// Stores the config read by `init`, before any hook can run.
pub(crate) fn install(config: Config) {
    let _ = CURRENT.set(config);
}

pub(crate) fn load() -> Config {
    let config = match std::fs::read_to_string(PATH) {
        Ok(text) => {
            let text = text.trim_start_matches('\u{feff}');
            serde_json::from_str(text).unwrap_or_else(|error| {
                log::error!("hf_dynamic_hud: bad {PATH}: {error}; using defaults");
                Config::default()
            })
        }
        Err(_) => {
            let config = Config::default();
            if let Ok(text) = serde_json::to_string_pretty(&config) {
                let _ = std::fs::write(PATH, text);
            }
            config
        }
    };
    let config = config.sanitised();
    if !(config.engine_temp_max > 0.0) {
        log::warn!(
            "hf_dynamic_hud: engine_temp_max {} is not above 0; the temperature needle is pinned at full",
            config.engine_temp_max
        );
    }
    if !(config.afterburner_multiplier > 0.0) {
        log::warn!(
            "hf_dynamic_hud: afterburner_multiplier {} is not above 0; the thrust needle is pinned at full",
            config.afterburner_multiplier
        );
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_agreed_ones() {
        let config = Config::default();
        assert!(config.enabled);
        assert_eq!(
            config.dashboard,
            Dashboard::Small,
            "v1.0.0 stays the default"
        );
        assert_eq!(config.engine_temp_max, 500.0);
        assert_eq!(
            config.overheat_lamp_temp, 300.0,
            "the lamp lights before the engine is forced into overheat at the dial's full scale"
        );
        assert_eq!(config.afterburner_multiplier, 2.0);
        assert_eq!(config.frame_offset_x, 0.0);
        assert_eq!(config.frame_offset_y, 0.0);
        assert!(
            !config.xray_background,
            "the panel backdrop stays off: only the schematic and the text show"
        );
        assert!(!config.verbose_logging, "a fresh install stays quiet");
        assert!(config.unknown.is_empty());
        assert!(
            config.xray_text,
            "the panels keep their own text unless asked otherwise"
        );
        assert!(!config.xray_bloom, "the stock unbloomed panels by default");
        assert_eq!(config.xray_bloom_strength, 1.0);
        assert_eq!(config.xray_bloom_radius, 6.0);
    }

    #[test]
    fn the_shipped_config_parses_and_matches_the_defaults() {
        let config: Config =
            serde_json::from_str(include_str!("../release/Modloader/config/dynamic_hud.json"))
                .expect("the shipped config parses");
        assert_eq!(config, Config::default());
    }

    #[test]
    fn the_shipped_config_spells_out_both_layouts() {
        // The template is the documentation: a player copies a dial object from it instead of
        // guessing keys, so every layout section has to be in the file itself.
        let text = include_str!("../release/Modloader/config/dynamic_hud.json");
        let value: serde_json::Value = serde_json::from_str(text).expect("parses");
        for layout in ["small", "large"] {
            let section = value
                .get(layout)
                .unwrap_or_else(|| panic!("the shipped config has no {layout} section"));
            for key in ["frame", "dials"] {
                assert!(section.get(key).is_some(), "{layout}.{key} is missing");
            }
        }
        assert!(value["large"].get("windows").is_some());
        assert!(value["large"].get("gun_dials").is_some());
        assert!(value["large"].get("lamps").is_some());
        assert!(value["large"]["gun_dials"].get("gauges").is_some());
    }

    #[test]
    fn the_dashboard_switch_reads_the_three_names() {
        let vanilla: Config =
            serde_json::from_str(r#"{ "dashboard": "vanilla" }"#).expect("parses");
        assert_eq!(vanilla.dashboard, Dashboard::Vanilla);
        let small: Config = serde_json::from_str(r#"{ "dashboard": "small" }"#).expect("parses");
        assert_eq!(small.dashboard, Dashboard::Small);
        let large: Config = serde_json::from_str(r#"{ "dashboard": "large" }"#).expect("parses");
        assert_eq!(large.dashboard, Dashboard::Large);
        // The pre-1.1 names are gone, and unknown names are rejected instead of silently drawing
        // the wrong dashboard.
        assert!(serde_json::from_str::<Config>(r#"{ "dashboard": "avion" }"#).is_err());
        assert!(serde_json::from_str::<Config>(r#"{ "dashboard": "example2" }"#).is_err());
        assert!(serde_json::from_str::<Config>(r#"{ "dashboard": "large2" }"#).is_err());
    }

    #[test]
    fn non_finite_numbers_fall_back() {
        let config = Config {
            engine_temp_max: f32::NAN,
            overheat_lamp_temp: f32::NAN,
            afterburner_multiplier: f32::INFINITY,
            frame_offset_x: f32::NEG_INFINITY,
            frame_offset_y: f32::NAN,
            xray_bloom_strength: f32::NAN,
            xray_bloom_radius: f32::INFINITY,
            ..Config::default()
        };
        assert_eq!(config.sanitised(), Config::default());
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let config: Config =
            serde_json::from_str(r#"{ "engine_temp_max": 900.0 }"#).expect("parses");
        assert_eq!(config.engine_temp_max, 900.0);
        assert_eq!(config.afterburner_multiplier, 2.0);
        assert_eq!(config.frame_offset_y, 0.0);
        assert_eq!(config.dashboard, Dashboard::Small);
        assert!(!config.xray_background);
    }

    #[test]
    fn the_panel_backdrop_switch_reads_a_boolean() {
        let kept: Config = serde_json::from_str(r#"{ "xray_background": true }"#).expect("parses");
        assert!(
            kept.xray_background,
            "the stock opaque panel is still available"
        );
        let removed: Config =
            serde_json::from_str(r#"{ "xray_background": false }"#).expect("parses");
        assert!(!removed.xray_background);
    }

    #[test]
    fn the_xray_bloom_switch_reads_its_three_keys() {
        let bloom: Config = serde_json::from_str(
            r#"{ "xray_bloom": true, "xray_bloom_strength": 1.5, "xray_bloom_radius": 8.0 }"#,
        )
        .expect("parses");
        assert!(bloom.xray_bloom);
        assert_eq!(bloom.xray_bloom_strength, 1.5);
        assert_eq!(bloom.xray_bloom_radius, 8.0);
        let off: Config = serde_json::from_str(r#"{ "xray_bloom": false }"#).expect("parses");
        assert!(!off.xray_bloom);
        assert_eq!(off.xray_bloom_strength, 1.0, "the defaults stay");
        assert_eq!(off.xray_bloom_radius, 6.0);
        assert!(serde_json::from_str::<Config>(r#"{ "xray_bloom": "yes" }"#).is_err());
    }

    #[test]
    fn the_xray_palette_switch_reads_its_two_names() {
        assert_eq!(PanelPalette::default(), PanelPalette::Vanilla);
        assert!(!PanelPalette::Vanilla.is_prerelease());
        assert!(PanelPalette::Prerelease.is_prerelease());
        let parsed: Config =
            serde_json::from_str(r#"{ "xray_palette": "prerelease" }"#).expect("parses");
        assert_eq!(parsed.xray_palette, PanelPalette::Prerelease);
        let plain: Config =
            serde_json::from_str(r#"{ "xray_palette": "vanilla" }"#).expect("parses");
        assert_eq!(plain.xray_palette, PanelPalette::Vanilla);
        assert!(serde_json::from_str::<Config>(r#"{ "xray_palette": "rainbow" }"#).is_err());
        assert_eq!(PanelPalette::Prerelease.name(), "prerelease");
    }

    #[test]
    fn the_panel_clear_switch_reads_its_two_names() {
        assert_eq!(PanelClear::default(), PanelClear::Transparent);
        assert!(PanelClear::Transparent.patches_the_clear());
        assert!(!PanelClear::Vanilla.patches_the_clear());
        let parsed: Config =
            serde_json::from_str(r#"{ "xray_clear": "vanilla" }"#).expect("parses");
        assert_eq!(parsed.xray_clear, PanelClear::Vanilla);
        assert!(serde_json::from_str::<Config>(r#"{ "xray_clear": "d3d" }"#).is_err());
        assert_eq!(PanelClear::Transparent.name(), "transparent");
    }

    #[test]
    fn the_composite_skip_switch_reads_the_names() {
        assert_eq!(XraySkip::default(), XraySkip::None);
        assert!(XraySkip::Both.skips_pre() && XraySkip::Both.skips_post());
        assert!(!XraySkip::Both.skips_mid(), "both stays pre + post");
        assert!(
            XraySkip::All.skips_pre() && XraySkip::All.skips_mid() && XraySkip::All.skips_post()
        );
        assert!(
            XraySkip::Pre.skips_pre() && !XraySkip::Pre.skips_mid() && !XraySkip::Pre.skips_post()
        );
        assert!(XraySkip::Mid.skips_mid() && !XraySkip::Mid.skips_pre());
        assert!(!XraySkip::Post.skips_pre() && XraySkip::Post.skips_post());
        assert!(!XraySkip::None.skips_pre() && !XraySkip::None.skips_post());
        assert!(!XraySkip::None.skips_mid());
        let parsed: Config = serde_json::from_str(r#"{ "xray_skip": "mid" }"#).expect("parses");
        assert_eq!(parsed.xray_skip, XraySkip::Mid);
        assert_eq!(XraySkip::Mid.name(), "mid");
        assert!(serde_json::from_str::<Config>(r#"{ "xray_skip": "prepost" }"#).is_err());
    }
}
