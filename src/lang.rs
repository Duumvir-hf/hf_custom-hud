//! The game's UI language, read once from the root `Config.ini`.
//!
//! HighFleet keeps its own choice in `Config.ini` next to the executable, as `CORE_LANGUAGE=1` for
//! Russian and `CORE_LANGUAGE=0` (or no line at all) for English. That is the file the options
//! screen rewrites when the player changes the language, so it is already correct by the time the
//! mod loads; the mod reads it once at startup and never again, because every sprite handle it
//! resolves is cached for the session anyway.
//!
//! English builds look for the localised artwork (`example2_panel_eng`, `avion_main_eng`); see
//! `hud::ENGLISH_ART`. Missing English art falls back to the Russian name instead of hiding the
//! dashboard.

use std::sync::atomic::{AtomicBool, Ordering};

/// English unless the ini says Russian: that is the file's own default, and a mod that cannot read
/// the file must not leave a Russian-only dashboard on an English install.
static ENGLISH: AtomicBool = AtomicBool::new(true);

/// True when the dashboard should ask for the English artwork.
pub(crate) fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Reads the language out of the game's `Config.ini`, next to the executable.
///
/// Called once from `init`, before any hook can draw.
pub(crate) fn detect() {
    let path = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|directory| directory.join("Config.ini")));
    let Some(path) = path else {
        log::warn!("hf_dynamic_hud: cannot locate the game directory; assuming english");
        return;
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let russian = is_russian(&text);
            ENGLISH.store(!russian, Ordering::Relaxed);
            log::info!(
                "hf_dynamic_hud: language {} ({} {})",
                if russian { "russian" } else { "english" },
                path.display(),
                if russian {
                    "CORE_LANGUAGE=1"
                } else {
                    "no CORE_LANGUAGE or 0"
                }
            );
        }
        Err(error) => {
            ENGLISH.store(true, Ordering::Relaxed);
            log::warn!(
                "hf_dynamic_hud: cannot read {} ({error}); assuming english",
                path.display()
            );
        }
    }
}

/// Whether the ini selects Russian (`CORE_LANGUAGE=1`); anything else, including a missing line, is
/// English.
fn is_russian(ini: &str) -> bool {
    ini.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        key.trim().eq_ignore_ascii_case("CORE_LANGUAGE") && value.trim() == "1"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_is_russian_and_zero_or_absent_is_english() {
        assert!(is_russian("{\nCORE_LANGUAGE=1\n}"));
        assert!(!is_russian("{\nCORE_LANGUAGE=0\n}"));
        assert!(!is_russian("{\nCORE_INIT_LEVEL=Title.seria\n}"));
        assert!(!is_russian(""));
    }

    #[test]
    fn spaces_and_case_do_not_matter() {
        assert!(is_russian("  core_language = 1  \n"));
        assert!(!is_russian("CORE_LANGUAGE = 0"));
        // Only the exact value 1 selects Russian; 10 is not a language id.
        assert!(!is_russian("CORE_LANGUAGE=10"));
    }

    #[test]
    fn only_the_exact_key_matches() {
        assert!(!is_russian("CORE_LANGUAGE_OLD=1"));
        assert!(!is_russian("X_CORE_LANGUAGE=1"));
        assert!(is_russian("CORE_LANGUAGE=1"));
    }
}
