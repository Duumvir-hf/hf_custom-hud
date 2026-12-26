//! The earlier pre-release cockpit: the `large` dashboard (phase 2).
//!
//! None of this artwork ships in 1.163 - it was reconstructed from a pre-release video still - so
//! the frame is our own texture, `Media/Tex/Midground6.png`, declared by `Media/Tex/Midground6.res`
//! (`media.res` already includes that file; vanilla leaves it out, so the slot is free).
//!
//! Layout, in pixels inside the 1060 x 338 frame (it is drawn 1:1 at `(0, height - 338)`), all of
//! it in the config's `large` section (`layout::LargeLayout`):
//!
//! * the **enemy** ship panel sits in the 187 x 145 screen at (675, 139);
//! * the **player's own** x-ray sits in the 210 x 210 window at (4, 124);
//! * РАСХОД (74, 66), altitude (271, 156), engine temperature (274, 271) with its overheat blinker
//!   at (324, 313) and fuel (367, 160) - the gauge the art labels `MW`;
//! * four gauges at (493, 161), (602, 162) on the upper row and (494, 228), (604, 228) on the lower
//!   one, with 13 px blinkers just below each: **upper row = the two fire groups' magazines, lower
//!   row = the target's fuel and FSS charges** (`guns.rs`, `hud::ship_values`);
//! * the fire blinker (689, 313). The «ЗАРЯД» lamp (934, 136) is still configurable but off by
//!   default since 1.5.0.
//!
//! The ship panels are drawn **over** the frame art (as the game's own level-data HUD does), and by
//! default **additively** - the stock battle panels use `0x10` too, so a panel contributes only its
//! bright content and not the dark backdrop its 350 x 300 render target carries. Each panel is
//! scaled uniformly to `large.windows.oversize` (15 % by default) larger than its window fits and
//! centred there, so it spills a little onto the art around the window. `xray_background: true` puts
//! them back in the opaque pass, where the panel's own backdrop covers the art's screen.
//!
//! Every needle is smoothed by `hud::needle` (one 0.1 s glide per gauge) unless its `lerp` is
//! `false`, so a magazine that empties in a burst sweeps down and climbs back with the reload rather
//! than snapping. A lit blinker is drawn only on the lit half of the vanilla pulse
//! (`hud::blink_colour`).

use std::sync::atomic::{AtomicBool, Ordering};

use crate::config;
use crate::guns::{self, Group};
use crate::hud;
use crate::layout::{GunSource, Lamp, Lamps, Windows};

/// The game's own "ship on fire" byte - the one `DrawBattleShipPanel` (`0x1402ff2a3`) tests.
const OFF_FIRE_FLAG: usize = 0x1658;

/// An ammo pool below this fraction lights the group's blinker.
const AMMO_LOW: f32 = 0.2;

static LOGGED_VALUES: AtomicBool = AtomicBool::new(false);
static LOGGED_TARGET: AtomicBool = AtomicBool::new(false);
static LOGGED_PASSES: AtomicBool = AtomicBool::new(false);
static LOGGED_LAMP_PASS: AtomicBool = AtomicBool::new(false);
static LOGGED_FRAME: AtomicBool = AtomicBool::new(false);
static LOGGED_GROUP: AtomicBool = AtomicBool::new(false);

/// Logs the blend descriptor the engine has bound after one dashboard pass, so a future regression
/// (e.g. the additive lamps dragging the opaque pass with them) is visible in one line.
fn log_pass(pass: &str, verbose: bool) {
    if !verbose {
        return;
    }
    match hud::bound_blend() {
        Some((flags, dest)) => log::info!(
            "hf_dynamic_hud: {pass} pass submitted with last flags {flags:#x}, dest blend {dest}"
        ),
        None => log::warn!("hf_dynamic_hud: the {pass} pass has no bound blend descriptor"),
    }
}

/// The group a gauge reads, warned about once when the config names a group that does not exist.
fn group_of(groups: &[Group; 2], gauge: &crate::layout::GunGauge) -> Group {
    match groups.get(gauge.group as usize) {
        Some(group) => *group,
        None => {
            if !LOGGED_GROUP.swap(true, Ordering::Relaxed) {
                log::warn!(
                    "hf_dynamic_hud: a gun gauge names fire group {} (only 0 and 1 exist); it reads \
                     empty",
                    gauge.group
                );
            }
            Group::default()
        }
    }
}

/// Draws the `large` dashboard in place of the stock panel blit.
///
/// # Safety
///
/// Game thread, inside `VideoTask_RenderBattleScene`; `player_sprite`/`enemy_sprite` are the stock
/// left/right ship panel sprites (the enemy one may be zero before a target exists).
pub(crate) unsafe fn draw(panel_x: f32, panel_y: f32, player_sprite: usize, enemy_sprite: usize) {
    let config = config::get();
    let layout = &config.large;

    // A frame that cannot be loaded disables the cockpit (the geometry is relative to it).
    let frame = if layout.frame.draw {
        match unsafe { hud::sprite(&layout.frame.sprite) } {
            Some(sprite) => Some(sprite),
            None => return,
        }
    } else {
        None
    };

    let Some(mut shader) = (unsafe { hud::DefaultShader::begin() }) else {
        return;
    };

    let frame_x = panel_x + config.frame_offset_x;
    let frame_y = panel_y - layout.frame.above_panel + config.frame_offset_y;
    let ship = unsafe { hud::player_ship() };
    unsafe { hud::needles_begin_frame() };

    // The frame first: the ship panels are drawn over it, as the game's own HUD does.
    if let Some(frame) = frame {
        if config.verbose_logging && !LOGGED_FRAME.swap(true, Ordering::Relaxed) {
            unsafe { log_frame_sprite(frame) };
        }
        let hotspot = match layout.frame.hotspot {
            Some(hotspot) => hotspot,
            None => unsafe { hud::sprite_hotspot(frame) }.into(),
        };
        unsafe { hud::render(frame, frame_x + hotspot[0], frame_y + hotspot[1], 0.0) };
    }

    // The player's own x-ray in the left window and the target's in the screen. `xray_background`
    // puts them in the opaque pass, i.e. the panel's own dark backdrop covers the art; the default
    // draws them additively in the lamp pass below, where only the schematic and its text show.
    // With `xray_bloom` the panels move to their own opaque pass after the bloom halo instead, so
    // the halo sits under them and cannot wash their colours out.
    if config.xray_background && !config.xray_bloom {
        for (sprite, window) in [
            (player_sprite, layout.windows.player),
            (enemy_sprite, layout.windows.target),
        ] {
            unsafe {
                draw_panel(
                    sprite,
                    window,
                    &layout.windows,
                    (frame_x, frame_y),
                    hud::BLEND_OPAQUE,
                )
            };
        }
    }

    let values = unsafe { hud::ship_values() };

    // The four ship dials, each gliding to its new value.
    let large = [
        (&layout.dials.thrust, values.thrust),
        (&layout.dials.altitude, values.altitude),
        (&layout.dials.temperature, values.temperature),
        (&layout.dials.fuel, values.fuel),
    ];
    for (index, (dial, value)) in large.into_iter().enumerate() {
        let smoothed = hud::needle(hud::NEEDLE_DIALS + index, value);
        let value = if dial.lerp { smoothed } else { value };
        unsafe { hud::draw_dial(dial, layout.needle_art_offset, frame_x, frame_y, value) };
    }

    // The two fire groups, read once per frame: the gun gauges and their blinkers both need them.
    let groups = if ship >= 0x1_0000 {
        unsafe { guns::groups(ship) }
    } else {
        [Group::default(); 2]
    };

    // The four gun gauges; their blinkers are painted in the lamp pass below.
    let gun_dials = &layout.gun_dials;
    if gun_dials.draw {
        for (index, gauge) in gun_dials.gauges.iter().enumerate() {
            if !gauge.draw {
                continue;
            }
            let target = match gauge.source {
                GunSource::Magazine | GunSource::Ammo => {
                    group_of(&groups, gauge).value(gauge.source, gauge.shell_progress)
                }
                GunSource::Fuel => values.enemy_fuel,
                GunSource::Fss => values.enemy_fss,
            };
            let smoothed = hud::needle(hud::NEEDLE_GUNS + index, target);
            let value = if gauge.lerp { smoothed } else { target };
            unsafe {
                hud::draw_needle(
                    &gauge.sprite,
                    frame_x + gauge.x,
                    frame_y + gauge.y,
                    gauge.rotation(layout.needle_art_offset, value),
                    gauge.scale,
                )
            };
        }
    }

    if config.verbose_logging {
        unsafe { hud::log_blend_state() };
        if !LOGGED_PASSES.swap(true, Ordering::Relaxed) {
            log_pass("opaque", config.verbose_logging);
        }
    }

    // Flush the opaque batch now, while the dashboard still owns the current shader.
    unsafe { shader.finish() };

    // The pre-release bloom around both x-ray panels. The halo is additive copies of the panel
    // sprites, drawn first; the crisp panels then go through their own opaque pass on top, so the
    // halo glows around and through the translucent hull but never adds to the crisp colours (which
    // turned the whole schematic white when the halo was laid over it).
    if config.xray_bloom {
        if let Some(mut halo) = unsafe { hud::DefaultShader::begin() } {
            for (sprite, window) in [
                (player_sprite, layout.windows.player),
                (enemy_sprite, layout.windows.target),
            ] {
                unsafe {
                    bloom_panel(
                        sprite,
                        window,
                        &layout.windows,
                        (frame_x, frame_y),
                        config.xray_bloom_strength,
                        config.xray_bloom_radius,
                    )
                };
            }
            unsafe { halo.finish() };
        }
        if let Some(mut crisp) = unsafe { hud::DefaultShader::begin() } {
            for (sprite, window) in [
                (player_sprite, layout.windows.player),
                (enemy_sprite, layout.windows.target),
            ] {
                unsafe {
                    draw_panel(
                        sprite,
                        window,
                        &layout.windows,
                        (frame_x, frame_y),
                        hud::BLEND_OPAQUE,
                    )
                };
            }
            unsafe { crisp.finish() };
        }
    }

    // The lamps are additive, and `Render_SetBlendState` is bound *before* the vertices are
    // emitted, so the state at the moment the batch is flushed decides the whole batch. Mixing the
    // additive lamps into the opaque batch turned the frame and the needles additive too (the
    // "translucent HUD" of the third play check), so they get their own pass.
    //
    // The ship panels join this pass by default: the stock battle panels are additive too (`0x10`),
    // which is why they let the battlefield through and show only their bright content, and that is
    // what a `large` window wants - the frame art's own screen stays visible under the schematic.
    if let Some(mut lamps) = unsafe { hud::DefaultShader::begin() } {
        if !config.xray_background && !config.xray_bloom {
            for (sprite, window) in [
                (player_sprite, layout.windows.player),
                (enemy_sprite, layout.windows.target),
            ] {
                unsafe {
                    draw_panel(
                        sprite,
                        window,
                        &layout.windows,
                        (frame_x, frame_y),
                        hud::BLEND_ADDITIVE,
                    )
                };
            }
        }
        if let Some(sprite) = unsafe { hud::sprite(&layout.lamps.sprite) } {
            let art = lamp_art_size(&layout.lamps, sprite);
            let colour = layout.lamps.colour.0;
            let pulse = layout.lamps.pulse;
            let pulse_rate = layout.lamps.pulse_rate;
            let lamp = |lamp: &Lamp| {
                if !lamp.draw {
                    return;
                }
                // The vanilla on/off blink: `Color_SetPulsingAlpha` rounds its own sine to 0 or 1,
                // so a lamp is either drawn or skipped - never faded or ghosted.
                let colour = if pulse {
                    match hud::blink_colour(colour, pulse_rate) {
                        Some(colour) => colour,
                        None => return,
                    }
                } else {
                    colour
                };
                unsafe {
                    hud::render_scaled_colored_blend(
                        sprite,
                        frame_x + lamp.at[0],
                        frame_y + lamp.at[1],
                        0.0,
                        lamp.size / art,
                        colour,
                        hud::BLEND_ADDITIVE,
                    )
                };
            };
            if gun_dials.draw {
                for gauge in &gun_dials.gauges {
                    if !gauge.draw {
                        continue;
                    }
                    let group = group_of(&groups, gauge);
                    let lit = match gauge.source {
                        // Loading a round: the magazine needle is climbing.
                        GunSource::Magazine => group.reloading,
                        // The current ammo pool is running out.
                        GunSource::Ammo => {
                            group.ammo_active
                                && group.value(GunSource::Ammo, gauge.shell_progress) < AMMO_LOW
                        }
                        // The target's fuel or FSS charges are running out.
                        GunSource::Fuel => values.target != 0 && values.enemy_fuel < AMMO_LOW,
                        GunSource::Fss => values.target != 0 && values.enemy_fss < AMMO_LOW,
                    };
                    if lit {
                        lamp(&Lamp {
                            draw: true,
                            at: gauge.lamp,
                            size: gun_dials.lamp_size,
                        });
                    }
                }
            }
            if ship >= 0x1_0000 {
                if values.hottest >= config.overheat_lamp_temp {
                    lamp(&layout.lamps.temperature);
                }
                // SAFETY: the ship is a live creature (the panel hook only runs in a battle).
                if unsafe { hud::rd::<u8>(ship + OFF_FIRE_FLAG) } != 0 {
                    lamp(&layout.lamps.fire);
                }
                // The player's own fuel, on the same 20 % rule as the target's fuel gauge.
                if values.fuel < AMMO_LOW {
                    lamp(&layout.lamps.fuel);
                }
                // The «ЗАРЯД» lamp is the whole ship, not one group: the vanilla panel's reload
                // tell is "a gun is reloading", which is what the game's own reset walks.
                if groups[0].reloading || groups[1].reloading {
                    lamp(&layout.lamps.charge);
                }
            }
        }
        if config.verbose_logging && !LOGGED_LAMP_PASS.swap(true, Ordering::Relaxed) {
            log_pass("lamp", config.verbose_logging);
        }
        unsafe { lamps.finish() };
    }

    if config.verbose_logging && values.target != 0 && !LOGGED_TARGET.swap(true, Ordering::Relaxed)
    {
        log::info!(
            "hf_dynamic_hud: target 0x{:x} first seen: fuel {:.3} of full, FSS {:.3} of capacity",
            values.target,
            values.enemy_fuel,
            values.enemy_fss,
        );
    }

    if config.verbose_logging && !LOGGED_VALUES.swap(true, Ordering::Relaxed) {
        log::info!(
            "hf_dynamic_hud: large dashboard frame at ({frame_x:.0}, {frame_y:.0}) for panel \
             ({panel_x:.0}, {panel_y:.0}); values {:.3} / {:.3} / {:.3} / {:.3} \
             (thrust / altitude / engine temp / fuel); gun groups magazine {:.3}/{:.3}, ammo \
             {:.3}/{:.3}; target 0x{:x} fuel {:.3}, FSS {:.3}",
            values.thrust,
            values.altitude,
            values.temperature,
            values.fuel,
            groups[0].magazine,
            groups[1].magazine,
            groups[0].ammo,
            groups[1].ammo,
            values.target,
            values.enemy_fuel,
            values.enemy_fss,
        );
    }
}

/// The sprite's own width, which is what a lamp's `size` is measured against: the `fire` art is
/// 32 x 32, so the default is unchanged, and any other art works without a new constant.
fn lamp_art_size(lamps: &Lamps, sprite: usize) -> f32 {
    if let Some(size) = lamps.art_size {
        return size;
    }
    // SAFETY: `sprite` is a live media sprite (the caller just resolved it).
    let (width, height) = unsafe { hud::sprite_size(sprite) };
    if width.is_finite() && width > 0.0 {
        width
    } else if height.is_finite() && height > 0.0 {
        height
    } else {
        1.0
    }
}

/// Where one stock ship panel sits when centred in one of the frame's windows: the position of the
/// sprite's hotspot (what `Gfx_QuadRenderEx` places) and the draw scale. `None` when the sprite has
/// not been seen yet.
///
/// # Safety
///
/// Game thread; `sprite` must be zero or a live media sprite.
unsafe fn panel_placement(
    sprite: usize,
    window: [f32; 4],
    windows: &Windows,
    frame: (f32, f32),
) -> Option<(f32, f32, f32)> {
    if sprite < 0x1_0000 {
        return None;
    }
    let scale = windows.draw_scale(window);
    let drawn = (windows.panel_size[0] * scale, windows.panel_size[1] * scale);
    let top_left = (
        window[0] + (window[2] - drawn.0) * 0.5,
        window[1] + (window[3] - drawn.1) * 0.5,
    );
    let (hotspot_x, hotspot_y) = unsafe { hud::sprite_hotspot(sprite) };
    Some((
        frame.0 + top_left.0 + scale * hotspot_x,
        frame.1 + top_left.1 + scale * hotspot_y,
        scale,
    ))
}

/// Draws one stock ship panel centred in one of the frame's windows.
///
/// # Safety
///
/// Game thread, between `DefaultShader::begin` and `finish`.
unsafe fn draw_panel(
    sprite: usize,
    window: [f32; 4],
    windows: &Windows,
    frame: (f32, f32),
    blend: u32,
) {
    let Some((x, y, scale)) = (unsafe { panel_placement(sprite, window, windows, frame) }) else {
        return;
    };
    unsafe {
        hud::render_scaled_colored_blend(sprite, x, y, 0.0, scale, hud::WHITE, blend);
    }
}

/// Draws the bloom halo of one stock ship panel centred in one of the frame's windows.
///
/// # Safety
///
/// Game thread, in an additive pass between `DefaultShader::begin` and `finish`.
unsafe fn bloom_panel(
    sprite: usize,
    window: [f32; 4],
    windows: &Windows,
    frame: (f32, f32),
    strength: f32,
    radius: f32,
) {
    let Some((x, y, scale)) = (unsafe { panel_placement(sprite, window, windows, frame) }) else {
        return;
    };
    unsafe { hud::bloom_panel(sprite, x, y, scale, strength, radius) };
}

/// Logs what the engine actually bound for the frame, once. If the art were ever folded into an
/// atlas array again (a PNG in `Media/Tex` with a trailing number gets resampled into the Midground
/// slice array), the quad's `textureSize` would read 4096 x 4096 instead of the art's size and the
/// UVs would sample a magnified corner - that is exactly what the second play check showed.
///
/// # Safety
///
/// `sprite` must be a live media sprite.
unsafe fn log_frame_sprite(sprite: usize) {
    let field = |offset: usize| unsafe { hud::rd::<f32>(sprite + offset) };
    let texture = unsafe { hud::rd::<usize>(sprite + 0x160) };
    let blend = unsafe { hud::rd::<u32>(sprite + 0x168) };
    let (vtable, array_flag, width, height) = if texture >= 0x1_0000 {
        (
            unsafe { hud::rd::<usize>(texture) },
            unsafe { hud::rd::<i32>(texture + 0x10) },
            unsafe { hud::rd::<i32>(texture + 0x20) },
            unsafe { hud::rd::<i32>(texture + 0x24) },
        )
    } else {
        (0, 0, 0, 0)
    };
    log::info!(
        "hf_dynamic_hud: frame sprite {sprite:#x}: texture {texture:#x} (vtable {vtable:#x}, array \
         flag {array_flag}, {width}x{height}); extents {:.0}x{:.0}, texture size used {:.0}x{:.0}, \
         rect ({:.0}, {:.0}), hotspot ({:.0}, {:.0}), blend {blend:#x}",
        field(0x188),
        field(0x18c),
        field(0x190),
        field(0x194),
        field(0x170),
        field(0x17c),
        field(0x198),
        field(0x19c),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_sits_38_px_above_the_panel() {
        let defaults = config::Config::default();
        let (panel_x, panel_y) = (0.0f32, 1080.0 - 300.0);
        let frame_x = panel_x + defaults.frame_offset_x;
        let frame_y = panel_y - defaults.large.frame.above_panel + defaults.frame_offset_y;
        assert_eq!(frame_x, 0.0);
        assert_eq!(frame_y, 1080.0 - 338.0);
    }

    #[test]
    fn a_gauge_naming_a_missing_group_reads_empty() {
        let groups = [Group::default(); 2];
        let mut gauge = crate::layout::GunDials::default().gauges[0].clone();
        assert_eq!(group_of(&groups, &gauge).guns, 0);
        gauge.group = 7;
        assert_eq!(
            group_of(&groups, &gauge).value(gauge.source, gauge.shell_progress),
            0.0
        );
        gauge.source = GunSource::Ammo;
        assert_eq!(
            group_of(&groups, &gauge).value(gauge.source, gauge.shell_progress),
            0.0
        );
    }
}
