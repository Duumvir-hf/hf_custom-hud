//! `Modloader/config/dynamic_hud.json` - the handful of numbers the dashboard runs on.
//!
//! Values are taken as written; only a non-finite number falls back to its default, because NaN
//! would silently hide a gauge.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub(crate) const PATH: &str = "Modloader/config/dynamic_hud.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub enabled: bool,
    /// The engine temperature that fills the temperature dial (vanilla overheat threshold 500.0;
    /// hf_tuning's per-engine thresholds are baked into patched instructions and cannot be read).
    pub engine_temp_max: f32,
    /// The thrust multiplier of the afterburner (Shift); the R-150 dial reads the current thrust as
    /// a fraction of `bank thrust * this`.
    pub afterburner_multiplier: f32,
    /// Extra horizontal nudge of the dashboard frame, relative to the battle ship panel (pixels).
    pub frame_offset_x: f32,
    /// Extra vertical nudge of the dashboard frame, relative to the battle ship panel (pixels).
    pub frame_offset_y: f32,
    /// One line per battle with the four raw values and the frame position.
    pub verbose_logging: bool,
    /// Keys the mod does not know.
    #[serde(flatten)]
    pub unknown: std::collections::HashMap<String, serde_json::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            engine_temp_max: 500.0,
            afterburner_multiplier: 2.0,
            frame_offset_x: 0.0,
            frame_offset_y: 0.0,
            verbose_logging: false,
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
        config.afterburner_multiplier =
            finite(self.afterburner_multiplier, defaults.afterburner_multiplier);
        config.frame_offset_x = finite(self.frame_offset_x, defaults.frame_offset_x);
        config.frame_offset_y = finite(self.frame_offset_y, defaults.frame_offset_y);
        config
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
            "hf_dynamic_hud: afterburner_multiplier {} is not above 0; the R-150 needle is pinned at full",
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
        assert_eq!(config.engine_temp_max, 500.0);
        assert_eq!(config.afterburner_multiplier, 2.0);
        assert_eq!(config.frame_offset_x, 0.0);
        assert_eq!(config.frame_offset_y, 0.0);
        assert!(!config.verbose_logging, "a fresh install stays quiet");
        assert!(config.unknown.is_empty());
    }

    #[test]
    fn the_shipped_config_parses_and_matches_the_defaults() {
        let config: Config =
            serde_json::from_str(include_str!("../release/Modloader/config/dynamic_hud.json"))
                .expect("the shipped config parses");
        assert_eq!(config, Config::default());
    }

    #[test]
    fn non_finite_numbers_fall_back() {
        let config = Config {
            engine_temp_max: f32::NAN,
            afterburner_multiplier: f32::INFINITY,
            frame_offset_x: f32::NEG_INFINITY,
            frame_offset_y: f32::NAN,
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
    }
}
