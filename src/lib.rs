//! HighFleet Steam 1.163 - **pre-release HUD**.
//!
//! The pre-release builds drew a cockpit dashboard around the battle ship panel: a 547 x 402 frame
//! with the ship screen, a missile-alert plaque, and four live dials (R-150 thrust, altitude, engine
//! temperature, fuel). The artwork and the gauge machinery are still in 1.163, but the frame itself
//! was dropped from the code - no executable string references `avion_main`.
//!
//! This mod draws that frame around the ordinary battle ship panel and drives its needles:
//!
//! * the left battle ship panel blit (`0x1403090fc`), which only runs when the game actually drew
//!   the panel, so the dashboard also disappears with the battle HUD;
//! * the frame's transparent screen cut-out is exactly the vanilla 350 x 300 ship panel, so the
//!   dashboard wraps it instead of replacing it;
//! * four needles are rotated from live ship data (see `hud.rs` for every field).
//!
//! Config: `Modloader/config/dynamic_hud.json`.

highfleet_mod_api::export_logger!();

mod config;
mod hud;
mod mem;

use std::sync::atomic::{AtomicBool, Ordering};

use patchy::PatchSession;

const IMAGE_BASE: usize = 0x1_4000_0000;
const _: () = assert!(IMAGE_BASE == 0x140000000);

static SUPPORTED_VERSION: AtomicBool = AtomicBool::new(false);
/// True only when the loader named a *different* known version; an unknown/empty string is treated
/// as the current build (the Modloader cannot always identify a repacked executable, and the hook
/// sites are byte-checked anyway).
static KNOWN_OTHER_VERSION: AtomicBool = AtomicBool::new(false);
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Waits for `bytes` to appear at `address` (the Steam build unpacks itself during loader start).
fn wait_for(address: usize, bytes: &[u8]) -> Result<(), String> {
    let mut problem = String::from("not readable");
    for attempt in 0..=20 {
        if mem::readable(address, bytes.len()) {
            // SAFETY: just proved readable for exactly this length.
            let current = unsafe { std::slice::from_raw_parts(address as *const u8, bytes.len()) };
            if current == bytes {
                if attempt > 0 {
                    log::info!("hf_dynamic_hud: {address:#x} matched after {attempt} retr(ies)");
                }
                return Ok(());
            }
            problem = format!("bytes {current:02x?} differ from the Steam 1.163 build");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(format!("{address:#x}: {problem}; not patched"))
}

unsafe fn install() -> Result<(), String> {
    wait_for(hud::CALL_SITE, &hud::CALL_BYTES)?;

    let mut session = PatchSession::new();
    // SAFETY: the five bytes were verified above.
    match unsafe {
        session.detour_trampoline(hud::CALL_SITE, hud::CALL_BYTES.len(), hud::trampoline())
    } {
        Ok(_) => log::info!(
            "hf_dynamic_hud: left battle panel blit hooked at {:#x}",
            hud::CALL_SITE
        ),
        Err(error) => return Err(format!("panel hook not prepared: {error}")),
    }

    // SAFETY: the sites were verified above; the session installs as one batch.
    match unsafe { session.install_permanently() } {
        Ok(()) => Ok(()),
        Err(error) => Err(format!("not installed: {error}")),
    }
}

#[no_mangle]
unsafe extern "C" fn version(version: *const std::ffi::c_char) -> bool {
    // SAFETY: the loader passes a live NUL-terminated version string (or null).
    let name = if version.is_null() {
        String::new()
    } else {
        unsafe { std::ffi::CStr::from_ptr(version) }
            .to_string_lossy()
            .into_owned()
    };
    let supported = name == "Steam 1.163";
    let unknown = name.is_empty() || name.eq_ignore_ascii_case("unknown");
    SUPPORTED_VERSION.store(supported, Ordering::Relaxed);
    KNOWN_OTHER_VERSION.store(!supported && !unknown, Ordering::Relaxed);
    // Accept unless the loader named a different *known* version; the hook site is byte-checked.
    !KNOWN_OTHER_VERSION.load(Ordering::Relaxed)
}

#[no_mangle]
unsafe extern "C" fn init() -> bool {
    // SAFETY: a null module name asks for the main module.
    let image_base =
        unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(std::ptr::null()) }
            as usize;
    let supported = SUPPORTED_VERSION.load(Ordering::Relaxed);
    log::info!(
        "hf_dynamic_hud v{}: image base {image_base:#x}, version {}",
        env!("CARGO_PKG_VERSION"),
        if supported {
            "Steam 1.163"
        } else if KNOWN_OTHER_VERSION.load(Ordering::Relaxed) {
            "a different known version"
        } else {
            "unreported (assuming Steam 1.163)"
        }
    );
    if KNOWN_OTHER_VERSION.load(Ordering::Relaxed) {
        log::error!(
            "hf_dynamic_hud: the loader reported a different known game version; not started"
        );
        return false;
    }
    if !supported {
        log::warn!(
            "hf_dynamic_hud: the Modloader could not identify the executable; continuing with the \
             compiled Steam 1.163 addresses (the hook site is byte-checked)"
        );
    }
    if image_base != IMAGE_BASE {
        log::error!(
            "hf_dynamic_hud: unexpected image base {image_base:#x} (want {IMAGE_BASE:#x}); not started"
        );
        return false;
    }

    let config = config::load();
    for (key, _) in &config.unknown {
        log::warn!(
            "hf_dynamic_hud: ignoring unknown config key '{key}' - valid keys: enabled, \
             engine_temp_max, afterburner_multiplier, frame_offset_x, frame_offset_y, \
             verbose_logging"
        );
    }
    if !config.enabled {
        log::info!("hf_dynamic_hud: disabled in {}", config::PATH);
        return true;
    }
    if INSTALLED.load(Ordering::Relaxed) {
        return true;
    }
    log::info!(
        "hf_dynamic_hud: engine temp full scale {:.0}, afterburner x{:.2}, frame offset ({:.0}, {:.0}), \
         verbose={}",
        config.engine_temp_max,
        config.afterburner_multiplier,
        config.frame_offset_x,
        config.frame_offset_y,
        config.verbose_logging
    );
    config::install(config);

    match unsafe { install() } {
        Ok(()) => {
            INSTALLED.store(true, Ordering::Relaxed);
            log::info!("hf_dynamic_hud: installed; the pre-release dashboard is back");
            true
        }
        Err(error) => {
            log::error!("hf_dynamic_hud: not installed: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_base_is_the_1163_one() {
        assert_eq!(IMAGE_BASE, 0x140000000);
    }
}
