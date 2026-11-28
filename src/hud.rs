//! The restored pre-release cockpit dashboard.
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
//! (410, 210), (482, 207) and (437, 326) inside it.
//!
//! Drawing happens in the battle renderer: the left battle ship panel blit (`0x1403090fc`) only
//! runs when the game actually drew the panel, so the hook there records the panel position,
//! replays the blit and then draws the dashboard. The needles are drawn in the same batch, so they
//! stay on top of the frame.
//!
//! The batch runs under the engine's `ShaderDefault` effect, not under the battle pass's shader:
//! `Gfx_QuadPositionFromExtents` / `Gfx_QuadRenderEx` submit through `Gfx_SubmitQuadA`, which emits
//! the quad with whichever shader the D3D engine currently holds (`engine + 0x1a0`) and that
//! shader picks the technique. `engine + 0x228` is the `ShaderDefault` instance `InitD3DEngine`
//! builds; its `ps_modulate` technique is texture x vertex colour - the effect the whole GUI draws
//! through. Each frame therefore swaps the engine's current shader to it for this batch, releases
//! the effect to flush the quad (ShaderDefault stages vertices until released, exactly as the
//! game's end-of-pass `checkD3DEngineStatus_` does), and puts the previous shader back.
//!
//! The sprite's blend byte is what decides **transparency**, and the battle ship panels use a
//! composite value, not alpha blending: `0x10` (bit 4 set, bit 1 clear). `Render_SetBlendState`
//! (`0x140086500`) rewrites the blend descriptor's `DestBlend` from bit 1 of that byte to
//! `ONE` (additive) when bit 1 is clear and to `INV_SRC_ALPHA` (ordinary alpha blending, the
//! descriptor `InitD3DEngine` builds at `engine + 0x7c`) when it is set. Additive is why the same
//! art read as a ghost - a screenshot fit of `drawn = slope * art + offset` over the frame body
//! gives slope `0.92` and offset `89` (the scene showing through), which alpha blending at
//! `0.92` could not produce. `0x12` keeps the HUD's depth handling (bit 4) and adds alpha
//! blending, so the art draws solid.
//!
//! Values:
//! * R-150 - the current thrust as a fraction of the afterburner maximum. `Engine_ApplyThrustForce`
//!   adds each firing engine's force into its bank sum (`creature +0x17fc` for bank 1, `+0x1800` for
//!   bank 2); the stat pass sums the engine `m_mdl_thrust` into `+0x1664/+0x1668`, and holding Shift
//!   doubles the delivered force (`creature +0xba8`), so full scale is `(left + right) * 2`.
//! * Altitude - the hull's `y` (`+0x1844`) mapped linearly across the level's vertical bounds
//!   (`LVL_HIGH.y` `0x1403c2bc4`, `LVL_LOW.y` `0x1403c2bcc`): the level bottom is 9 o'clock and the
//!   top 3 o'clock, i.e. a half-circle. The world's y axis points down, so the ground is the larger
//!   value.
//! * Engine temperature - the average of every engine's `+0x2ec`, walked from the creature's
//!   `thrusters` vector (`+0x1390`, stride 0x18). `Creature_AccumulatePartStats`' `+0x1824` cannot
//!   be used: it adds only for parts whose `m_mdl_thrust == 0`, i.e. it sums non-engines.
//! * Fuel - the same number the vanilla panel prints: `m_tele_fuel_total` (double, +0x1638) over
//!   `m_init_fuel` (float, +0x1994).

use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

use patchy::Trampoline;

use crate::config;
use crate::mem;

/// The left battle ship panel blit inside `VideoTask_RenderBattleScene`: `CALL
/// Gfx_QuadPositionFromExtents`, executed only when the game actually drew the panel this frame
/// (which also skips the pre-battle screen). `Gfx_QuadPositionFromExtents` submits the sprite, so
/// the trampoline records the panel position, replays the blit and then draws the dashboard in the
/// same batch (see the module docs for the shader it draws under).
pub(crate) const CALL_SITE: usize = 0x1_4030_90fc;
pub(crate) const CALL_BYTES: [u8; 5] = [0xe8, 0xbf, 0x94, 0xe6, 0xff];
const CALL_RESUME: usize = 0x1_4030_9101;
const PANEL_BLIT: usize = 0x1_4017_25c0;

/// The HGE instance pointer global; `Gfx_RenderQuad` hands `HGE + 8` to `Gfx_SubmitQuadA`, and
/// that engine object holds the current shader.
const HGE_POINTER: usize = 0x1_439e_8670;
/// `Init_HGE` publishes the same D3D engine here (`[0x143a13950] = HGE->GetD3DEngine()`); the mod
/// uses it only to cross-check the offset-8 derivation.
const D3D_ENGINE: usize = 0x1_43a1_3950;
/// The engine's current effect: `Gfx_SubmitQuadA` calls this object's `EmitVerticesA` slot (+0x40).
pub(crate) const OFF_CURRENT_SHADER: usize = 0x1a0;
/// The per-batch depth-state selector `D3DEngine_SubmitVertices` writes; `Render_SelectBlendState`
/// (`0x140086d00`, really the depth-stencil selection: it ends in `OMSetDepthStencilState`) picks
/// one of the three states `InitD3DEngine` created from it. `0` is the first one, whose descriptor
/// has `DepthEnable = 0` - the overlay the HUD wants, so the dashboard is never depth-culled.
pub(crate) const OFF_DEPTH_SELECT: usize = 0x1c4;
/// The `ShaderDefault` instance `InitD3DEngine` constructs (its `+0x228` store).
const OFF_DEFAULT_SHADER: usize = 0x228;
/// `ShaderDefault`'s vtable (`0x1403570c8`); the effect is only used when the instance matches.
const SHADER_DEFAULT_VTABLE: usize = 0x1_4035_70c8;
/// `Effect_Release`, the effect vtable's slot that flushes its staged vertices and resets the batch;
/// the game calls it on every shader switch and at the end of a render pass.
const EFFECT_RELEASE_SLOT: usize = 0x28;

/// Arcade-battle flag: the game already draws its own cockpit there, so keep out.
const ARCADE_FLAG: usize = 0x1_47fc_6fd4;
/// `LAYER_Z` and the per-sprite depth write the panel blit uses: `MOV ECX,3; CALL 0x140216480;
/// CALL 0x140172ee0`.
const LAYER_Z: usize = 0x1_4021_6480;
const SET_Z: usize = 0x1_4017_2ee0;
/// The sprite blend byte (`+0x168`): bit 0 selects the additive pixel-shader technique, bit 1
/// alpha blending (without it `DestBlend` becomes `ONE`, i.e. additive), bit 4 the HUD's extra
/// composite/depth handling. The battle panels use `0x10` (additive); the dashboard needs `0x12`,
/// otherwise the art adds to the scene instead of covering it.
const BLEND_OPAQUE: u32 = 0x12;
const HUD_LAYER: i32 = 3;

const SPRITE_LOAD: usize = 0x1_4021_b0a0;
const RENDER_EX: usize = 0x1_4017_2aa0;
const SET_COLOR: usize = 0x1_4017_2ae0;
const SPRITE_BLEND: usize = 0x168;
const SPRITE_SCALE: usize = 0x16c;
const WHITE: u32 = 0xffff_ffff;

const GET_PROFILE: usize = 0x1_4029_2a90;
const PLAYER_CREATURE: usize = 0x1_4029_24b0;

/// Creature fields (1.163, `hf_notes` physics findings and the Ghidra `Creature` type).
/// The two engine-force sums: bank 1 (`0x66` commands) and bank 2 (`0x67`), added per firing
/// engine by `Engine_ApplyThrustForce`.
const OFF_BANK_ONE_FORCE: usize = 0x17fc;
const OFF_BANK_TWO_FORCE: usize = 0x1800;
const OFF_THRUST_LEFT: usize = 0x1664;
const OFF_THRUST_RIGHT: usize = 0x1668;
const OFF_THRUSTERS: usize = 0x1390;
const OFF_HULL_Y: usize = 0x1844;
const OFF_FUEL_TOTAL: usize = 0x1638;
const OFF_FUEL_INIT: usize = 0x1994;
const LINK_STRIDE: usize = 0x18;
/// A part's temperature (`Body_ThermalStep`'s `T`).
const OFF_PART_TEMPERATURE: usize = 0x2ec;

/// Level vertical bounds (`LVL_HIGH.y` is the bottom, `LVL_LOW.y` the top; the world y axis is
/// down).
const LEVEL_HIGH_Y: usize = 0x1_403c_2bc4;
const LEVEL_LOW_Y: usize = 0x1_403c_2bcc;

/// `avion_main`'s hotspot (it is drawn by hotspot position).
const FRAME_HOTSPOT: (f32, f32) = (273.0, 201.0);
/// The artwork's screen cut-out, relative to the frame's top-left: the 350 x 300 ship panel.
const SCREEN_CUTOUT: (f32, f32) = (4.0, 96.0);

/// One dial: its centre inside the frame, and the needle sweep in degrees clockwise from 12
/// o'clock (start at 0, end at 1). The start angles come from the printed marks on the artwork;
/// the altitude numbers 100/200/500 are unevenly spaced, so that dial is swept linearly instead.
struct Dial {
    x: f32,
    y: f32,
    start_degrees: f32,
    sweep_degrees: f32,
    sprite: &'static [u8],
}

const R150: Dial = Dial {
    x: 406.0,
    y: 137.0,
    start_degrees: 270.0,
    sweep_degrees: 225.0,
    sprite: b"avion_arrow_04\0",
};
const ALTITUDE: Dial = Dial {
    x: 410.0,
    y: 210.0,
    start_degrees: 270.0,
    sweep_degrees: 180.0,
    sprite: b"avion_arrow_04\0",
};
const TEMPERATURE: Dial = Dial {
    x: 482.0,
    y: 207.0,
    start_degrees: 150.0,
    sweep_degrees: 285.0,
    sprite: b"avion_arrow_02\0",
};
const FUEL: Dial = Dial {
    x: 437.0,
    y: 326.0,
    start_degrees: 150.0,
    sweep_degrees: 330.0,
    sprite: b"avion_arrow_07\0",
};

/// The needle artwork points down at rotation 0, so a needle aimed `degrees` clockwise from 12
/// o'clock needs `degrees - 180` of rotation.
const NEEDLE_ART_OFFSET: f32 = 180.0;

struct Sprites {
    frame: usize,
    r150: usize,
    altitude: usize,
    temperature: usize,
    fuel: usize,
}

static SPRITES: OnceLock<Sprites> = OnceLock::new();
static LOAD_FAILED: AtomicBool = AtomicBool::new(false);
static LOGGED_VALUES: AtomicBool = AtomicBool::new(false);

type SpriteLoadFn = unsafe extern "win64" fn(*const c_char, i32, u32) -> usize;
type RenderExFn = unsafe extern "win64" fn(usize, f32, f32, f32, f32, f32);
type SetColorFn = unsafe extern "win64" fn(usize, u32, i32);
type SetZFn = unsafe extern "win64" fn(usize, f32, i32);
type LayerZFn = unsafe extern "win64" fn(i32) -> f32;
type GetProfileFn = unsafe extern "win64" fn() -> usize;
type PlayerCreatureFn = unsafe extern "win64" fn(usize, u32) -> usize;

unsafe fn rd<T: Copy>(address: usize) -> T {
    (address as *const T).read_unaligned()
}

pub(crate) fn trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    // The preserved call keeps RCX (the panel sprite) and XMM1/XMM2 (its position) intact, while
    // the argument setup hands the callback the panel's top-left as two floats.
    trampoline.preserved_call(
        remember_overlay as *const (),
        &MOVAPS_XMM0_XMM1_MOVAPS_XMM1_XMM2,
        &[],
        patchy::ReturnType::None,
    );
    // The blit the detour replaced, replayed with those preserved arguments.
    trampoline.absolute_call(PANEL_BLIT as *const ());
    // After the panel quad, so the dashboard sits over the screen and under later HUD passes.
    trampoline.preserved_call(
        draw_overlay as *const (),
        &[],
        &[],
        patchy::ReturnType::None,
    );
    trampoline.relative_jump(CALL_RESUME);
    trampoline
}

/// `MOVAPS XMM0,XMM1; MOVAPS XMM1,XMM2` - the panel position becomes the callback's two floats.
const MOVAPS_XMM0_XMM1_MOVAPS_XMM1_XMM2: [u8; 6] = [0x0f, 0x28, 0xc1, 0x0f, 0x28, 0xca];

static PENDING: AtomicBool = AtomicBool::new(false);
static PANEL_X: AtomicU32 = AtomicU32::new(0);
static PANEL_Y: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn remember_overlay(panel_x: f32, panel_y: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if unsafe { rd::<u8>(ARCADE_FLAG) } != 0 {
            return;
        }
        if panel_x.is_finite() && panel_y.is_finite() {
            PANEL_X.store(panel_x.to_bits(), Ordering::Relaxed);
            PANEL_Y.store(panel_y.to_bits(), Ordering::Relaxed);
            PENDING.store(true, Ordering::Relaxed);
        }
    }));
}

unsafe extern "C" fn draw_overlay() {
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if !PENDING.swap(false, Ordering::Relaxed) {
            return;
        }
        let panel_x = f32::from_bits(PANEL_X.load(Ordering::Relaxed));
        let panel_y = f32::from_bits(PANEL_Y.load(Ordering::Relaxed));
        draw(panel_x, panel_y);
    }));
}

/// # Safety
///
/// Runs inside `VideoTask_RenderBattleScene`, on the game thread.
unsafe fn draw(panel_x: f32, panel_y: f32) {
    let Some(sprites) = (unsafe { sprites() }) else {
        return;
    };
    // Never overlay a broken dashboard: without the effect swap the current pass's shader decides
    // the technique, and the sprite path needs `ShaderDefault`'s texture-array technique.
    let Some(mut shader) = (unsafe { DefaultShader::begin() }) else {
        return;
    };

    let config = config::get();
    // The frame is placed so that its screen cut-out holds the panel; the config values nudge it.
    let frame_x = panel_x - SCREEN_CUTOUT.0 + config.frame_offset_x;
    let frame_y = panel_y - SCREEN_CUTOUT.1 + config.frame_offset_y;

    // The frame first: the panel quad was just flushed, and the art's screen cut-out is
    // transparent, so the panel shows through it.
    unsafe {
        render(
            sprites.frame,
            frame_x + FRAME_HOTSPOT.0,
            frame_y + FRAME_HOTSPOT.1,
            0.0,
        )
    };

    let values = unsafe { values() };
    let dials = [
        (&R150, sprites.r150, values.r150),
        (&ALTITUDE, sprites.altitude, values.altitude),
        (&TEMPERATURE, sprites.temperature, values.temperature),
        (&FUEL, sprites.fuel, values.fuel),
    ];
    for (dial, sprite, value) in dials {
        unsafe {
            render(
                sprite,
                frame_x + dial.x,
                frame_y + dial.y,
                needle_rotation(dial, value),
            )
        };
    }

    if config.verbose_logging && !QUAD_LOGGED.swap(true, Ordering::Relaxed) {
        unsafe { log_blend_state() };
    }

    // Flush the batch now, while the dashboard still owns the current shader.
    unsafe { shader.finish() };

    if config.verbose_logging && !LOGGED_VALUES.swap(true, Ordering::Relaxed) {
        log::info!(
            "hf_dynamic_hud: frame at ({frame_x:.0}, {frame_y:.0}) for panel ({panel_x:.0}, \
             {panel_y:.0}); values {:.3} / {:.3} / {:.3} / {:.3} \
             (thrust / altitude / engine temp / fuel)",
            values.r150,
            values.altitude,
            values.temperature,
            values.fuel
        );
    }
}

static SHADER_PROBLEM_REPORTED: AtomicBool = AtomicBool::new(false);
/// The engine whose depth-state selector our draws keep in the overlay (depth-test-off) state,
/// set between `begin` and `finish`.
static DRAW_ENGINE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static QUAD_LOGGED: AtomicBool = AtomicBool::new(false);

/// Logs the blend descriptor the last submitted quad left behind, once. `DestBlend` (`+0x8c`) is
/// `6` (`INV_SRC_ALPHA`, alpha blending) after `0x12` and `2` (`ONE`, additive) after `0x10`.
///
/// # Safety
///
/// Game thread, between `DefaultShader::begin` and `finish`.
unsafe fn log_blend_state() {
    let engine = DRAW_ENGINE.load(Ordering::Relaxed);
    if engine < 0x1_0000 || !mem::readable(engine + 0x7c, 0x28) {
        log::warn!("hf_dynamic_hud: the blend descriptor is not readable on {engine:#x}");
        return;
    }
    // The pipeline state the sprite path keeps at `engine + 0x7c`: a `D3D11_BLEND_DESC`.
    let field = |offset: usize| unsafe { rd::<u32>(engine + offset) };
    log::info!(
        "hf_dynamic_hud: blend state at {engine:#x}: enabled {}, src {:?}, dest {:?}, op {}, \
         srcAlpha {:?}, destAlpha {:?}, opAlpha {}, mask {:#x}, last flags {:#x}",
        field(0x84),
        field(0x88),
        field(0x8c),
        field(0x90),
        field(0x94),
        field(0x98),
        field(0x9c),
        unsafe { rd::<u8>(engine + 0xa0) },
        field(0x78),
    );
}

/// The engine's current effect, swapped to `ShaderDefault` for the dashboard's own batch.
struct DefaultShader {
    engine: usize,
    previous: usize,
    default: usize,
    swapped: bool,
    /// The engine's depth-state selector before the dashboard forced the overlay state.
    previous_depth_select: u8,
}

impl DefaultShader {
    /// Reads the engine's current shader, flushes what the pass had staged and points the engine at
    /// `ShaderDefault`. `None` when the engine or the effect cannot be recognised, in which case the
    /// dashboard must not be drawn at all (another shader's emit path may not understand the quad).
    ///
    /// # Safety
    ///
    /// Game thread, inside `VideoTask_RenderBattleScene`, with the HGE instance live.
    unsafe fn begin() -> Option<Self> {
        let engine = unsafe { engine() }?;
        // SAFETY: the engine fields were proved readable.
        let default = unsafe { rd::<usize>(engine + OFF_DEFAULT_SHADER) };
        // SAFETY: pointing the engine at the ShaderDefault instance is the whole recipe; prove the
        // instance really is that class before anything writes the field.
        let is_default = default >= 0x1_0000
            && mem::readable(default, 8)
            && unsafe { rd::<usize>(default) } == SHADER_DEFAULT_VTABLE;
        if !is_default {
            report_shader_problem(&format!(
                "the engine's default shader {default:#x} is not ShaderDefault"
            ));
            return None;
        }

        // SAFETY: inside the engine object, already proved readable.
        let previous = unsafe { rd::<usize>(engine + OFF_CURRENT_SHADER) };
        // The depth-stencil state is chosen per submitted batch from this byte; the battle pass
        // may leave it set to a depth-tested state. Force the overlay state (depth test off) for
        // our batch and restore the byte afterwards.
        let previous_depth_select = unsafe { rd::<u8>(engine + OFF_DEPTH_SELECT) };
        unsafe { ((engine + OFF_DEPTH_SELECT) as *mut u8).write_unaligned(0) };
        // The per-draw writes and the diagnostics need the engine whichever branch is taken.
        DRAW_ENGINE.store(engine, Ordering::Relaxed);
        if previous == default {
            return Some(Self {
                engine,
                previous,
                default,
                swapped: false,
                previous_depth_select,
            });
        }
        // Flush the pass's staged quads (the panel blit just submitted one) so the dashboard is
        // drawn after them, exactly as the game's own end-of-pass release does.
        unsafe { release_effect(previous) };
        // SAFETY: the field `D3DEngine_SubmitVertices` writes when it selects a shader.
        unsafe { ((engine + OFF_CURRENT_SHADER) as *mut usize).write_unaligned(default) };

        Some(Self {
            engine,
            previous,
            default,
            swapped: true,
            previous_depth_select,
        })
    }

    /// Flushes the dashboard's quads and gives the engine its previous shader back. Idempotent, so
    /// the `Drop` fallback can run after an explicit call or after a panic.
    ///
    /// # Safety
    ///
    /// Must run on the same game-thread draw as [`DefaultShader::begin`].
    unsafe fn finish(&mut self) {
        // ShaderDefault stages vertices until its release slot flushes them.
        unsafe { release_effect(self.default) };
        DRAW_ENGINE.store(0, Ordering::Relaxed);
        if self.swapped {
            // SAFETY: the same field begin() wrote, same thread, still live.
            unsafe {
                ((self.engine + OFF_CURRENT_SHADER) as *mut usize).write_unaligned(self.previous)
            };
            self.swapped = false;
        }
        // Give the pass back its depth selection; the game rewrites it per batch anyway.
        // SAFETY: the same byte begin() read, same thread, still live.
        unsafe {
            ((self.engine + OFF_DEPTH_SELECT) as *mut u8)
                .write_unaligned(self.previous_depth_select)
        };
    }
}

impl Drop for DefaultShader {
    fn drop(&mut self) {
        // A panic between begin() and the explicit finish must not leave the engine pointing at the
        // default effect with the pass's shader batch unrunnable.
        unsafe { self.finish() };
    }
}

/// The D3D engine object: `Gfx_RenderQuad` passes `HGE + 8` to `Gfx_SubmitQuadA`, and that is the
/// object whose current shader picks the emit technique.
///
/// # Safety
///
/// Game thread with the HGE instance constructed.
unsafe fn engine() -> Option<usize> {
    // SAFETY: the global is written once by `Init_HGE`, before any render task runs.
    let hge = unsafe { rd::<usize>(HGE_POINTER) };
    if hge < 0x1_0000 || !mem::readable(hge, 8) {
        report_shader_problem("the HGE instance pointer is not readable");
        return None;
    }
    let engine = hge + 8;
    // SAFETY: the fields live inside the HGE allocation; prove the shader fields are readable.
    if !mem::readable(
        engine + OFF_CURRENT_SHADER,
        OFF_DEFAULT_SHADER + 8 - OFF_CURRENT_SHADER,
    ) {
        report_shader_problem("the D3D engine shader fields are not readable");
        return None;
    }
    // SAFETY: `Init_HGE` publishes the same object; a mismatch means the layout moved.
    let published = unsafe { rd::<usize>(D3D_ENGINE) };
    if published != 0 && published != engine {
        report_shader_problem(&format!(
            "HGE + 8 is {engine:#x} but Init_HGE published {published:#x}"
        ));
        return None;
    }
    Some(engine)
}

/// Calls an effect's `Effect_Release` slot: flush the staged vertices and reset the batch.
///
/// # Safety
///
/// Game thread; `effect` must be the engine's current effect or `ShaderDefault`.
unsafe fn release_effect(effect: usize) -> bool {
    if effect < 0x1_0000 || !mem::readable(effect, 8) {
        return false;
    }
    // SAFETY: the object was proved readable.
    let vtable = unsafe { rd::<usize>(effect) };
    if vtable < 0x1_0000 || !mem::readable(vtable + EFFECT_RELEASE_SLOT, 8) {
        return false;
    }
    // SAFETY: the vtable slot is readable; `Effect_Release` is the slot
    // `D3DEngine_SubmitVertices` calls when it switches shaders.
    let release: unsafe extern "win64" fn(usize) =
        unsafe { std::mem::transmute(rd::<usize>(vtable + EFFECT_RELEASE_SLOT)) };
    // SAFETY: the engine's own calling convention for this slot (`this` in RCX).
    unsafe { release(effect) };
    true
}

/// One log line for a broken shader hand-off; the dashboard then stays hidden instead of flickering.
fn report_shader_problem(problem: &str) {
    if !SHADER_PROBLEM_REPORTED.swap(true, Ordering::Relaxed) {
        log::error!("hf_dynamic_hud: not drawing the dashboard: {problem}");
    }
}

/// The needle's rotation in radians for a 0..1 value.
fn needle_rotation(dial: &Dial, value: f32) -> f32 {
    let value = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let degrees = dial.start_degrees + value * dial.sweep_degrees - NEEDLE_ART_OFFSET;
    degrees.to_radians()
}

unsafe fn render(sprite: usize, x: f32, y: f32, rotation: f32) {
    unsafe { render_scaled(sprite, x, y, rotation, 1.0) };
}

unsafe fn render_scaled(sprite: usize, x: f32, y: f32, rotation: f32, scale: f32) {
    unsafe { render_scaled_colored(sprite, x, y, rotation, scale, WHITE) };
}

unsafe fn render_scaled_colored(
    sprite: usize,
    x: f32,
    y: f32,
    rotation: f32,
    scale: f32,
    colour: u32,
) {
    // The panel blit's own setup (the HUD layer's Z), except that the blend byte is `0x12`: the
    // panel's `0x10` only clears the alpha-bit, which makes the descriptor additive.
    let layer_z: LayerZFn = unsafe { std::mem::transmute(LAYER_Z) };
    let set_z: SetZFn = unsafe { std::mem::transmute(SET_Z) };
    unsafe { set_z(sprite, layer_z(HUD_LAYER), -1) };
    unsafe {
        (sprite as *mut u32)
            .byte_add(SPRITE_BLEND)
            .write_unaligned(BLEND_OPAQUE)
    };
    unsafe {
        (sprite as *mut f32)
            .byte_add(SPRITE_SCALE)
            .write_unaligned(1.0)
    };
    // Draw with the depth test off, exactly like the HUD: the selector byte picks the
    // depth-stencil state, and the batch flush that ran just before may have set it again.
    let engine = DRAW_ENGINE.load(Ordering::Relaxed);
    if engine >= 0x1_0000 {
        unsafe { ((engine + OFF_DEPTH_SELECT) as *mut u8).write_unaligned(0) };
    }
    let set_color: SetColorFn = unsafe { std::mem::transmute(SET_COLOR) };
    // White, all corners: the shared media copy may have been recoloured by another user.
    unsafe { set_color(sprite, colour, -1) };
    let render_ex: RenderExFn = unsafe { std::mem::transmute(RENDER_EX) };
    // scaleY 0 means "same as scaleX".
    unsafe { render_ex(sprite, x, y, rotation, scale, 0.0) };
}

unsafe fn sprites() -> Option<&'static Sprites> {
    if LOAD_FAILED.load(Ordering::Relaxed) {
        return None;
    }
    if let Some(sprites) = SPRITES.get() {
        return Some(sprites);
    }
    let load: SpriteLoadFn = unsafe { std::mem::transmute(SPRITE_LOAD) };
    let load_one = |name: &'static [u8], label: &str| -> Option<usize> {
        // SAFETY: the names are NUL-terminated ASCII from the shipped .res files.
        let sprite = unsafe { load(name.as_ptr() as *const c_char, 0, WHITE) };
        if sprite == 0 {
            log::warn!("hf_dynamic_hud: sprite '{label}' not found; the dashboard is disabled");
            LOAD_FAILED.store(true, Ordering::Relaxed);
            None
        } else {
            Some(sprite)
        }
    };
    let frame = load_one(b"avion_main\0", "avion_main")?;
    let r150 = load_one(R150.sprite, "avion_arrow_04")?;
    let altitude = load_one(ALTITUDE.sprite, "avion_arrow_04")?;
    let temperature = load_one(TEMPERATURE.sprite, "avion_arrow_02")?;
    let fuel = load_one(FUEL.sprite, "avion_arrow_07")?;
    log::info!(
        "hf_dynamic_hud: sprites loaded (frame {frame:#x}, needles {r150:#x} {altitude:#x} \
         {temperature:#x} {fuel:#x})"
    );
    Some(SPRITES.get_or_init(|| Sprites {
        frame,
        r150,
        altitude,
        temperature,
        fuel,
    }))
}

struct Values {
    r150: f32,
    altitude: f32,
    temperature: f32,
    fuel: f32,
}

unsafe fn values() -> Values {
    let config = config::get();
    let profile: GetProfileFn = unsafe { std::mem::transmute(GET_PROFILE) };
    let player_creature: PlayerCreatureFn = unsafe { std::mem::transmute(PLAYER_CREATURE) };
    let profile = unsafe { profile() };
    let ship = if profile == 0 {
        0
    } else {
        unsafe { player_creature(profile, 0) }
    };
    if ship < 0x1_0000 {
        return Values {
            r150: 0.0,
            altitude: 0.0,
            temperature: 0.0,
            fuel: 0.0,
        };
    }

    let bank_one_force = unsafe { rd::<f32>(ship + OFF_BANK_ONE_FORCE) };
    let bank_two_force = unsafe { rd::<f32>(ship + OFF_BANK_TWO_FORCE) };
    let bank_thrust = unsafe { rd::<f32>(ship + OFF_THRUST_LEFT) }
        + unsafe { rd::<f32>(ship + OFF_THRUST_RIGHT) };
    let max_thrust = bank_thrust * config.afterburner_multiplier;

    let high_y = unsafe { rd::<f32>(LEVEL_HIGH_Y) };
    let low_y = unsafe { rd::<f32>(LEVEL_LOW_Y) };
    let hull_y = unsafe { rd::<f32>(ship + OFF_HULL_Y) };

    let (engine_temp_sum, engines) = unsafe { engine_temperatures(ship) };

    let fuel_total = unsafe { rd::<f64>(ship + OFF_FUEL_TOTAL) };
    let fuel_init = unsafe { rd::<f32>(ship + OFF_FUEL_INIT) } as f64;

    Values {
        r150: fraction(bank_one_force + bank_two_force, max_thrust),
        altitude: fraction(high_y - hull_y, high_y - low_y),
        temperature: fraction(
            engine_temp_sum / engines.max(1) as f32,
            config.engine_temp_max,
        ),
        fuel: fraction_64(fuel_total, fuel_init),
    }
}

/// The sum of every engine's temperature and the engine count, walked from the creature's
/// `thrusters` vector (the stat pass fills it with parts whose `m_mdl_thrust != 0`).
///
/// The creature's `+0x1824` accumulator cannot be used: `Creature_AccumulatePartStats` adds to it
/// only for parts whose `m_mdl_thrust == 0`, so it sums non-engine temperatures and never moves the
/// dial.
///
/// # Safety
///
/// `ship` must be a live player creature (checked by the caller).
unsafe fn engine_temperatures(ship: usize) -> (f32, usize) {
    let begin = unsafe { rd::<usize>(ship + OFF_THRUSTERS) };
    let end = unsafe { rd::<usize>(ship + OFF_THRUSTERS + 8) };
    if end <= begin || begin < 0x1_0000 {
        return (0.0, 0);
    }
    let count = (end - begin) / LINK_STRIDE;
    let mut sum = 0.0f32;
    let mut engines = 0usize;
    for index in 0..count {
        let record = begin + index * LINK_STRIDE;
        if !mem::readable(record, LINK_STRIDE) {
            continue;
        }
        // The Link record's node (the part body) is at +8.
        let part = unsafe { rd::<usize>(record + 8) };
        if part < 0x1_0000 || !mem::readable(part + OFF_PART_TEMPERATURE, 4) {
            continue;
        }
        let temperature = unsafe { rd::<f32>(part + OFF_PART_TEMPERATURE) };
        if temperature.is_finite() {
            sum += temperature;
            engines += 1;
        }
    }
    (sum, engines)
}

/// `value / full`, clamped to 0..1; a non-positive or non-finite `full` reads 0.
fn fraction(value: f32, full: f32) -> f32 {
    if !value.is_finite() || !full.is_finite() || full <= 0.0 {
        return 0.0;
    }
    (value / full).clamp(0.0, 1.0)
}

fn fraction_64(value: f64, full: f64) -> f32 {
    if !value.is_finite() || !full.is_finite() || full <= 0.0 {
        return 0.0;
    }
    (value / full).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hook_site_is_the_left_panel_blit() {
        assert_eq!(CALL_SITE, 0x1403090fc);
        assert_eq!(CALL_RESUME, CALL_SITE + CALL_BYTES.len());
        assert_eq!(CALL_BYTES, [0xe8, 0xbf, 0x94, 0xe6, 0xff]);
    }

    #[test]
    fn the_trampoline_replays_the_blit_then_draws() {
        const BASE: usize = 0x1_4004_0000;
        let code = trampoline().build(BASE).expect("builds");
        // The preserved call keeps RCX/XMM1/XMM2, and the setup hands the callback (x, y).
        assert_eq!(code[0], 0x50, "PUSH RAX starts the preserved call");
        assert!(
            code.windows(6)
                .any(|window| window == MOVAPS_XMM0_XMM1_MOVAPS_XMM1_XMM2),
            "the panel position is forwarded as two floats"
        );
        let blit = (PANEL_BLIT as u64).to_le_bytes();
        let blit_at = code
            .windows(8)
            .position(|window| window == blit)
            .expect("the panel blit is replayed with the preserved arguments");
        let draw = (draw_overlay as *const () as usize as u64).to_le_bytes();
        let draw_at = code
            .windows(8)
            .position(|window| window == draw)
            .expect("the dashboard is drawn from the same trampoline");
        assert!(
            blit_at < draw_at,
            "the panel quad is submitted before the dashboard batch"
        );
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (BASE + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, CALL_RESUME as isize);
    }

    #[test]
    fn the_shader_recipe_stays_pinned_to_1163() {
        assert_eq!(SHADER_DEFAULT_VTABLE, 0x1403570c8);
        assert_eq!(HGE_POINTER, 0x1439e8670);
        assert_eq!(D3D_ENGINE, 0x143a13950);
        assert_eq!(OFF_CURRENT_SHADER, 0x1a0);
        assert_eq!(OFF_DEFAULT_SHADER, 0x228);
        assert_eq!(OFF_DEPTH_SELECT, 0x1c4);
        assert_eq!(EFFECT_RELEASE_SLOT, 0x28);
    }

    #[test]
    fn the_sprite_blend_byte_selects_alpha_blending() {
        // `Render_SetBlendState` reads bit 1 only: clear means `DestBlend = ONE` (additive), set
        // means `INV_SRC_ALPHA` (alpha). Bit 0 picks the additive pixel shader, bit 4 the HUD's
        // extra composite/depth handling that the battle panels also ask for.
        assert_eq!(BLEND_OPAQUE & 1, 0, "bit 0 must stay clear: ps_modulate");
        assert_eq!(BLEND_OPAQUE & 2, 2, "bit 1 is the alpha-blend bit");
        assert_eq!(BLEND_OPAQUE, 0x12);
    }

    #[test]
    fn the_frame_lands_on_the_panel_cutout() {
        // The panel arrives as (x, y); the frame's cut-out is SCREEN_CUTOUT inside it.
        let defaults = config::Config::default();
        let (panel_x, panel_y) = (0.0f32, 1080.0 - 300.0);
        let frame_x = panel_x - SCREEN_CUTOUT.0 + defaults.frame_offset_x;
        let frame_y = panel_y - SCREEN_CUTOUT.1 + defaults.frame_offset_y;
        assert_eq!(frame_x + SCREEN_CUTOUT.0, panel_x);
        assert_eq!(frame_y + SCREEN_CUTOUT.1, panel_y);
    }

    #[test]
    fn a_value_of_zero_points_at_the_start_and_one_at_the_end() {
        let dial = &FUEL;
        // rotation is measured from the artwork's down-pointing rest pose
        let start = needle_rotation(dial, 0.0).to_degrees();
        let end = needle_rotation(dial, 1.0).to_degrees();
        assert!((start - (dial.start_degrees - 180.0)).abs() < 1e-3);
        assert!((end - (dial.start_degrees + dial.sweep_degrees - 180.0)).abs() < 1e-3);
        assert!((end - start - dial.sweep_degrees).abs() < 1e-3);
    }

    #[test]
    fn needle_values_are_clamped_and_nan_reads_zero() {
        assert!(
            (needle_rotation(&R150, 2.0).to_degrees()
                - (R150.start_degrees + R150.sweep_degrees - 180.0))
                .abs()
                < 1e-3
        );
        assert!(
            (needle_rotation(&R150, -1.0).to_degrees() - (R150.start_degrees - 180.0)).abs() < 1e-3
        );
        assert!(
            (needle_rotation(&R150, f32::NAN).to_degrees() - (R150.start_degrees - 180.0)).abs()
                < 1e-3
        );
    }

    #[test]
    fn fractions_clamp_and_survive_nonsense() {
        assert_eq!(fraction(1.0, 2.0), 0.5);
        assert_eq!(fraction(-1.0, 2.0), 0.0);
        assert_eq!(fraction(3.0, 2.0), 1.0);
        assert_eq!(fraction(1.0, 0.0), 0.0);
        assert_eq!(fraction(1.0, -2.0), 0.0);
        assert_eq!(fraction(f32::NAN, 2.0), 0.0);
        assert_eq!(fraction(1.0, f32::NAN), 0.0);
        assert_eq!(fraction_64(5.0_f64, 10.0_f64), 0.5);
        assert_eq!(fraction_64(5.0_f64, 0.0_f64), 0.0);
    }

    #[test]
    fn the_creature_offsets_match_the_163_layout() {
        assert_eq!(OFF_BANK_ONE_FORCE, 0x17fc);
        assert_eq!(OFF_BANK_TWO_FORCE, 0x1800);
        assert_eq!(OFF_THRUST_LEFT, 0x1664);
        assert_eq!(OFF_THRUST_RIGHT, 0x1668);
        assert_eq!(OFF_THRUSTERS, 0x1390);
        assert_eq!(OFF_HULL_Y, 0x1844);
        assert_eq!(OFF_FUEL_TOTAL, 0x1638);
        assert_eq!(OFF_FUEL_INIT, 0x1994);
        assert_eq!(OFF_PART_TEMPERATURE, 0x2ec);
        assert_eq!(LINK_STRIDE, 0x18);
    }
}
