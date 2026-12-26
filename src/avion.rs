//! The later pre-release cockpit: the `small` dashboard, the `avion_main` frame v1.0.0 restored
//! (phase 1).
//!
//! Steam 1.163 still ships the arcade cockpit code (`handleBattleBackgrounds_`, `0x1401cf890`) and
//! all of its artwork, but the central `avion_main` panel - the screen frame, the R-150, altitude,
//! engine-temperature and fuel dials from the pre-release builds - was dropped: no executable
//! string references `avion_main`. This module draws that panel around the ordinary battle ship
//! panel and drives its four needles from live ship data.
//!
//! Layout, measured on the artwork: the panel is 547 x 402 with a 350 x 300 transparent screen
//! cut-out at (4, 96) - exactly the battle ship panel, which the game blits at (0, height - 300).
//! The frame therefore sits at (-4, height - 396), and the dial centres are at (406, 137),
//! (410, 210), (482, 207) and (437, 326) inside it. All of those numbers, the sprite names and the
//! needle sweeps are the `small` section of the config (`layout::SmallLayout`), so a different
//! frame or a moved dial is a config edit.
//!
//! `hud.rs` owns the detour and the shader/blend recipe; this module replays nothing and only draws
//! the frame and its needles, after the stock panel blit.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::config;
use crate::hud;

static LOGGED_VALUES: AtomicBool = AtomicBool::new(false);

/// # Safety
///
/// Game thread, inside `VideoTask_RenderBattleScene`. `panel_sprite` is the stock left panel sprite
/// the trampoline just blitted at `(panel_x, panel_y)`.
pub(crate) unsafe fn draw(panel_x: f32, panel_y: f32, panel_sprite: usize) {
    let config = config::get();
    let layout = &config.small;

    // A frame that cannot be loaded disables the cockpit, exactly as v1.0.0 did: needles without
    // their artwork would be noise on the stock HUD.
    let frame = if layout.frame.draw {
        match unsafe { hud::sprite(&layout.frame.sprite) } {
            Some(sprite) => Some(sprite),
            None => return,
        }
    } else {
        None
    };

    // The frame is placed so that its screen cut-out holds the panel; the config values nudge it.
    let frame_x = panel_x - layout.screen_cutout[0] + config.frame_offset_x;
    let frame_y = panel_y - layout.screen_cutout[1] + config.frame_offset_y;
    let bloom = config.xray_bloom && panel_sprite >= 0x1_0000;
    let panel_anchor = if bloom {
        let (hotspot_x, hotspot_y) = unsafe { hud::sprite_hotspot(panel_sprite) };
        Some((panel_x + hotspot_x, panel_y + hotspot_y))
    } else {
        None
    };

    // The pre-release bloom halo goes first, in its own additive pass, so the crisp panel and the
    // opaque frame can go over it: the glow shows around the schematic instead of washing its
    // colours out. (Mixing additive quads into the opaque frame batch makes the whole batch
    // additive - see the `large` dashboard's lamp pass.)
    if let Some((panel_x, panel_y)) = panel_anchor {
        if let Some(mut halo) = unsafe { hud::DefaultShader::begin() } {
            unsafe {
                hud::bloom_panel(
                    panel_sprite,
                    panel_x,
                    panel_y,
                    1.0,
                    config.xray_bloom_strength,
                    config.xray_bloom_radius,
                )
            };
            unsafe { halo.finish() };
        }
    }

    // Never overlay a broken dashboard: without the effect swap the current pass's shader decides
    // the technique, and the sprite path needs `ShaderDefault`'s texture-array technique.
    let Some(mut shader) = (unsafe { hud::DefaultShader::begin() }) else {
        return;
    };

    // The frame first: the panel quad was just flushed, and the art's screen cut-out is
    // transparent, so the panel shows through it.
    if let Some(frame) = frame {
        let hotspot = match layout.frame.hotspot {
            Some(spot) => spot,
            None => unsafe { hud::sprite_hotspot(frame) }.into(),
        };
        unsafe { hud::render(frame, frame_x + hotspot[0], frame_y + hotspot[1], 0.0) };
    }

    // With `xray_bloom` the trampoline skipped the stock panel blit and the dashboard composites
    // the panel itself, alpha-blended over the halo: opaque parts keep their own colour and the
    // halo only shines around (or through a translucent hull) instead of adding to every pixel.
    if let Some((panel_x, panel_y)) = panel_anchor {
        unsafe {
            hud::render_scaled_colored_blend(
                panel_sprite,
                panel_x,
                panel_y,
                0.0,
                1.0,
                hud::WHITE,
                hud::BLEND_OPAQUE,
            )
        };
    }

    let values = unsafe { hud::ship_values() };
    unsafe { hud::needles_begin_frame() };
    let dials = [
        (&layout.dials.thrust, values.thrust),
        (&layout.dials.altitude, values.altitude),
        (&layout.dials.temperature, values.temperature),
        (&layout.dials.fuel, values.fuel),
    ];
    for (index, (dial, value)) in dials.into_iter().enumerate() {
        // The glide always runs so a gauge switched back to `lerp: true` resumes from the live
        // value; `lerp: false` simply draws the target itself.
        let smoothed = hud::needle(hud::NEEDLE_DIALS + index, value);
        let value = if dial.lerp { smoothed } else { value };
        unsafe { hud::draw_dial(dial, layout.needle_art_offset, frame_x, frame_y, value) };
    }

    if config.verbose_logging {
        unsafe { hud::log_blend_state() };
    }

    // Flush the batch now, while the dashboard still owns the current shader.
    unsafe { shader.finish() };

    if config.verbose_logging && !LOGGED_VALUES.swap(true, Ordering::Relaxed) {
        log::info!(
            "hf_dynamic_hud: frame at ({frame_x:.0}, {frame_y:.0}) for panel ({panel_x:.0}, \
             {panel_y:.0}); values {:.3} / {:.3} / {:.3} / {:.3} \
             (thrust / altitude / engine temp / fuel)",
            values.thrust,
            values.altitude,
            values.temperature,
            values.fuel
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_lands_on_the_panel_cutout() {
        // The panel arrives as (x, y); the frame's cut-out is `screen_cutout` inside it.
        let defaults = config::Config::default();
        let cutout = defaults.small.screen_cutout;
        let (panel_x, panel_y) = (0.0f32, 1080.0 - 300.0);
        let frame_x = panel_x - cutout[0] + defaults.frame_offset_x;
        let frame_y = panel_y - cutout[1] + defaults.frame_offset_y;
        assert_eq!(frame_x + cutout[0], panel_x);
        assert_eq!(frame_y + cutout[1], panel_y);
    }
}
