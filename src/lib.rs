//! HighFleet Steam 1.163 - **pre-release HUD**.
//!
//! The pre-release builds drew a cockpit dashboard around the battle ship panel. Two of them are
//! reconstructed here, selected by `dashboard` in the config:
//!
//! * `small` (default) - the later cockpit: a 547 x 402 frame with the ship screen, a missile-alert
//!   plaque and four live dials (R-150 thrust, altitude, engine temperature, fuel). Its artwork and
//!   gauge machinery are still in 1.163, but the frame itself was dropped from the code - no
//!   executable string references `avion_main`.
//! * `large` - the earlier cockpit: a 1060 x 338 frame at the bottom-left with РАСХОД, altitude,
//!   engine temperature, MW and fuel dials, four gauges (the two fire groups' magazines and the
//!   target's fuel and FSS charges) and the overheat and fire lamps. None of its artwork ships, so
//!   it is shipped as `Media/Tex/Midground6.png` (declared by `Media/Tex/Midground6.res`, a file
//!   `media.res` already includes but vanilla leaves out).
//! * `vanilla` - nothing is drawn and no hook is installed: the battle HUD stays stock.
//!
//! The dashboards hang off the same detour - the left battle ship panel blit (`0x1403090fc`), which
//! only runs when the game actually drew the panel, so a dashboard also disappears with the battle
//! HUD. Nothing else is patched for the drawing: the gauges read live creature/part fields.
//!
//! Config: `Modloader/config/dynamic_hud.json`.

highfleet_mod_api::export_logger!();

mod avion;
mod config;
mod example2;
mod guns;
mod hud;
mod lang;
mod layout;
mod mem;

use std::sync::atomic::{AtomicBool, Ordering};

use patchy::{PatchSession, Trampoline};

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

unsafe fn install(config: &config::Config) -> Result<(), String> {
    let mut session = PatchSession::new();

    if config.dashboard != config::Dashboard::Vanilla {
        wait_for(hud::CALL_SITE, &hud::CALL_BYTES)?;
        // SAFETY: the five bytes were verified above.
        match unsafe {
            session.detour_trampoline(
                hud::CALL_SITE,
                hud::CALL_BYTES.len(),
                hud::trampoline(config.dashboard, config.xray_bloom),
            )
        } {
            Ok(_) => log::info!(
                "hf_dynamic_hud: left battle panel blit hooked at {:#x}",
                hud::CALL_SITE
            ),
            Err(error) => return Err(format!("panel hook not prepared: {error}")),
        }
    }

    if config.dashboard == config::Dashboard::Large {
        // The target panel moves into the dashboard's own screen, so its stock blit is suppressed.
        wait_for(hud::TARGET_CALL_SITE, &hud::TARGET_CALL_BYTES)?;
        // SAFETY: the five bytes were verified above.
        match unsafe {
            session.detour_trampoline(
                hud::TARGET_CALL_SITE,
                hud::TARGET_CALL_BYTES.len(),
                hud::target_trampoline(),
            )
        } {
            Ok(_) => log::info!(
                "hf_dynamic_hud: right battle panel blit hooked at {:#x} (drawn inside the frame)",
                hud::TARGET_CALL_SITE
            ),
            Err(error) => return Err(format!("target panel hook not prepared: {error}")),
        }

        // The panels' backdrop is the game's **own clear** of the panel's render target
        // (`D3DEngine_SetVertexColor`, really `ClearRenderTargetView`, with `0xff323c3c`), so the
        // fix is four bytes of that immediate - and the noise/scanline layer that
        // `DrawBattleShipPanel` paints over the panel is skipped.
        if !config.xray_background {
            if config.xray_clear.patches_the_clear() {
                match hud::patch_panel_clear_colour() {
                    Ok(()) => log::info!(
                        "hf_dynamic_hud: ship-panel backdrop cleared: the game's own clear colour at \
                         {:#x} is now transparent",
                        hud::PANEL_CLEAR_COLOUR_SITE
                    ),
                    Err(error) => log::warn!("hf_dynamic_hud: {error}"),
                }
            } else {
                log::info!(
                    "hf_dynamic_hud: xray_clear 'vanilla' - the ship panels keep the game's dark \
                     backdrop"
                );
            }

            wait_for(hud::NOISE_SITE, &hud::NOISE_BYTES)?;
            // SAFETY: the prologue bytes were verified above.
            match unsafe {
                session.detour_trampoline(
                    hud::NOISE_SITE,
                    hud::NOISE_BYTES.len(),
                    hud::noise_trampoline(),
                )
            } {
                Ok(_) => log::info!(
                    "hf_dynamic_hud: ship-panel noise layer hooked at {:#x} (the windows keep only \
                     the schematic and the text)",
                    hud::NOISE_SITE
                ),
                Err(error) => return Err(format!("noise hook not prepared: {error}")),
            }

            if config.probe_draws {
                wait_for(hud::PANEL_SITE, &hud::PANEL_BYTES)?;
                // SAFETY: the prologue bytes were verified above.
                match unsafe {
                    session.detour_trampoline(
                        hud::PANEL_SITE,
                        hud::PANEL_BYTES.len(),
                        hud::panel_trampoline(),
                    )
                } {
                    Ok(_) => log::info!(
                        "hf_dynamic_hud: ship-panel render hooked at {:#x} (probe only)",
                        hud::PANEL_SITE
                    ),
                    Err(error) => log::warn!(
                        "hf_dynamic_hud: panel probe hook not prepared: {error}; the dashboard runs \
                         without it"
                    ),
                }
            }
        }

        // `xray_text: false` empties both x-ray panels: the 14 text draws inside
        // `DrawBattleShipPanel` are skipped, so only the schematics remain (the target fuel/FSS
        // numbers move onto the lower gauge pair). All 14 sites are verified first, because a
        // half-stripped panel would be worse than either state; a mismatch leaves the text alone
        // and keeps the dashboard.
        if !config.xray_text {
            let mut complete = true;
            for (address, bytes) in hud::PANEL_TEXT_SITES.iter() {
                if let Err(error) = wait_for(*address, bytes) {
                    log::warn!(
                        "hf_dynamic_hud: xray_text off, but the panel text could not be verified: \
                         {error}; the panels keep their text"
                    );
                    complete = false;
                    break;
                }
            }
            if complete {
                for (address, bytes) in hud::PANEL_TEXT_SITES.iter() {
                    // SAFETY: the call bytes were verified above.
                    match unsafe {
                        session.detour_trampoline(
                            *address,
                            bytes.len(),
                            hud::skip_trampoline(*address + bytes.len()),
                        )
                    } {
                        Ok(_) => {}
                        Err(error) => {
                            return Err(format!("panel text skip not prepared: {error}"));
                        }
                    }
                }
                log::info!(
                    "hf_dynamic_hud: xray_text off - all {} ship-panel text draws are skipped",
                    hud::PANEL_TEXT_SITES.len()
                );
            }
        }
    }

    // The three in-panel composite draws of `DrawBattleShipPanel`: the one before the part loop,
    // the one after it (the normal battle path) and the one on the empty-profile branch. They are
    // not dashboard-specific - they change how the game draws its own ship panels, so they apply to
    // every dashboard, `vanilla` included. `none` (the default) leaves the game's rendering alone;
    // `both` leaves the parts with their raw textures instead of the x-ray look (see
    // `docs/xray-raw-textures.md`), `all` additionally drops the normal battle composite.
    for (site, address, bytes, resume) in hud::PANEL_COMPOSITE_SITES.iter() {
        if !config.xray_skip.skips(*site) {
            continue;
        }
        wait_for(*address, bytes)?;
        // SAFETY: the call bytes were verified above.
        match unsafe {
            session.detour_trampoline(*address, bytes.len(), hud::skip_trampoline(*resume))
        } {
            Ok(_) => {
                log::info!("hf_dynamic_hud: ship-panel composite {site:?} skipped at {address:#x}")
            }
            Err(error) => return Err(format!("panel composite skip not prepared: {error}")),
        }
    }

    // The pre-release part palette: replaces `DrawBattleShipPanel`'s colour-selection block with
    // the subsystem colours. Not dashboard-specific (the panel render is the game's), so it works
    // for every dashboard, `vanilla` included.
    if config.xray_palette.is_prerelease() {
        wait_for(hud::PALETTE_SITE, &hud::PALETTE_BLOCK)?;
        // SAFETY: the 147 block bytes were verified above.
        match unsafe {
            session.detour_trampoline(
                hud::PALETTE_SITE,
                hud::PALETTE_BLOCK.len(),
                hud::palette_trampoline(),
            )
        } {
            Ok(_) => log::info!(
                "hf_dynamic_hud: x-ray palette 'prerelease' installed at {:#x} (subsystem colours \
                 for the ship-panel part loop)",
                hud::PALETTE_SITE
            ),
            Err(error) => return Err(format!("x-ray palette hook not prepared: {error}")),
        }
        // The layer brightness lift: pick max R,G,B instead of min, so the grey hull keeps its
        // upper-layer brightening while saturated subsystem colours are not washed to pale yellow.
        wait_for(hud::PALETTE_LIFT_SITE, &hud::PALETTE_LIFT_BLOCK)?;
        // SAFETY: the 33 block bytes were verified above.
        match unsafe { session.overwrite(hud::PALETTE_LIFT_SITE, &hud::PALETTE_LIFT_PATCH) } {
            Ok(_) => log::info!(
                "hf_dynamic_hud: x-ray palette 'prerelease': brightness lift now keyed on the \
                 max channel at {:#x} (hull stays lifted, colours stay saturated)",
                hud::PALETTE_LIFT_SITE
            ),
            Err(error) => return Err(format!("x-ray lift patch not prepared: {error}")),
        }
    }

    // The probes are a diagnostic for `verbose_logging`; a quiet run of the same configuration has
    // nothing to install at all.
    if config.xray_skip == config::XraySkip::None
        && config.dashboard == config::Dashboard::Vanilla
        && !config.xray_palette.is_prerelease()
        && !config.verbose_logging
    {
        log::info!("hf_dynamic_hud: nothing to install for this configuration");
        return Ok(());
    }

    // Diagnostic: log every sprite big enough to be a full-panel plate, so a panel's draws can be
    // named from a play log instead of guessed at. Opt-in (`probe_draws`) and non-fatal - it hooks
    // two hot renderer functions, so a probe must never cost the mod.
    if config.probe_draws {
        let probes: [(&str, usize, &[u8], Trampoline); 3] = [
            (
                "big-quad",
                hud::QUAD_PROBE_SITE,
                &hud::QUAD_PROBE_BYTES,
                hud::quad_probe_trampoline(),
            ),
            (
                "one-vertex",
                hud::VERTEX_ONE_SITE,
                &hud::VERTEX_ONE_BYTES,
                hud::vertex_one_trampoline(),
            ),
            (
                "one-vertex-to-default",
                hud::VERTEX_TARGET_SITE,
                &hud::VERTEX_TARGET_BYTES,
                hud::vertex_target_trampoline(),
            ),
        ];
        for (label, address, bytes, trampoline) in probes {
            match wait_for(address, bytes) {
                Ok(()) => {
                    // SAFETY: the stolen instructions were verified above.
                    match unsafe { session.detour_trampoline(address, bytes.len(), trampoline) } {
                        Ok(_) => log::info!(
                            "hf_dynamic_hud: {label} probe installed at {address:#x} \
                             (verbose_logging)"
                        ),
                        Err(error) => log::warn!(
                            "hf_dynamic_hud: {label} probe not prepared: {error}; the dashboard \
                             runs without it"
                        ),
                    }
                }
                Err(error) => log::warn!(
                    "hf_dynamic_hud: {label} probe skipped: {error}; the dashboard runs without it"
                ),
            }
        }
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
    // The language decides which frame art the dashboard asks for (`avion_main_eng`, ...), so it
    // has to be known before the first draw - which is also before any hook exists.
    lang::detect();
    for (key, _) in &config.unknown {
        log::warn!(
            "hf_dynamic_hud: ignoring unknown config key '{key}' - valid keys: enabled, \
             dashboard, engine_temp_max, overheat_lamp_temp, afterburner_multiplier, frame_offset_x, \
             frame_offset_y, needle_smoothing_seconds, xray_background, xray_skip, xray_clear, \
             xray_text, xray_bloom, xray_bloom_strength, xray_bloom_radius, xray_palette, \
             verbose_logging, probe_draws, small, large"
        );
    }
    if !config.enabled {
        log::info!("hf_dynamic_hud: disabled in {}", config::PATH);
        return true;
    }
    if config.xray_skip.skips_mid() && config.dashboard != config::Dashboard::Large {
        log::warn!(
            "hf_dynamic_hud: xray_skip '{}' drops the game's own panel composite, and the '{}' \
             dashboard does not draw the ship panels itself - the stock panels will be missing",
            config.xray_skip.name(),
            config.dashboard.name()
        );
    }
    if config.xray_skip.skips_mid() && !config.xray_background {
        log::info!(
            "hf_dynamic_hud: xray_skip '{}' also drops the composite of a normal battle, so the \
             game no longer blits either ship panel - the 'large' dashboard draws both itself",
            config.xray_skip.name()
        );
    }
    if config.dashboard == config::Dashboard::Vanilla {
        if config.xray_skip == config::XraySkip::None && !config.xray_palette.is_prerelease() {
            log::info!(
                "hf_dynamic_hud: dashboard 'vanilla' - nothing drawn, no hook installed, the battle \
                 HUD stays stock"
            );
            return true;
        }
        log::info!(
            "hf_dynamic_hud: dashboard 'vanilla' with composite skip '{}' and palette '{}' - only \
             the ship-panel draws are patched",
            config.xray_skip.name(),
            config.xray_palette.name()
        );
    }
    if INSTALLED.load(Ordering::Relaxed) {
        return true;
    }
    log::info!(
        "hf_dynamic_hud: dashboard '{}', engine temp full scale {:.0}, afterburner x{:.2}, frame \
         offset ({:.0}, {:.0}), x-ray panel backdrop {}, composite skip {}, panel clear {}, panel \
         text {}, x-ray bloom {}, x-ray palette {}, verbose={}",
        config.dashboard.name(),
        config.engine_temp_max,
        config.afterburner_multiplier,
        config.frame_offset_x,
        config.frame_offset_y,
        if config.xray_background { "on" } else { "off" },
        config.xray_skip.name(),
        config.xray_clear.name(),
        if config.xray_text { "on" } else { "off" },
        if config.xray_bloom { "on" } else { "off" },
        config.xray_palette.name(),
        config.verbose_logging
    );
    if config.probe_draws {
        log::info!(
            "hf_dynamic_hud: probe_draws is on - the draw diagnostics hook two renderer functions \
             and will write a lot of lines; turn it off for normal play"
        );
    }
    config::install(config);

    match unsafe { install(config::get()) } {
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
