//! Shared battle-HUD plumbing: the detour, the shader recipe and the sprite calls both dashboards
//! draw through.
//!
//! The hook is the left battle ship panel blit inside `VideoTask_RenderBattleScene`
//! (`0x1403090fc`). It only runs when the game actually drew the panel, so the dashboards come and
//! go with the battle HUD and never linger on the pre-battle screen. The trampoline records the
//! panel's top-left and sprite, and then either
//!
//! * replays the stock blit and draws the `small` (`avion_main`) dashboard around it, or
//! * leaves the blit to the `large` dashboard, which draws the ship panel itself at half size
//!   inside its own screen cut-out.
//!
//! Both then draw their needles and lamps in the same batch (see `avion.rs` and `example2.rs`, the
//! files are named after the artwork rather than the config value). `dashboard = "vanilla"` never
//! reaches this module: no hook is installed at all.
//!
//! The batch runs under the engine's `ShaderDefault` effect, not under the battle pass's shader:
//! `Gfx_QuadPositionFromExtents` / `Gfx_QuadRenderEx` submit through `Gfx_SubmitQuadA`, which emits
//! the quad with whichever shader the D3D engine currently holds (`engine + 0x1a0`) and that shader
//! picks the technique. `engine + 0x228` is the `ShaderDefault` instance `InitD3DEngine` builds; its
//! `ps_modulate` technique is texture x vertex colour - the effect the whole GUI draws through.
//! Each frame therefore swaps the engine's current shader to it for this batch, releases the effect
//! to flush the quad (ShaderDefault stages vertices until released), and puts the previous shader
//! back.
//!
//! The sprite's blend byte is what decides **transparency**: `Render_SetBlendState` (`0x140086500`)
//! rewrites the blend descriptor's `DestBlend` from bit 1 of that byte to `ONE` (additive) when bit
//! 1 is clear and to `INV_SRC_ALPHA` (ordinary alpha blending) when it is set. The battle ship
//! panels use `0x10` (bit 4 set, bit 1 clear - additive HUD by design), which is why copying that
//! value made the phase-1 frame a ghost. Ordinary art draws with `0x02`; the additive value is
//! kept for the lamp glow and the panels' default composite. **Bit 4 must stay clear**: it arms a
//! one-quad screen-blend latch, which is what made the `large` frame translucent (§`BLEND_OPAQUE`).

use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;

use patchy::{Condition, Trampoline};
use windows_sys::Win32::System::Memory::{VirtualProtect, PAGE_EXECUTE_READWRITE};

use crate::avion;
use crate::config;
use crate::example2;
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

/// The right (target) panel blit, 85 bytes after the left one: `CALL Gfx_QuadPositionFromExtents`
/// with the target's sprite in RCX, gated on the battle having a target. The `large` dashboard moves
/// that panel into its own screen, so the stock blit is suppressed and the sprite recorded.
pub(crate) const TARGET_CALL_SITE: usize = 0x1_4030_9151;
pub(crate) const TARGET_CALL_BYTES: [u8; 5] = [0xe8, 0x6a, 0x94, 0xe6, 0xff];
const TARGET_CALL_RESUME: usize = 0x1_4030_9156;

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
/// has `DepthEnable = 0` - the overlay the HUD wants, so the dashboards are never depth-culled.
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
/// The sprite blend byte (`+0x168`), read per quad by `Render_SetBlendState` (`0x140086500`).
///
/// | bit | effect |
/// |---|---|
/// | 0 | pixel-shader technique (`ps_add` vs `ps_modulate`, shader slot `+0x70`) |
/// | 1 | `DestBlend`: clear = `ONE` (additive), set = `INV_SRC_ALPHA` (ordinary alpha) |
/// | 4 | **the overlay latch**, see below |
///
/// Bit 4 is a trap: when a quad asks for it and the *previous* quad did not, the function copies the
/// blend descriptor into `DAT_1403ef140`, builds the special `SrcBlend INV_DEST_COLOR / DestBlend
/// ONE` variant (i.e. `dst + src * (1 - dst)`, a screen blend) and **writes it into the live
/// descriptor at engine `+0x7c`**. Only the *next* call restores the saved one, so exactly one quad
/// per such transition is drawn as a screen blend - a "translucent" quad.
///
/// That is what made the `large` frame translucent: in `small` mode the stock panel blit (`0x10`,
/// emitted by our trampoline) absorbs the transition, but `large` skips that blit, so the *frame*
/// was the first bit-4 quad after the battle pass and got the screen blend. The dashboard now
/// leaves bit 4 clear everywhere: `0x02` is plain alpha blending, `0x00` plain additive, and the
/// latch is never armed by us.
pub(crate) const BLEND_OPAQUE: u32 = 0x02;
pub(crate) const BLEND_ADDITIVE: u32 = 0x00;
const HUD_LAYER: i32 = 3;

const SPRITE_LOAD: usize = 0x1_4021_b0a0;
const RENDER_EX: usize = 0x1_4017_2aa0;
const SET_COLOR: usize = 0x1_4017_2ae0;
const SPRITE_BLEND: usize = 0x168;
const SPRITE_SCALE: usize = 0x16c;
const SPRITE_HOTSPOT: usize = 0x198;
/// The artwork's own size in pixels (`+0x188` x `+0x18c`).
const SPRITE_EXTENTS: usize = 0x188;
pub(crate) const WHITE: u32 = 0xffff_ffff;

const GET_PROFILE: usize = 0x1_4029_2a90;
const PLAYER_CREATURE: usize = 0x1_4029_24b0;
const GET_STATS: usize = 0x1_4028_1e00;

/// The `large` dashboard's panel windows want the ship schematic and its text and nothing else, so
/// the panel render target's own backdrop layer is skipped: `DrawNoiseHudOverlay` (`0x1402f7f00`)
/// draws `noise_01` (350 x 315, the whole panel) plus `noise_strip_01/02/03` - the scanline/noise
/// layer `DrawBattleShipPanel` calls last, with the argument rectangle `(0, 0, 350, 300)`. The map
/// screen's `displayShortage` (`0x1402fa094`) calls the same function with a 287 x 197 rectangle, so
/// the gate on the height keeps the rest of the game untouched.
pub(crate) const NOISE_SITE: usize = 0x1_402f_7f00;
/// `MOV RAX,RSP` + `MOV [RAX+8],RBX` - two whole instructions, no RIP-relative operand.
pub(crate) const NOISE_BYTES: [u8; 7] = [0x48, 0x8b, 0xc4, 0x48, 0x89, 0x58, 0x08];
const NOISE_RESUME: usize = 0x1_402f_7f07;
/// The ship panel's noise rectangle height (`DrawNoiseHudOverlay(0, 0, 350, 300)`).
const PANEL_NOISE_HEIGHT: f32 = 300.0;
/// `MOVAPS XMM0,XMM2; MOVAPS XMM1,XMM3` - the gate takes (width, height).
const MOVAPS_WIDTH_HEIGHT: [u8; 6] = [0x0f, 0x28, 0xc2, 0x0f, 0x28, 0xcb];
/// `TEST RAX,RAX`.
const TEST_RAX: [u8; 3] = [0x48, 0x85, 0xc0];
/// `SUB RSP,8` / `ADD RSP,8`: a function entry is 8 mod 16, `preserved_call`'s bridge is written for
/// a mid-function (0 mod 16) site.
const SUB_RSP_8: [u8; 4] = [0x48, 0x83, 0xec, 0x08];
const ADD_RSP_8: [u8; 4] = [0x48, 0x83, 0xc4, 0x08];
const RET: u8 = 0xc3;

/// True when the noise layer may draw. The ship panel's own call returns false, everything else is
/// left alone. Under `probe_draws` each distinct rectangle the game asks for is logged once, so
/// a play log proves which calls the gate really sees.
unsafe extern "C" fn noise_gate(width: f32, height: f32) -> u32 {
    let panel = (height - PANEL_NOISE_HEIGHT).abs() < 1.0;
    if config::get().probe_draws {
        log_noise_call(width, height, panel);
    }
    u32::from(!panel)
}

static NOISE_LOGGED: AtomicU32 = AtomicU32::new(0);
static NOISE_LAST: AtomicU32 = AtomicU32::new(u32::MAX);

/// One line per distinct `(width, height)` the noise layer is called with, at most 8 of them.
fn log_noise_call(width: f32, height: f32, skipped: bool) {
    let key = width.to_bits() ^ height.to_bits().rotate_left(16);
    if NOISE_LAST.swap(key, Ordering::Relaxed) == key {
        return;
    }
    if NOISE_LOGGED.fetch_add(1, Ordering::Relaxed) >= 8 {
        return;
    }
    log::info!(
        "hf_dynamic_hud: noise layer called for {width:.0} x {height:.0} - {}",
        if skipped {
            "skipped (ship panel)"
        } else {
            "drawn (not the ship panel)"
        }
    );
}

/// The trampoline that skips `DrawNoiseHudOverlay` for the ship panel only: ask [`noise_gate`], and
/// either return straight to the caller (the panel call) or replay the stolen prologue and continue
/// in the original function.
pub(crate) fn noise_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    let draw = trampoline.new_label();
    trampoline.bytes(&SUB_RSP_8);
    trampoline.preserved_call(
        noise_gate as *const (),
        &MOVAPS_WIDTH_HEIGHT,
        &[],
        patchy::ReturnType::Rax,
    );
    trampoline.bytes(&ADD_RSP_8);
    trampoline.bytes(&TEST_RAX);
    trampoline.jump_if(Condition::NotEqual, draw);
    // The panel's call: a plain return, exactly as the version that does not draw does.
    trampoline.bytes(&[RET]);
    trampoline.bind(draw).expect("the label is unbound once");
    trampoline.bytes(&NOISE_BYTES);
    trampoline.relative_jump(NOISE_RESUME);
    trampoline
}

/// `DrawBattleShipPanel`'s entry, used **only** by the `probe_draws` diagnostic now: it opens the
/// per-panel draw window. The panel's backdrop is not cleared here any more - the game clears the
/// target itself, see [`PANEL_CLEAR_COLOUR_SITE`].
pub(crate) const PANEL_SITE: usize = 0x1_402f_de80;
/// `MOV RAX,RSP` + `MOV [RAX+0x18],RBX` - two whole instructions, no RIP-relative operand.
pub(crate) const PANEL_BYTES: [u8; 7] = [0x48, 0x8b, 0xc4, 0x48, 0x89, 0x58, 0x18];
const PANEL_RESUME: usize = 0x1_402f_de87;

/// **The panel's backdrop is the game's own clear of the panel's render target.**
///
/// `D3DEngine_SetVertexColor` (`0x1400837a0`, a misnomer) is really
/// `D3DEngine_ClearTarget(engine, target, argb)`: it splits the colour into four floats and calls
/// `ID3D11DeviceContext::ClearRenderTargetView` - the device context's vtable slot `+0x190`, three
/// above the `ClearDepthStencilView` (`+0x1a8`) that `Gfx_ClearDepthBuffer` uses - with the render
/// target view taken from **`target + 0x58`**.
///
/// `DrawBattleShipPanel` calls it once, at its entry, with `0xff323c3c` (`0x1402fe00d`), and that is
/// exactly the flat blue-grey plate the x-ray windows show: with every atlas blank it measures
/// `(50, 60, 60)` = `0x32, 0x3c, 0x3c`. Nothing else paints it, which is why skipping the noise
/// layer, the composites and the part draws never removed it.
///
/// The fix is therefore four bytes of data: the `imm32` of `MOV R8D, 0xff323c3c` becomes zero, so the
/// game clears the panel to transparent black and the target then holds only the schematic and the
/// text. Our additive composite leaves the frame art underneath untouched.
pub(crate) const PANEL_CLEAR_COLOUR_SITE: usize = 0x1_402f_dfff;
/// The stock clear colour, kept so a test can prove the patched immediate is the only difference.
#[cfg(test)]
pub(crate) const PANEL_CLEAR_COLOUR_VANILLA: [u8; 4] = [0x3c, 0x3c, 0x32, 0xff];
pub(crate) const PANEL_CLEAR_COLOUR_TRANSPARENT: [u8; 4] = [0x00, 0x00, 0x00, 0x00];

/// The clear call's colour argument, so a wrong site can never be patched blindly:
/// `MOV R8D, 0xff323c3c` at `0x1402fdffd` (six bytes), the immediate being the four patched bytes.
pub(crate) const PANEL_CLEAR_INSTRUCTION_SITE: usize = 0x1_402f_dffd;
pub(crate) const PANEL_CLEAR_INSTRUCTION: [u8; 6] = [0x41, 0xb8, 0x3c, 0x3c, 0x32, 0xff];
pub(crate) const PANEL_CLEAR_INSTRUCTION_PATCHED: [u8; 6] = [0x41, 0xb8, 0x00, 0x00, 0x00, 0x00];

/// Points the panel's own clear at transparent black. Verifies the whole six-byte instruction first
/// (the Steam build unpacks itself during loader start, so the check is retried like every detour).
pub(crate) fn patch_panel_clear_colour() -> Result<(), String> {
    let mut problem = String::from("not readable");
    for attempt in 0..=20 {
        if mem::readable(PANEL_CLEAR_INSTRUCTION_SITE, PANEL_CLEAR_INSTRUCTION.len()) {
            // SAFETY: the range was just proved readable and is exactly the instruction's length.
            let current = unsafe {
                std::slice::from_raw_parts(
                    PANEL_CLEAR_INSTRUCTION_SITE as *const u8,
                    PANEL_CLEAR_INSTRUCTION.len(),
                )
            };
            if current == PANEL_CLEAR_INSTRUCTION_PATCHED {
                return Ok(());
            }
            if current == PANEL_CLEAR_INSTRUCTION {
                if attempt > 0 {
                    log::info!(
                        "hf_dynamic_hud: {:#x} matched after {attempt} retr(ies)",
                        PANEL_CLEAR_INSTRUCTION_SITE
                    );
                }
                // SAFETY: the instruction bytes were verified above.
                return unsafe {
                    write_code(PANEL_CLEAR_COLOUR_SITE, &PANEL_CLEAR_COLOUR_TRANSPARENT)
                };
            }
            problem = format!("bytes {current:02x?} differ from the Steam 1.163 build");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(format!(
        "{:#x}: {problem}; the panel keeps its dark backdrop",
        PANEL_CLEAR_INSTRUCTION_SITE
    ))
}

/// Writes `bytes` into an executable page, restoring the original protection afterwards.
unsafe fn write_code(address: usize, bytes: &[u8]) -> Result<(), String> {
    let mut previous = 0u32;
    // SAFETY: `address` is inside a verified instruction; the protection change is scoped to those
    // bytes and restored immediately.
    let changed = unsafe {
        VirtualProtect(
            address as *const _,
            bytes.len(),
            PAGE_EXECUTE_READWRITE,
            &mut previous,
        )
    };
    if changed == 0 {
        return Err(format!(
            "VirtualProtect failed for {address:#x}; site not patched"
        ));
    }
    // SAFETY: the page is writable for exactly these bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len()) };
    let mut restored = 0u32;
    // SAFETY: restoring the original protection; the return value is not needed.
    unsafe { VirtualProtect(address as *const _, bytes.len(), previous, &mut restored) };
    Ok(())
}

/// The callback of the panel-entry hook, which only feeds the `probe_draws` diagnostic.
unsafe extern "C" fn panel_entry(surface: usize, depth: usize) {
    let _ = depth;
    let _ = catch_unwind(AssertUnwindSafe(|| open_panel_window(surface)));
}

/// The trampoline that clears the panel's target at the function's entry and then runs the original.
pub(crate) fn panel_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    trampoline.bytes(&SUB_RSP_8);
    trampoline.preserved_call(panel_entry as *const (), &[], &[], patchy::ReturnType::None);
    trampoline.bytes(&ADD_RSP_8);
    trampoline.bytes(&PANEL_BYTES);
    trampoline.relative_jump(PANEL_RESUME);
    trampoline
}

/// One of the three draws in `DrawBattleShipPanel` that put the panel's 350 x 300 render target onto
/// whatever render target is bound (the panel's own, in the two "before the parts" cases).
///
/// `D3DEngine_SubmitVertices` (`0x1400830f0`) submits a **single vertex** and switches the shader to
/// its second argument, so these are not quad draws: the shader expands the one vertex over its own
/// screen rect. `D3DEngine_DrawVertices1(engine, shader, src, arg4, flag)` takes the shader
/// explicitly, `D3DEngine_DrawVertices1ToTarget(engine, src, state, resize)` uses the engine's
/// default shader (`engine + 0x228`) - which is why `0x143a13980` is a *shader*, not a quad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompositeSite {
    /// `DrawVertices1` with the screen-rect shader, right before the part loop.
    Pre,
    /// `DrawVertices1ToTarget` with the default shader, right after the part loop and before the
    /// text: the normal battle path, and the only composite a real battle runs.
    Mid,
    /// The same `DrawVertices1ToTarget` on the branch whose player loop found no player at all.
    Post,
}

/// The three composite call sites. The dashboard composites the panel itself, so skipping them costs
/// the game's own panel draw and nothing else - but note `Post` is dead code in a real battle (its
/// branch is the empty-profile fallback), which is why skipping `Pre` + `Post` alone changed nothing.
pub(crate) const PANEL_COMPOSITE_SITES: [(CompositeSite, usize, [u8; 5], usize); 3] = [
    // CALL D3DEngine_DrawVertices1
    (
        CompositeSite::Pre,
        0x1_402f_e1e0,
        [0xe8, 0xfb, 0x52, 0xd8, 0xff],
        0x1_402f_e1e5,
    ),
    // CALL D3DEngine_DrawVertices1ToTarget
    (
        CompositeSite::Mid,
        0x1_402f_e760,
        [0xe8, 0x3b, 0x4e, 0xd8, 0xff],
        0x1_402f_e765,
    ),
    // CALL D3DEngine_DrawVertices1ToTarget
    (
        CompositeSite::Post,
        0x1_4030_0323,
        [0xe8, 0x78, 0x32, 0xd8, 0xff],
        0x1_4030_0328,
    ),
];

/// A trampoline that does nothing but jump back: the patched call never runs.
pub(crate) fn skip_trampoline(resume: usize) -> Trampoline {
    let mut trampoline = Trampoline::new();
    trampoline.relative_jump(resume);
    trampoline
}

/// The 14 `Text_DrawSingleLineFormat` (`0x14016f290`) calls inside `DrawBattleShipPanel`: TADS
/// timer, FUEL, EVAC, FSS, the expendables and the rest of the panel's text.
///
/// Skipping them empties both x-ray panels without touching the functions that build the numbers
/// (`Text_RightPadInteger`, `Gui_LookupStringByKey`, `Font_SetColor`), which keep the panel's own
/// state machine intact - the same recipe as the `xray_skip` composites. Each entry is the call
/// site and the five `CALL rel32` bytes Ghidra reads there, so a wrong build can never be patched
/// blindly (trap: `patchy` byte checks are strict).
pub(crate) const PANEL_TEXT_SITES: [(usize, [u8; 5]); 14] = [
    (0x1_402f_ef0f, [0xe8, 0x7c, 0x03, 0xe7, 0xff]),
    (0x1_402f_f17c, [0xe8, 0x0f, 0x01, 0xe7, 0xff]),
    (0x1_402f_f345, [0xe8, 0x46, 0xff, 0xe6, 0xff]),
    (0x1_402f_f3e8, [0xe8, 0xa3, 0xfe, 0xe6, 0xff]),
    (0x1_402f_f5d6, [0xe8, 0xb5, 0xfc, 0xe6, 0xff]),
    (0x1_402f_f713, [0xe8, 0x78, 0xfb, 0xe6, 0xff]),
    (0x1_402f_f83f, [0xe8, 0x4c, 0xfa, 0xe6, 0xff]),
    (0x1_402f_f96f, [0xe8, 0x1c, 0xf9, 0xe6, 0xff]),
    (0x1_402f_fb19, [0xe8, 0x72, 0xf7, 0xe6, 0xff]),
    (0x1_402f_fc5a, [0xe8, 0x31, 0xf6, 0xe6, 0xff]),
    (0x1_402f_fdfe, [0xe8, 0x8d, 0xf4, 0xe6, 0xff]),
    (0x1_402f_ff0a, [0xe8, 0x81, 0xf3, 0xe6, 0xff]),
    (0x1_4030_007b, [0xe8, 0x10, 0xf2, 0xe6, 0xff]),
    (0x1_4030_0195, [0xe8, 0xf6, 0xf0, 0xe6, 0xff]),
];

/// Where `Text_DrawSingleLineFormat` lives; the entries above must all reach it.
#[cfg(test)]
const TEXT_DRAW: usize = 0x1_4016_f290;

/// The part-colour block of `DrawBattleShipPanel`'s part loop (`0x1402fe39c` .. `0x1402fe42f`).
///
/// The loop calls `GetPartFlagsWord` (`0x1400457d0`, which returns `Stats + 0xb0`, the `m_category`
/// word) and tests only the low byte: bit 1 (armour) writes white, bit 0 (fuel) writes the light
/// blue `(105, 172, 240)`, bit 4 (ammo) writes yellow, and anything else keeps the dark warm grey
/// `(51, 50, 45)`. Coloured parts also get `body + 0x944 = 0`, the grey default `body + 0x98c = 1.0`
/// (both restored at the end of the iteration). The palette hook replaces this whole block with
/// [`panel_palette`] and resumes at [`PALETTE_RESUME`] with the colour array already filled.
pub(crate) const PALETTE_SITE: usize = 0x1_402f_e39c;
pub(crate) const PALETTE_RESUME: usize = 0x1_402f_e42f;
/// The 147 bytes of the original selection block (layer 1.163), checked before the detour is
/// prepared: the three `m_category` branches with their exact float immediates.
pub(crate) const PALETTE_BLOCK: [u8; 147] = [
    0xa8, 0x02, 0x74, 0x2c, 0xc7, 0x44, 0x24, 0x44, 0x00, 0x00, 0x80, 0x3f, 0xc7, 0x44, 0x24, 0x38,
    0x00, 0x00, 0x80, 0x3f, 0xc7, 0x44, 0x24, 0x3c, 0x00, 0x00, 0x80, 0x3f, 0xc7, 0x44, 0x24, 0x40,
    0x00, 0x00, 0x80, 0x3f, 0xc7, 0x83, 0x44, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xeb, 0x63,
    0xa8, 0x01, 0x74, 0x2c, 0xc7, 0x44, 0x24, 0x44, 0x00, 0x00, 0x80, 0x3f, 0xc7, 0x44, 0x24, 0x38,
    0xd3, 0xd2, 0xd2, 0x3e, 0xc7, 0x44, 0x24, 0x3c, 0xad, 0xac, 0x2c, 0x3f, 0xc7, 0x44, 0x24, 0x40,
    0xf1, 0xf0, 0x70, 0x3f, 0xc7, 0x83, 0x44, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xeb, 0x33,
    0xa8, 0x10, 0x74, 0x25, 0xc7, 0x44, 0x24, 0x44, 0x00, 0x00, 0x80, 0x3f, 0xc7, 0x44, 0x24, 0x38,
    0x00, 0x00, 0x80, 0x3f, 0x48, 0xc7, 0x44, 0x24, 0x3c, 0x00, 0x00, 0x80, 0x3f, 0xc7, 0x83, 0x44,
    0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xeb, 0x0a, 0xc7, 0x83, 0x8c, 0x09, 0x00, 0x00, 0x00,
    0x00, 0x80, 0x3f,
];

/// `m_category` bits (`Stats + 0xb0`, see `hf_notes/docs/structures.md`). The panel loop's byte
/// test only reaches bits 0..7; the engine bit is bit 8, which is why the original palette has no
/// engine colour at all.
pub(crate) const CAT_FUEL: u32 = 1 << 0;
pub(crate) const CAT_ARMOR: u32 = 1 << 1;
pub(crate) const CAT_AMMO: u32 = 1 << 4;
pub(crate) const CAT_GUN: u32 = 1 << 5;
pub(crate) const CAT_CREW: u32 = 1 << 11;
pub(crate) const CAT_ENGINE: u32 = 1 << 8;

/// The pre-release part palette's colours as RGB floats (the units `Hud_DrawChildMarker`'s colour
/// array and `Sprite_PrepareRenderQuad` use). Measured from the user's pre-release overview
/// screenshots (2026-12-26): white `(248,248,248)`, pink `(248,152,248)`, green `(176,248,124)`,
/// blue `(130,192,244)`, amber/yellow `(240,184,8)` to `(240,208,64)`.
const PRERELEASE_WHITE: [f32; 3] = [0.97, 0.97, 0.97];
/// Fuel: pre-release sky blue `(128, 189, 245)`.
const PRERELEASE_BLUE: [f32; 3] = [0.50, 0.74, 0.96];
/// Ammo: warm yellow `(250, 230, 51)`.
const PRERELEASE_YELLOW: [f32; 3] = [0.98, 0.90, 0.20];
/// Guns: the amber/orange bars of the pre-release overview `(242, 184, 10)`.
const PRERELEASE_ORANGE: [f32; 3] = [0.95, 0.72, 0.04];
/// Engines: the bright lime blobs of the pre-release overview `(173, 247, 120)`.
const PRERELEASE_GREEN: [f32; 3] = [0.68, 0.97, 0.47];
/// Crew quarters and generators: the pink/magenta square of the pre-release overview
/// `(247, 153, 247)`.
const PRERELEASE_PINK: [f32; 3] = [0.97, 0.60, 0.97];
/// Hull, structural blocks and everything else: a neutral grey that the layer brightness lift still
/// brightens to the pre-release `(140..186)` cool greys (see the lift patch below).
const PRERELEASE_HULL: [f32; 3] = [0.31, 0.32, 0.33];

/// The pre-release base colour for one part's `m_category` word: `(rgb, coloured)`. `coloured`
/// mirrors the game's own rule (coloured parts get `body + 0x944 = 0`, the grey default gets
/// `body + 0x98c = 1.0`). The original three tests keep their precedence (armour, fuel, ammo), and
/// the extra categories follow; bits outside the six additions keep the neutral hull grey.
pub(crate) fn pre_release_part_colour(category: u32) -> ([f32; 3], bool) {
    let rgb = if category & CAT_ARMOR != 0 {
        PRERELEASE_WHITE
    } else if category & CAT_FUEL != 0 {
        PRERELEASE_BLUE
    } else if category & CAT_AMMO != 0 {
        PRERELEASE_YELLOW
    } else if category & CAT_GUN != 0 {
        PRERELEASE_ORANGE
    } else if category & CAT_ENGINE != 0 {
        PRERELEASE_GREEN
    } else if category & CAT_CREW != 0 {
        PRERELEASE_PINK
    } else {
        return (PRERELEASE_HULL, false);
    };
    (rgb, true)
}

/// The brightness lift's channel selection in `DrawBattleShipPanel` (`0x1402fe55f .. 0x1402fe580`):
/// the game takes the **minimum** of R,G,B (XMM4, XMM5, XMM6) into XMM2, then adds
/// `min(2 * layer/40, (1 - min) / 1.5)` grey to all three channels. That lift is what makes the
/// vanilla hull greys lighter on upper layers, but on a saturated colour it raises the low channel
/// most: our green engine `(0.68,0.97,0.47)` plus 0.4 grey became the pale yellow blob of probe 1/2
/// (measured `(240,255,189)`). Replacing that selection with `max` makes the lift vanish for any
/// colour that already has a 1.0 channel (all subsystem colours) while keeping it for the grey hull
/// (where min == max), which is exactly what the pre-release overview shows: saturated subsystem
/// colours and lifted grey hull shades.
pub(crate) const PALETTE_LIFT_SITE: usize = 0x1_402f_e55f;
pub(crate) const PALETTE_LIFT_BLOCK: [u8; 33] = [
    0x0f, 0x2f, 0xec, 0x72, 0x0a, 0x0f, 0x2f, 0xf5, 0x72, 0x05, 0x0f, 0x28, 0xd5, 0xeb, 0x12, 0x0f,
    0x2f, 0xe5, 0x72, 0x0a, 0x0f, 0x2f, 0xf4, 0x72, 0x05, 0x0f, 0x28, 0xd4, 0xeb, 0x03, 0x0f, 0x28,
    0xd6,
];
/// `MOVAPS XMM2,XMM4; MAXSS XMM2,XMM5; MAXSS XMM2,XMM6` + NOPs to the end of the block.
pub(crate) const PALETTE_LIFT_PATCH: [u8; 33] = [
    0x0f, 0x28, 0xd4, 0xf3, 0x0f, 0x5f, 0xd5, 0xf3, 0x0f, 0x5f, 0xd6, 0x90, 0x90, 0x90, 0x90, 0x90,
    0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
    0x90,
];

/// The panel's part-colour callback: `(category = EAX, body = RBX, colour = caller's [RSP+0x38])`.
unsafe extern "C" fn panel_palette(category: u32, body: usize, colour: *mut f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (rgb, coloured) = pre_release_part_colour(category);
        // SAFETY: the caller's stack frame holds the 4-float colour array at this address.
        unsafe {
            for (index, channel) in rgb.iter().enumerate() {
                colour.add(index).write(*channel);
            }
            colour.add(3).write(1.0);
            if body >= 0x1_0000 {
                if coloured {
                    (body as *mut f32).byte_add(0x944).write(0.0);
                } else {
                    (body as *mut f32).byte_add(0x98c).write(1.0);
                }
            }
        }
    }));
}

/// `MOV ECX,EAX; MOV RDX,RBX; LEA R8,[RSP+0xF8]` - forward the category word, the body and a
/// pointer to the caller's colour array (the bridge has pushed 7 registers and 0x88 bytes, so the
/// original `RSP + 0x38` is the bridge's `RSP + 0xF8`).
const MOV_PALETTE_ARGS: [u8; 13] = [
    0x89, 0xc1, 0x48, 0x8b, 0xd3, 0x4c, 0x8d, 0x84, 0x24, 0xf8, 0x00, 0x00, 0x00,
];

/// The trampoline that replaces the colour-selection block at [`PALETTE_SITE`]: it always writes a
/// colour for the part, then jumps straight to the damage/burning code at [`PALETTE_RESUME`].
pub(crate) fn palette_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    trampoline.preserved_call(
        panel_palette as *const (),
        &MOV_PALETTE_ARGS,
        &[],
        patchy::ReturnType::None,
    );
    trampoline.relative_jump(PALETTE_RESUME);
    trampoline
}

/// **Diagnostic only** (`probe_draws`): names the draw that paints the panels' backdrop.
///
/// `Gfx_QuadSetGeometry` (`0x1401720e0`) is the single place a sprite draw's geometry is built -
/// `Gfx_QuadRenderEx` (`0x140172aa0`) calls it, and so does `Hud_DrawQueuedSprite` (`0x1402e0cf0`,
/// the panel's part markers), i.e. every textured quad in the panel path passes through here. The
/// probe therefore sees the panel's backdrop as one call with the artwork's size, which is what the
/// guesses about the noise layer, the target clear and the three composites could not settle.
///
/// The first two instructions (`MOV RAX,RSP` + `MOVSS [RAX+0x20],XMM3`, 8 bytes) are stolen and
/// replayed after the callback, so the shadow-space store lands where the original expects it.
pub(crate) const QUAD_PROBE_SITE: usize = 0x1_4017_20e0;
pub(crate) const QUAD_PROBE_BYTES: [u8; 8] = [0x48, 0x8b, 0xc4, 0xf3, 0x0f, 0x11, 0x58, 0x20];
const QUAD_PROBE_RESUME: usize = 0x1_4017_20e8;
/// `MOVAPS XMM0,XMM1; MOVAPS XMM1,XMM2; MOVAPS XMM2,XMM3` - `Gfx_QuadSetGeometry`'s x/y/rotation
/// arrive in XMM1..XMM3 (the quad is argument 1, in RCX).
const MOVAPS_QUAD_POSITION: [u8; 9] = [0x0f, 0x28, 0xc1, 0x0f, 0x28, 0xca, 0x0f, 0x28, 0xd3];
/// A sprite's own artwork size (`+0x188` width, `+0x18c` height); the quad is scaled from it.
const OFF_SPRITE_ART: usize = 0x188;
/// Only artwork at least this big can be a full-panel plate (a part marker is far smaller).
const PROBE_MIN_ART: f32 = 100.0;
/// Cap on the probe's log lines inside one panel window.
const PROBE_MAX_LINES: i32 = 120;
/// The panel's earliest draws are logged whatever their size, so a plate drawn from a small
/// stretched sprite still shows up; the rest are filtered by [`PROBE_MIN_ART`].
const PROBE_EARLY_LINES: i32 = 25;

static PROBE_LINES: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static PROBE_EARLY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// The first frames of a battle render the panels empty; wait this many blitted frames before
/// logging, so the window catches a real battle instead of the pre-battle screen.
const PROBE_MIN_FRAME: u32 = 90;
/// How many panels get a log window.
const PROBE_WINDOWS: u32 = 2;
static PROBE_WINDOWS_OPENED: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn quad_probe(quad: usize, x: f32, y: f32, rotation: f32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !config::get().probe_draws {
            return;
        }
        if PROBE_LINES.fetch_sub(1, Ordering::Relaxed) <= 0 {
            PROBE_LINES.store(0, Ordering::Relaxed);
            return;
        }
        if quad < 0x1_0000 || !mem::readable(quad + OFF_SPRITE_ART, 0x10) {
            return;
        }
        let width = unsafe { rd::<f32>(quad + OFF_SPRITE_ART) };
        let height = unsafe { rd::<f32>(quad + OFF_SPRITE_ART + 4) };
        if !width.is_finite() || !height.is_finite() {
            return;
        }
        let early = PROBE_EARLY.fetch_sub(1, Ordering::Relaxed) > 0;
        if !early && width.abs() < PROBE_MIN_ART && height.abs() < PROBE_MIN_ART {
            return;
        }
        let blend = unsafe { rd::<u32>(quad + SPRITE_BLEND as usize) };
        log::info!(
            "hf_dynamic_hud: panel quad {quad:#x} at ({x:.1}, {y:.1}) rot {rotation:.2}, art \
             {width:.0}x{height:.0}, blend {blend:#x}"
        );
    }));
}

/// The trampoline that logs large sprite draws and then builds the geometry as the game does.
pub(crate) fn quad_probe_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    // A function entry is 8 mod 16; `preserved_call`'s bridge is written for a mid-function site.
    trampoline.bytes(&SUB_RSP_8);
    trampoline.preserved_call(
        quad_probe as *const (),
        &MOVAPS_QUAD_POSITION,
        &[],
        patchy::ReturnType::None,
    );
    trampoline.bytes(&ADD_RSP_8);
    trampoline.bytes(&QUAD_PROBE_BYTES);
    trampoline.relative_jump(QUAD_PROBE_RESUME);
    trampoline
}

/// The other half of the **diagnostic**: the two one-vertex submissions the panel composites use
/// (`D3DEngine_DrawVertices1` `0x1400834e0` and `D3DEngine_DrawVertices1ToTarget` `0x1400835a0`).
/// They do not go through `Gfx_QuadSetGeometry`, so a plate drawn this way would never show up in
/// the sprite log. Both take their objects in RCX/RDX/R8, which is exactly a callback's first three
/// integer arguments, so the trampolines need no argument setup at all.
///
/// The log is limited to the draws right after a ship panel starts rendering - a few dozen lines per
/// panel instead of one per one-vertex draw in the whole renderer.
pub(crate) const VERTEX_ONE_SITE: usize = 0x1_4008_34e0;
pub(crate) const VERTEX_ONE_BYTES: [u8; 10] = [
    0x48, 0x89, 0x5c, 0x24, 0x10, // MOV [RSP+0x10],RBX
    0x48, 0x89, 0x6c, 0x24, 0x20, // MOV [RSP+0x20],RBP
];
const VERTEX_ONE_RESUME: usize = 0x1_4008_34ea;
pub(crate) const VERTEX_TARGET_SITE: usize = 0x1_4008_35a0;
pub(crate) const VERTEX_TARGET_BYTES: [u8; 6] = [
    0x48, 0x89, 0x5c, 0x24, 0x18, // MOV [RSP+0x18],RBX
    0x55, // PUSH RBP
];
const VERTEX_TARGET_RESUME: usize = 0x1_4008_35a6;

/// Draws logged per ship-panel render, and how many panels get a window at all.
const PANEL_WINDOW_LINES: i32 = 8;

static PANEL_WINDOW: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Opens (or refreshes) the per-panel draw log window: one marker line, then the sprite draws and
/// the one-vertex draws that follow it, for the first few panels of a battle that has really started.
pub(crate) fn open_panel_window(surface: usize) {
    if !config::get().probe_draws {
        return;
    }
    if FRAME.load(Ordering::Relaxed) < PROBE_MIN_FRAME {
        return;
    }
    if PROBE_WINDOWS_OPENED.fetch_add(1, Ordering::Relaxed) >= PROBE_WINDOWS {
        return;
    }
    PANEL_WINDOW.store(PANEL_WINDOW_LINES, Ordering::Relaxed);
    PROBE_LINES.store(PROBE_MAX_LINES, Ordering::Relaxed);
    PROBE_EARLY.store(PROBE_EARLY_LINES, Ordering::Relaxed);
    log::info!(
        "hf_dynamic_hud: ship panel render at {surface:#x}, frame {} - logging the draws that \
         follow",
        FRAME.load(Ordering::Relaxed)
    );
}

/// Logs one entry of the panel window; returns false once the window is closed.
fn panel_window_log(label: &str, first: usize, second: usize, third: usize) -> bool {
    if !config::get().probe_draws {
        return false;
    }
    if PANEL_WINDOW.fetch_sub(1, Ordering::Relaxed) <= 0 {
        PANEL_WINDOW.store(0, Ordering::Relaxed);
        return false;
    }
    log::info!("hf_dynamic_hud: panel draw: {label} {first:#x}, {second:#x}, {third:#x}");
    true
}

unsafe extern "C" fn vertex_one_probe(engine: usize, object: usize, source: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        panel_window_log("DrawVertices1(engine, shader, src)", engine, object, source);
    }));
}

unsafe extern "C" fn vertex_target_probe(engine: usize, source: usize, state: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        panel_window_log(
            "DrawVertices1ToTarget(engine, src, state)",
            engine,
            source,
            state,
        );
    }));
}

pub(crate) fn vertex_one_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    trampoline.bytes(&SUB_RSP_8);
    trampoline.preserved_call(
        vertex_one_probe as *const (),
        &[],
        &[],
        patchy::ReturnType::None,
    );
    trampoline.bytes(&ADD_RSP_8);
    trampoline.bytes(&VERTEX_ONE_BYTES);
    trampoline.relative_jump(VERTEX_ONE_RESUME);
    trampoline
}

pub(crate) fn vertex_target_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    trampoline.bytes(&SUB_RSP_8);
    trampoline.preserved_call(
        vertex_target_probe as *const (),
        &[],
        &[],
        patchy::ReturnType::None,
    );
    trampoline.bytes(&ADD_RSP_8);
    trampoline.bytes(&VERTEX_TARGET_BYTES);
    trampoline.relative_jump(VERTEX_TARGET_RESUME);
    trampoline
}

/// Creature fields (1.163, `hf_notes` physics findings and the Ghidra `Creature` type).
/// The two engine-force sums: bank 1 (`0x66` commands) and bank 2 (`0x67`), added per firing
/// engine by `Engine_ApplyThrustForce`.
pub(crate) const OFF_BANK_ONE_FORCE: usize = 0x17fc;
pub(crate) const OFF_BANK_TWO_FORCE: usize = 0x1800;
pub(crate) const OFF_THRUST_LEFT: usize = 0x1664;
pub(crate) const OFF_THRUST_RIGHT: usize = 0x1668;
pub(crate) const OFF_THRUSTERS: usize = 0x1390;
pub(crate) const OFF_HULL_Y: usize = 0x1844;
pub(crate) const OFF_FUEL_TOTAL: usize = 0x1638;
pub(crate) const OFF_FUEL_INIT: usize = 0x1994;
/// The player creature's target: `DrawBattleShipPanel`'s mode 3 follows `*[player_ship + 0xb00]`
/// (Ghidra `field14_0xaf8.node`, verified at `0x1402fe0b6`), so the enemy panel shows exactly the
/// ship this pointer names.
pub(crate) const OFF_TARGET_CREATURE: usize = 0xb00;
/// `m_tele_fss_total` and `m_tele_fss_capacity` - floats both: `Creature_AccumulatePartStats` adds
/// them with `ADDSS` and the panel reads the capacity with `MOVSS`.
pub(crate) const OFF_FSS_TOTAL: usize = 0x16a8;
pub(crate) const OFF_FSS_CAPACITY: usize = 0x16ac;
pub(crate) const LINK_STRIDE: usize = 0x18;
/// A part's temperature (`Body_ThermalStep`'s `T`).
pub(crate) const OFF_PART_TEMPERATURE: usize = 0x2ec;
/// A part's `Stats` index and the two `Stats` fields the thrust dials need.
pub(crate) const OFF_STATS_INDEX: usize = 0x188;

/// Level vertical bounds (`LVL_HIGH.y` is the bottom, `LVL_LOW.y` the top; the world y axis is
/// down).
const LEVEL_HIGH_Y: usize = 0x1_403c_2bc4;
const LEVEL_LOW_Y: usize = 0x1_403c_2bcc;

/// `Sprite_LoadByNameAndSetFields(name, blend, colour)`; the dashboards overwrite the blend on every
/// draw, so the value here only matters until the first one.
type SpriteLoadFn = unsafe extern "win64" fn(*const c_char, i32, u32) -> usize;
type RenderExFn = unsafe extern "win64" fn(usize, f32, f32, f32, f32, f32);
type SetColorFn = unsafe extern "win64" fn(usize, u32, i32);
type SetZFn = unsafe extern "win64" fn(usize, f32, i32);
type LayerZFn = unsafe extern "win64" fn(i32) -> f32;
type GetProfileFn = unsafe extern "win64" fn() -> usize;
type PlayerCreatureFn = unsafe extern "win64" fn(usize, u32) -> usize;
type GetStatsFn = unsafe extern "win64" fn(i32) -> usize;

pub(crate) unsafe fn rd<T: Copy>(address: usize) -> T {
    (address as *const T).read_unaligned()
}

pub(crate) fn trampoline(dashboard: config::Dashboard, xray_bloom: bool) -> Trampoline {
    let mut trampoline = Trampoline::new();
    // The preserved call keeps RCX (the panel sprite) and XMM1/XMM2 (its position) intact, while
    // the argument setup hands the callback the panel's top-left (two floats) and its sprite.
    trampoline.preserved_call(
        remember_overlay as *const (),
        &MOVAPS_PANEL_POSITION_AND_SPRITE,
        &[],
        patchy::ReturnType::None,
    );
    // The small frame wraps the stock panel in place, so its blit must still happen; the large one
    // draws both panels itself, and `vanilla` is never hooked. With `xray_bloom` the small dashboard
    // also composites the panel itself (over the bloom halo), so its stock blit is skipped too.
    let owns_panel = dashboard == config::Dashboard::Large
        || (dashboard == config::Dashboard::Small && xray_bloom);
    if !owns_panel {
        trampoline.absolute_call(PANEL_BLIT as *const ());
    }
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

/// The trampoline for the target panel blit, installed only by the `large` dashboard: record the
/// sprite (the dashboard draws it inside its own screen) and skip the stock blit.
pub(crate) fn target_trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    // RCX already holds the sprite, which is the callback's only argument.
    trampoline.preserved_call(
        remember_target as *const (),
        &[],
        &[],
        patchy::ReturnType::None,
    );
    trampoline.relative_jump(TARGET_CALL_RESUME);
    trampoline
}

/// `MOVAPS XMM0,XMM1; MOVAPS XMM1,XMM2; MOV R8,RCX` - the panel position becomes the callback's
/// two floats and the panel sprite its third argument.
const MOVAPS_PANEL_POSITION_AND_SPRITE: [u8; 9] =
    [0x0f, 0x28, 0xc1, 0x0f, 0x28, 0xca, 0x49, 0x89, 0xc8];

static PENDING: AtomicBool = AtomicBool::new(false);
static PANEL_X: AtomicU32 = AtomicU32::new(0);
static PANEL_Y: AtomicU32 = AtomicU32::new(0);
static PANEL_SPRITE: AtomicUsize = AtomicUsize::new(0);
static TARGET_SPRITE: AtomicUsize = AtomicUsize::new(0);
/// The frame on which the game last blitted the target panel. The target blit only happens while
/// the battle has a target, so a stale sprite must stop being drawn the moment it stops - otherwise
/// the last target stays in the dashboard's window after it dies.
static FRAME: AtomicU32 = AtomicU32::new(0);
static TARGET_FRAME: AtomicU32 = AtomicU32::new(0);
/// How many frames a recorded target sprite stays valid (the dashboard draws it one frame late).
const TARGET_LIFETIME: u32 = 2;

unsafe extern "C" fn remember_overlay(panel_x: f32, panel_y: f32, panel_sprite: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        unsafe {
            if rd::<u8>(ARCADE_FLAG) != 0 {
                return;
            }
        }
        if panel_x.is_finite() && panel_y.is_finite() {
            PANEL_X.store(panel_x.to_bits(), Ordering::Relaxed);
            PANEL_Y.store(panel_y.to_bits(), Ordering::Relaxed);
            PANEL_SPRITE.store(panel_sprite, Ordering::Relaxed);
            FRAME.fetch_add(1, Ordering::Relaxed);
            PENDING.store(true, Ordering::Relaxed);
        }
    }));
}

/// Records the target panel's sprite for the `large` dashboard, which draws it inside its own screen
/// instead of the bottom-right corner.
unsafe extern "C" fn remember_target(target_sprite: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        unsafe {
            if rd::<u8>(ARCADE_FLAG) != 0 {
                return;
            }
        }
        if target_sprite >= 0x1_0000 {
            TARGET_SPRITE.store(target_sprite, Ordering::Relaxed);
            TARGET_FRAME.store(FRAME.load(Ordering::Relaxed), Ordering::Relaxed);
        }
    }));
}

/// The target panel's sprite if the game drew it recently, else zero.
fn live_target_sprite() -> usize {
    let frame = FRAME.load(Ordering::Relaxed);
    let seen = TARGET_FRAME.load(Ordering::Relaxed);
    if frame.wrapping_sub(seen) > TARGET_LIFETIME {
        return 0;
    }
    TARGET_SPRITE.load(Ordering::Relaxed)
}

pub(crate) unsafe extern "C" fn draw_overlay() {
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if !PENDING.swap(false, Ordering::Relaxed) {
            return;
        }
        let panel_x = f32::from_bits(PANEL_X.load(Ordering::Relaxed));
        let panel_y = f32::from_bits(PANEL_Y.load(Ordering::Relaxed));
        let panel_sprite = PANEL_SPRITE.load(Ordering::Relaxed);
        match config::get().dashboard {
            config::Dashboard::Vanilla => {}
            config::Dashboard::Small => avion::draw(panel_x, panel_y, panel_sprite),
            config::Dashboard::Large => {
                example2::draw(panel_x, panel_y, panel_sprite, live_target_sprite())
            }
        }
    }));
}

static SHADER_PROBLEM_REPORTED: AtomicBool = AtomicBool::new(false);
/// The engine whose depth-state selector our draws keep in the overlay (depth-test-off) state,
/// set between `begin` and `finish`.
static DRAW_ENGINE: AtomicUsize = AtomicUsize::new(0);
static QUAD_LOGGED: AtomicBool = AtomicBool::new(false);

/// The blend descriptor the engine has bound right now: (`+0x78` = the last flags it applied,
/// `+0x8c` = the `DestBlend` of the descriptor). `DestBlend` 6 is alpha blending, 2 is additive.
pub(crate) fn bound_blend() -> Option<(u32, u32)> {
    let engine = DRAW_ENGINE.load(Ordering::Relaxed);
    if engine < 0x1_0000 || !mem::readable(engine + 0x78, 0x18) {
        return None;
    }
    Some((unsafe { rd::<u32>(engine + 0x78) }, unsafe {
        rd::<u32>(engine + 0x8c)
    }))
}

/// Logs the blend descriptor the last submitted quad left behind, once. `DestBlend` (`+0x8c`) is
/// `6` (`INV_SRC_ALPHA`, alpha blending) after `0x02` and `2` (`ONE`, additive) after `0x00`.
///
/// # Safety
///
/// Game thread, between `DefaultShader::begin` and `finish`.
pub(crate) unsafe fn log_blend_state() {
    if QUAD_LOGGED.swap(true, Ordering::Relaxed) {
        return;
    }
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

/// The engine's current effect, swapped to `ShaderDefault` for a dashboard batch.
pub(crate) struct DefaultShader {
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
    pub(crate) unsafe fn begin() -> Option<Self> {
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
    pub(crate) unsafe fn finish(&mut self) {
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

/// The sprite's hotspot, i.e. the point `Gfx_QuadRenderEx` places at the given coordinates.
///
/// # Safety
///
/// `sprite` must be a live media sprite.
pub(crate) unsafe fn sprite_hotspot(sprite: usize) -> (f32, f32) {
    (unsafe { rd::<f32>(sprite + SPRITE_HOTSPOT) }, unsafe {
        rd::<f32>(sprite + SPRITE_HOTSPOT + 4)
    })
}

pub(crate) unsafe fn render(sprite: usize, x: f32, y: f32, rotation: f32) {
    unsafe { render_scaled(sprite, x, y, rotation, 1.0) };
}

pub(crate) unsafe fn render_scaled(sprite: usize, x: f32, y: f32, rotation: f32, scale: f32) {
    unsafe { render_scaled_colored(sprite, x, y, rotation, scale, WHITE) };
}

pub(crate) unsafe fn render_scaled_colored(
    sprite: usize,
    x: f32,
    y: f32,
    rotation: f32,
    scale: f32,
    colour: u32,
) {
    unsafe { render_scaled_colored_blend(sprite, x, y, rotation, scale, colour, BLEND_OPAQUE) };
}

pub(crate) unsafe fn render_scaled_colored_blend(
    sprite: usize,
    x: f32,
    y: f32,
    rotation: f32,
    scale: f32,
    colour: u32,
    blend: u32,
) {
    // The panel blit's own setup (the HUD layer's Z) plus our own blend byte - never the stock
    // panel's `0x10`, whose bit 4 arms the screen-blend latch (see `BLEND_OPAQUE`).
    let layer_z: LayerZFn = unsafe { std::mem::transmute(LAYER_Z) };
    let set_z: SetZFn = unsafe { std::mem::transmute(SET_Z) };
    unsafe { set_z(sprite, layer_z(HUD_LAYER), -1) };
    unsafe {
        (sprite as *mut u32)
            .byte_add(SPRITE_BLEND)
            .write_unaligned(blend)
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
    // All corners: the shared media sprite may have been recoloured by another user.
    unsafe { set_color(sprite, colour, -1) };
    let render_ex: RenderExFn = unsafe { std::mem::transmute(RENDER_EX) };
    // scaleY 0 means "same as scaleX".
    unsafe { render_ex(sprite, x, y, rotation, scale, 0.0) };
}

/// The weights of one axis of the 5 x 5 binomial blur the bloom halo is made of: a Gaussian-like
/// kernel with variance one sample spacing (so the spacing is the blur's standard deviation).
const BLOOM_AXIS_WEIGHTS: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];

/// The two blur scales of the bloom halo, as `(share, standard deviation)` pairs: `share` is the
/// fraction of `xray_bloom_strength` that goes to that scale, and the deviation is a multiple of
/// `xray_bloom_radius`. A tight core under a wide halo reads as a glow rather than a flat smear.
const BLOOM_SCALES: [(f32, f32); 2] = [(0.45, 0.5), (0.55, 1.0)];

/// The bloom halo's taps for one panel, in panel pixels (the 350 x 300 schematic space): `(dx, dy,
/// additive weight)` for a panel image of unit brightness.
///
/// This is a blurred copy of the panel image: a 5 x 5 binomial blur at two scales, each tap added
/// with its share of `strength`. The weights of each scale sum to its share, so all the weights
/// together sum to `strength` - `1.0` adds a blurred copy of equal energy, exactly what the game's
/// own bloom chain does to the world (its `ps_final` sums the frame and four blurred downscales of
/// it). Empty for a strength or radius that is not above zero, which is the off switch.
pub(crate) fn bloom_kernel(strength: f32, radius: f32) -> Vec<(f32, f32, f32)> {
    if !strength.is_finite() || !radius.is_finite() || !(strength > 0.0) || !(radius > 0.0) {
        return Vec::new();
    }
    let mut taps = Vec::with_capacity(BLOOM_AXIS_WEIGHTS.len() * BLOOM_AXIS_WEIGHTS.len() * 2);
    for (share, deviation) in BLOOM_SCALES {
        let spacing = radius * deviation;
        for (row, weight_y) in BLOOM_AXIS_WEIGHTS.iter().enumerate() {
            for (column, weight_x) in BLOOM_AXIS_WEIGHTS.iter().enumerate() {
                let weight = share * strength * weight_x * weight_y;
                let dx = (column as f32 - 2.0) * spacing;
                let dy = (row as f32 - 2.0) * spacing;
                taps.push((dx, dy, weight));
            }
        }
    }
    taps
}

/// The opaque ARGB colour that scales a white sprite by `fraction` (`None` when it rounds to zero),
/// for the bloom taps: `ps_modulate` multiplies the texture by this colour, and the additive blend
/// then adds `texture * fraction * alpha`.
pub(crate) fn grey_colour(fraction: f32) -> Option<u32> {
    if !fraction.is_finite() || !(fraction > 0.0) {
        return None;
    }
    let level = (fraction.clamp(0.0, 1.0) * 255.0).round() as u32;
    if level == 0 {
        return None;
    }
    Some(0xff00_0000 | (level << 16) | (level << 8) | level)
}

/// Draws the pre-release-style bloom halo of one ship-panel sprite, additively over whatever is
/// already on the target. `x`/`y` are the position of the sprite's hotspot - the same position the
/// crisp panel is drawn at - and `scale` is the panel's draw scale, so the blur radius stays in
/// panel pixels at any window size.
///
/// Must run in an additive `DefaultShader` pass, never mixed with opaque draws: the blend state at
/// the flush decides the whole batch (see `BLEND_OPAQUE`).
///
/// # Safety
///
/// Game thread, between `DefaultShader::begin` and `finish`, `sprite` a live panel sprite.
pub(crate) unsafe fn bloom_panel(
    sprite: usize,
    x: f32,
    y: f32,
    scale: f32,
    strength: f32,
    radius: f32,
) {
    if sprite < 0x1_0000 || !scale.is_finite() || !(scale > 0.0) {
        return;
    }
    for (dx, dy, mut weight) in bloom_kernel(strength, radius) {
        // A tap brighter than white is drawn as several additive copies instead of being clamped,
        // so any strength in the config means the same thing.
        while weight > 0.0 {
            let piece = weight.min(1.0);
            if let Some(colour) = grey_colour(piece) {
                unsafe {
                    render_scaled_colored_blend(
                        sprite,
                        x + dx * scale,
                        y + dy * scale,
                        0.0,
                        scale,
                        colour,
                        BLEND_ADDITIVE,
                    )
                };
            }
            weight -= piece;
        }
    }
}

/// The HGE object pointer global (deref once): `hge = *(0x143a119e0)`.
const HGE_OBJECT: usize = 0x1_43a1_19e0;
/// The application clock, in seconds, at `HGE + 0xd68` (an `f32`; pausing freezes it).
const HGE_CLOCK: usize = 0xd68;

/// `Color_SetPulsingAlpha` (`0x14021c720`): the game's own blinker colour. It returns
/// `(alpha << 24) | rgb`, where the alpha is `Math_OscillateSin(rate, 0, 1, 0)` rounded to 0 or 1 -
/// the on/off cycle the missile-warning blinker and the battle HUD's own lamps use.
const COLOR_PULSING_ALPHA: usize = 0x1_4021_c720;

type PulsingAlphaFn = unsafe extern "win64" fn(u32, f32) -> u32;

/// A blinker's colour for this frame: `None` means the vanilla cycle has it switched off.
///
/// `rgb` is the configured lamp colour (its own alpha is ignored); `rate` is the oscillator's
/// angular rate in radians per second. A rate that is not above 0 keeps the lamp steadily lit
/// rather than silently dark. The game helper runs on wall-clock time like every vanilla blinker,
/// which is exactly the effect being reused.
pub(crate) fn blink_colour(rgb: u32, rate: f32) -> Option<u32> {
    if !(rate > 0.0) || !rate.is_finite() {
        return Some(rgb);
    }
    let pulsing: PulsingAlphaFn = unsafe { std::mem::transmute(COLOR_PULSING_ALPHA) };
    let colour = unsafe { pulsing(rgb & 0x00ff_ffff, rate) };
    is_lit(colour).then_some(rgb)
}

/// True while the blinking half of the oscillator is on.
fn is_lit(argb: u32) -> bool {
    argb >> 24 != 0
}

/// The application clock, or `NaN` before the HGE object exists.
///
/// Every gameplay timer in this mod uses it: the needle smoothing and the reload display must stop
/// with a paused game rather than glide on wall-clock time.
pub(crate) fn game_clock() -> f32 {
    if !mem::readable(HGE_OBJECT, 8) {
        return f32::NAN;
    }
    // SAFETY: the pointer slot is readable; the object pointer is checked before the field read.
    let hge = unsafe { rd::<usize>(HGE_OBJECT) };
    if hge >= 0x1_0000 && mem::readable(hge + HGE_CLOCK, 4) {
        // SAFETY: the HGE object and the field were just proved readable.
        unsafe { rd::<f32>(hge + HGE_CLOCK) }
    } else {
        f32::NAN
    }
}

/// Needle slots: the four ship dials, then the four gun gauges.
pub(crate) const NEEDLE_DIALS: usize = 0;
pub(crate) const NEEDLE_GUNS: usize = 4;
const NEEDLES: usize = 8;

/// One smooth value per needle, so a gauge glides to its target instead of snapping.
struct Needles {
    values: [f32; NEEDLES],
    primed: bool,
    /// The clock reading of the frame being drawn.
    clock: f32,
    /// Seconds since the previous frame, or infinite when the value must snap (first frame, a new
    /// battle, a clock that went backwards).
    dt: f32,
    ship: usize,
}

static NEEDLES_STATE: Mutex<Needles> = Mutex::new(Needles {
    values: [0.0; NEEDLES],
    primed: false,
    clock: f32::NAN,
    dt: f32::INFINITY,
    ship: 0,
});

fn needles() -> std::sync::MutexGuard<'static, Needles> {
    // A dashboard must not die because a panic poisoned the lock.
    NEEDLES_STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts a frame's smoothing: one clock reading and one `dt` for every needle, the same for all of
/// them so the first gauge of the frame cannot eat the whole step.
///
/// A new battle (a different player creature), a clock that went backwards or an unreadable clock
/// all snap every needle to its target on the next [`needle`] call, which is what stops a needle
/// from the previous battle gliding into place.
///
/// # Safety
///
/// Game thread, inside the battle renderer.
pub(crate) unsafe fn needles_begin_frame() {
    let clock = game_clock();
    let ship = unsafe { player_ship() };
    let mut state = needles();
    let gap = clock - state.clock;
    let reset = !state.primed
        || ship != state.ship
        || !clock.is_finite()
        || !(clock >= state.clock)
        || state.clock.is_nan()
        // A gap this long is not a frame: it is the pre-combat screen or the map between battles.
        || gap > 30.0;
    state.dt = if reset { f32::INFINITY } else { gap };
    state.clock = clock;
    state.ship = ship;
    state.primed = clock.is_finite();
}

/// True on a frame that snapped every needle - the first one of a battle, as far as the dashboards
/// can tell (a new player creature, a clock that restarted, or a gap too long to be a frame). The
/// gun gauges use it to forget the previous battle's ammo capacities.
pub(crate) fn needles_snapped() -> bool {
    !needles().dt.is_finite()
}

/// The smoothed value of one needle slot, advanced towards `target` for this frame.
///
/// With `needle_smoothing_seconds` `tau > 0` the value moves by `(target - value) * (1 - exp(-dt /
/// tau))`; `tau <= 0`, a non-finite `tau` or a snapping frame jump straight to the target.
pub(crate) fn needle(index: usize, target: f32) -> f32 {
    let target = if target.is_finite() { target } else { 0.0 };
    let tau = config::get().needle_smoothing_seconds;
    let mut state = needles();
    let dt = state.dt;
    let Some(value) = state.values.get_mut(index) else {
        return target;
    };
    *value = smoothing_step(*value, target, dt, tau);
    *value
}

/// One smoothing step: `value + (target - value) * (1 - exp(-dt / tau))`.
///
/// `tau` is the time constant, so a step is 63 % done after `tau`, 86 % after `2 tau` and 95 % after
/// `3 tau`, and the same after the same elapsed time at any frame rate. An infinite `dt` (the snap
/// frames), a `tau` of zero or less, or a non-finite `tau` all jump straight to the target.
pub(crate) fn smoothing_step(value: f32, target: f32, dt: f32, tau: f32) -> f32 {
    if !dt.is_finite() || !(tau > 0.0) || !tau.is_finite() {
        return target;
    }
    let value = if value.is_finite() { value } else { target };
    value + (target - value) * (1.0 - (-dt / tau).exp())
}

/// Draws one needle: its animation name, position, rotation in radians and art scale.
///
/// # Safety
///
/// Game thread, between `DefaultShader::begin` and `finish`.
pub(crate) unsafe fn draw_needle(name: &str, x: f32, y: f32, rotation: f32, scale: f32) {
    let Some(sprite) = (unsafe { sprite(name) }) else {
        return;
    };
    unsafe { render_scaled_colored(sprite, x, y, rotation, scale, WHITE) };
}

/// Draws one configured gauge needle, `dial` pixels from the frame's top-left, for a 0..1 value.
///
/// # Safety
///
/// Game thread, between `DefaultShader::begin` and `finish`.
pub(crate) unsafe fn draw_dial(
    dial: &crate::layout::Dial,
    art_offset: f32,
    frame_x: f32,
    frame_y: f32,
    value: f32,
) {
    if !dial.draw {
        return;
    }
    let Some(sprite) = (unsafe { sprite(&dial.sprite) }) else {
        return;
    };
    unsafe {
        render_scaled_colored(
            sprite,
            frame_x + dial.x,
            frame_y + dial.y,
            dial.rotation(art_offset, value),
            dial.scale,
            WHITE,
        )
    };
}

/// The frames that have a separate English build, keyed by the name a layout asks for.
///
/// Vanilla uses the same `_eng` suffix for its own localised media (`desk_back_eng`,
/// `title_continue_eng`), so the English dashboard follows it. Only the frames carry text; the
/// needles and lamps do not.
const ENGLISH_ART: [(&str, &str); 2] = [
    ("avion_main", "avion_main_eng"),
    ("avion_large", "avion_large_eng"),
];

/// The English name for `name`, if that frame is localised.
fn english_art(name: &str) -> Option<&'static str> {
    ENGLISH_ART
        .iter()
        .find(|(base, _)| *base == name)
        .map(|(_, english)| *english)
}

/// Loads one animation by name without logging; `None` when the media ships no such name.
///
/// # Safety
///
/// Game thread, inside the battle renderer; the media tables must be loaded.
unsafe fn load_named(name: &str) -> Option<usize> {
    let load: SpriteLoadFn = unsafe { std::mem::transmute(SPRITE_LOAD) };
    let mut terminated = Vec::with_capacity(name.len() + 1);
    terminated.extend_from_slice(name.as_bytes());
    terminated.push(0);
    let sprite = unsafe { load(terminated.as_ptr() as *const c_char, 0, WHITE) };
    if sprite == 0 {
        None
    } else {
        Some(sprite)
    }
}

/// The sprite names the layout asks for, resolved on first use - a custom layout may name any
/// animation the game ships. A name that does not exist stays `None`, so a broken gauge says so
/// once instead of every frame.
static SPRITE_CACHE: Mutex<Vec<(String, Option<usize>)>> = Mutex::new(Vec::new());

/// Resolves one animation name (`avion_arrow_04`, `fire`, ...) to its live media sprite.
///
/// On an English install the localised frames are tried first (`ENGLISH_ART`), so a layout only has
/// to name the artwork once; a missing English frame falls back to that same name.
///
/// # Safety
///
/// Game thread, inside the battle renderer.
pub(crate) unsafe fn sprite(name: &str) -> Option<usize> {
    // A lock here can only be poisoned by a panic inside this function, and a dashboard must not
    // die because of one.
    let mut cache = SPRITE_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, sprite)) = cache.iter().find(|(known, _)| known == name) {
        return *sprite;
    }

    let mut found = None;
    if crate::lang::english() {
        if let Some(english) = english_art(name) {
            found = unsafe { load_named(english) };
            if found.is_none() {
                log::info!("hf_dynamic_hud: no '{english}' art; drawing '{name}' instead");
            }
        }
    }
    let sprite = match found {
        Some(sprite) => Some(sprite),
        None => unsafe { load_named(name) },
    };
    if sprite.is_none() {
        log::warn!("hf_dynamic_hud: sprite '{name}' not found; that gauge is not drawn");
    }

    cache.push((String::from(name), sprite));
    sprite
}

/// The artwork's own width and height, i.e. how large the animation is at scale 1.
///
/// # Safety
///
/// `sprite` must be a live media sprite.
pub(crate) unsafe fn sprite_size(sprite: usize) -> (f32, f32) {
    (unsafe { rd::<f32>(sprite + SPRITE_EXTENTS) }, unsafe {
        rd::<f32>(sprite + SPRITE_EXTENTS + 4)
    })
}

/// The player's ship, or 0 when the profile has none.
///
/// # Safety
///
/// Game thread; the profile and the creature list are live only inside a battle.
pub(crate) unsafe fn player_ship() -> usize {
    let profile: GetProfileFn = unsafe { std::mem::transmute(GET_PROFILE) };
    let player_creature: PlayerCreatureFn = unsafe { std::mem::transmute(PLAYER_CREATURE) };
    let profile = unsafe { profile() };
    if profile < 0x1_0000 {
        return 0;
    }
    unsafe { player_creature(profile, 0) }
}

/// The part pointers of the creature's `thrusters` vector (the stat pass fills it with parts whose
/// `m_mdl_thrust != 0`, i.e. engines). Returns how many of `out` were filled.
///
/// # Safety
///
/// `ship` must be a live creature (checked by the caller).
pub(crate) unsafe fn thruster_parts(ship: usize, out: &mut [usize]) -> usize {
    let begin = unsafe { rd::<usize>(ship + OFF_THRUSTERS) };
    let end = unsafe { rd::<usize>(ship + OFF_THRUSTERS + 8) };
    if begin < 0x1_0000 || end <= begin {
        return 0;
    }
    let count = (end - begin) / LINK_STRIDE;
    let mut written = 0;
    for index in 0..count.min(out.len()) {
        let record = begin + index * LINK_STRIDE;
        if !mem::readable(record, LINK_STRIDE) {
            continue;
        }
        // The Link record's node (the part body) is at +8.
        let part = unsafe { rd::<usize>(record + 8) };
        if part >= 0x1_0000 && mem::readable(part, 8) {
            out[written] = part;
            written += 1;
        }
    }
    written
}

/// One float field of the part's Stats record (`GetStats` `0x140281e00`), or `None` when the part,
/// its stats index or the field does not resolve.
///
/// # Safety
///
/// `part` must be a live part body.
pub(crate) unsafe fn part_stat(part: usize, offset: usize) -> Option<f32> {
    unsafe { part_stat_record(part, offset) }.map(|address| unsafe { rd::<f32>(address) })
}

/// One integer field (the magazine size) of the part's Stats record.
///
/// # Safety
///
/// `part` must be a live part body.
pub(crate) unsafe fn part_stat_int(part: usize, offset: usize) -> Option<i32> {
    unsafe { part_stat_record(part, offset) }.map(|address| unsafe { rd::<i32>(address) })
}

/// The address of one readable Stats field, or `None` when the part, its stats index or the field
/// does not resolve. Every Stats read goes through here so the guard exists once.
///
/// # Safety
///
/// `part` must be a live part body.
unsafe fn part_stat_record(part: usize, offset: usize) -> Option<usize> {
    if part < 0x1_0000 || !mem::readable(part + OFF_STATS_INDEX, 4) {
        return None;
    }
    let get_stats: GetStatsFn = unsafe { std::mem::transmute(GET_STATS) };
    let stats = unsafe { get_stats(rd::<i32>(part + OFF_STATS_INDEX)) };
    if stats < 0x1_0000 || !mem::readable(stats + offset, 4) {
        return None;
    }
    Some(stats + offset)
}

/// The mean and the hottest engine temperature, walked from the creature's `thrusters` vector.
///
/// The creature's `+0x1824` accumulator cannot be used: `Creature_AccumulatePartStats` adds to it
/// only for parts whose `m_mdl_thrust == 0`, so it sums non-engines and never moves a dial.
///
/// # Safety
///
/// `ship` must be a live creature (checked by the caller).
pub(crate) unsafe fn engine_temperatures(ship: usize) -> (f32, f32) {
    let mut parts = [0usize; MAX_ENGINES];
    let count = unsafe { thruster_parts(ship, &mut parts) };
    let mut sum = 0.0f32;
    let mut engines = 0usize;
    let mut hottest = 0.0f32;
    for &part in &parts[..count] {
        if !mem::readable(part + OFF_PART_TEMPERATURE, 4) {
            continue;
        }
        let temperature = unsafe { rd::<f32>(part + OFF_PART_TEMPERATURE) };
        if temperature.is_finite() {
            sum += temperature;
            engines += 1;
            if temperature > hottest {
                hottest = temperature;
            }
        }
    }
    (sum / engines.max(1) as f32, hottest)
}

/// 64 engines is far past any flown design; a longer vector is truncated (and logged by the
/// dashboards that care).
pub(crate) const MAX_ENGINES: usize = 64;

/// The four live numbers both dashboards read, already turned into dial fractions.
pub(crate) struct ShipValues {
    /// Current thrust over the afterburner maximum (the R-150 / РАСХОД dial).
    pub(crate) thrust: f32,
    /// Hull altitude across the level's vertical bounds.
    pub(crate) altitude: f32,
    /// Mean engine temperature over `engine_temp_max`.
    pub(crate) temperature: f32,
    /// The hottest engine's temperature, raw.
    pub(crate) hottest: f32,
    /// `m_tele_fuel_total / m_init_fuel`.
    pub(crate) fuel: f32,
    /// The target creature the enemy panel shows, or 0 when the battle has no target.
    pub(crate) target: usize,
    /// The target's `m_tele_fuel_total / m_init_fuel` - exactly what its FUEL text printed.
    pub(crate) enemy_fuel: f32,
    /// The target's `m_tele_fss_total / m_tele_fss_capacity` (FSS charges left).
    pub(crate) enemy_fss: f32,
}

impl Default for ShipValues {
    fn default() -> Self {
        Self {
            thrust: 0.0,
            altitude: 0.0,
            temperature: 0.0,
            hottest: 0.0,
            fuel: 0.0,
            target: 0,
            enemy_fuel: 0.0,
            enemy_fss: 0.0,
        }
    }
}

/// The player creature's target (the ship `DrawBattleShipPanel` mode 3 draws), or 0.
///
/// # Safety
///
/// `ship` is the live player creature (or 0).
pub(crate) unsafe fn target_ship(ship: usize) -> usize {
    if ship < 0x1_0000 || !mem::readable(ship + OFF_TARGET_CREATURE, 8) {
        return 0;
    }
    let target = unsafe { rd::<usize>(ship + OFF_TARGET_CREATURE) };
    if target >= 0x1_0000 && mem::readable(target + OFF_FSS_CAPACITY, 4) {
        target
    } else {
        0
    }
}

/// A creature's fuel as `total / initial`, the fraction its panel text prints.
///
/// # Safety
///
/// `ship` must be a live creature (or 0, which reads 0).
pub(crate) unsafe fn ship_fuel(ship: usize) -> f32 {
    if ship < 0x1_0000
        || !mem::readable(ship + OFF_FUEL_TOTAL, 8)
        || !mem::readable(ship + OFF_FUEL_INIT, 4)
    {
        return 0.0;
    }
    let total = unsafe { rd::<f64>(ship + OFF_FUEL_TOTAL) };
    let initial = unsafe { rd::<f32>(ship + OFF_FUEL_INIT) } as f64;
    fraction_64(total, initial)
}

/// A creature's FSS charges as `m_tele_fss_total / m_tele_fss_capacity`.
///
/// # Safety
///
/// `ship` must be a live creature (or 0, which reads 0).
pub(crate) unsafe fn ship_fss(ship: usize) -> f32 {
    if ship < 0x1_0000 || !mem::readable(ship + OFF_FSS_TOTAL, 8) {
        return 0.0;
    }
    let total = unsafe { rd::<f32>(ship + OFF_FSS_TOTAL) };
    let capacity = unsafe { rd::<f32>(ship + OFF_FSS_CAPACITY) };
    fraction(total, capacity)
}

/// # Safety
///
/// Game thread, inside the battle renderer.
pub(crate) unsafe fn ship_values() -> ShipValues {
    let config = config::get();
    let ship = unsafe { player_ship() };
    if ship < 0x1_0000 {
        return ShipValues::default();
    }

    let bank_one_force = unsafe { rd::<f32>(ship + OFF_BANK_ONE_FORCE) };
    let bank_two_force = unsafe { rd::<f32>(ship + OFF_BANK_TWO_FORCE) };
    let bank_thrust = unsafe { rd::<f32>(ship + OFF_THRUST_LEFT) }
        + unsafe { rd::<f32>(ship + OFF_THRUST_RIGHT) };
    let max_thrust = bank_thrust * config.afterburner_multiplier;

    let high_y = unsafe { rd::<f32>(LEVEL_HIGH_Y) };
    let low_y = unsafe { rd::<f32>(LEVEL_LOW_Y) };
    let hull_y = unsafe { rd::<f32>(ship + OFF_HULL_Y) };

    let (engine_temp, hottest) = unsafe { engine_temperatures(ship) };

    let target = unsafe { target_ship(ship) };

    ShipValues {
        thrust: fraction(bank_one_force + bank_two_force, max_thrust),
        altitude: fraction(high_y - hull_y, high_y - low_y),
        temperature: fraction(engine_temp, config.engine_temp_max),
        hottest: if hottest.is_finite() { hottest } else { 0.0 },
        fuel: unsafe { ship_fuel(ship) },
        target,
        enemy_fuel: unsafe { ship_fuel(target) },
        enemy_fss: unsafe { ship_fss(target) },
    }
}

/// `value / full`, clamped to 0..1; a non-positive or non-finite `full` reads 0.
pub(crate) fn fraction(value: f32, full: f32) -> f32 {
    if !value.is_finite() || !full.is_finite() || full <= 0.0 {
        return 0.0;
    }
    (value / full).clamp(0.0, 1.0)
}

pub(crate) fn fraction_64(value: f64, full: f64) -> f32 {
    if !value.is_finite() || !full.is_finite() || full <= 0.0 {
        return 0.0;
    }
    (value / full).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needle_converges_the_same_at_60_and_144_fps() {
        // A full-scale step through one time constant: 63 % after tau, 95 % after three.
        let run = |fps: f32, seconds: f32| {
            let dt = 1.0 / fps;
            let steps = (seconds * fps).round() as usize;
            let mut value = 0.0f32;
            for _ in 0..steps {
                value = smoothing_step(value, 1.0, dt, 0.1);
            }
            value
        };
        let slow = run(60.0, 0.1);
        let fast = run(144.0, 0.1);
        assert!((slow - (1.0 - (-1.0f32).exp())).abs() < 1e-3, "{slow}");
        assert!(
            (slow - fast).abs() < 0.02,
            "0.1 s is 0.1 s at any frame rate, give or take one frame: {slow} vs {fast}"
        );
        // Three time constants is what the eye reads as "arrived".
        for fps in [60.0, 144.0] {
            assert!(run(fps, 0.3) > 0.94, "{fps} fps");
        }
        // The default 0.1 s tau: 20 frames at 144 fps is 95 % of the way.
        assert!(run(144.0, 0.3) < 0.96);
    }

    #[test]
    fn a_zero_tau_snaps_and_a_zero_step_holds() {
        assert_eq!(smoothing_step(0.0, 1.0, 0.02, 0.0), 1.0);
        assert_eq!(smoothing_step(0.0, 1.0, 0.02, -1.0), 1.0);
        assert_eq!(smoothing_step(0.0, 1.0, 0.02, f32::NAN), 1.0);
        assert_eq!(
            smoothing_step(0.4, 1.0, f32::INFINITY, 0.1),
            1.0,
            "a new battle snaps"
        );
        assert_eq!(
            smoothing_step(0.4, 1.0, 0.0, 0.1),
            0.4,
            "a paused frame holds"
        );
        // A value that was never set starts from the target rather than from NaN.
        assert_eq!(smoothing_step(f32::NAN, 1.0, 0.02, 0.1), 1.0);
    }

    #[test]
    fn the_hook_site_is_the_left_panel_blit() {
        assert_eq!(CALL_SITE, 0x1403090fc);
        assert_eq!(CALL_RESUME, CALL_SITE + CALL_BYTES.len());
        assert_eq!(CALL_BYTES, [0xe8, 0xbf, 0x94, 0xe6, 0xff]);
    }

    fn trampoline_parts(dashboard: config::Dashboard) -> (Vec<u8>, usize, Option<usize>) {
        trampoline_parts_with(dashboard, false)
    }

    fn trampoline_parts_with(
        dashboard: config::Dashboard,
        xray_bloom: bool,
    ) -> (Vec<u8>, usize, Option<usize>) {
        const BASE: usize = 0x1_4004_0000;
        let code = trampoline(dashboard, xray_bloom)
            .build(BASE)
            .expect("builds");
        let blit = (PANEL_BLIT as u64).to_le_bytes();
        let blit_at = code.windows(8).position(|window| window == blit);
        let draw = (draw_overlay as *const () as usize as u64).to_le_bytes();
        let draw_at = code
            .windows(8)
            .position(|window| window == draw)
            .expect("the dashboard is drawn from the trampoline");
        (code, draw_at, blit_at)
    }

    #[test]
    fn the_small_trampoline_replays_the_blit_then_draws() {
        let (code, draw_at, blit_at) = trampoline_parts(config::Dashboard::Small);
        let blit_at = blit_at.expect("the panel blit is replayed");
        // The preserved call keeps RCX/XMM1/XMM2, and the setup hands over (x, y, sprite).
        assert_eq!(code[0], 0x50, "PUSH RAX starts the preserved call");
        assert!(
            code.windows(MOVAPS_PANEL_POSITION_AND_SPRITE.len())
                .any(|window| window == MOVAPS_PANEL_POSITION_AND_SPRITE),
            "the panel position and sprite are forwarded"
        );
        assert!(
            blit_at < draw_at,
            "the panel quad is submitted before the dashboard batch"
        );
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (0x1_4004_0000 + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, CALL_RESUME as isize);
    }

    #[test]
    fn the_large_trampoline_leaves_the_blit_to_the_dashboard() {
        let (_, _, blit_at) = trampoline_parts(config::Dashboard::Large);
        assert_eq!(blit_at, None, "the stock blit must not be replayed");
    }

    #[test]
    fn the_target_trampoline_records_and_skips_the_stock_blit() {
        const BASE: usize = 0x1_4004_0000;
        let code = target_trampoline().build(BASE).expect("builds");
        let remember = (remember_target as *const () as usize as u64).to_le_bytes();
        assert!(
            code.windows(8).any(|window| window == remember),
            "the target sprite is recorded"
        );
        let blit = (PANEL_BLIT as u64).to_le_bytes();
        assert_eq!(
            code.windows(8).position(|window| window == blit),
            None,
            "the target panel must not be blitted in place"
        );
        assert_eq!(TARGET_CALL_SITE, CALL_SITE + 0x55);
        assert_eq!(
            TARGET_CALL_RESUME,
            TARGET_CALL_SITE + TARGET_CALL_BYTES.len()
        );
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (BASE + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, TARGET_CALL_RESUME as isize);
    }

    #[test]
    fn the_small_bloom_trampoline_leaves_the_blit_to_the_dashboard() {
        // With `xray_bloom` the small dashboard draws the panel over its own halo, so the stock
        // additive blit beneath would double the schematic.
        let (_, _, blit_at) = trampoline_parts_with(config::Dashboard::Small, true);
        assert_eq!(blit_at, None);
        let (_, _, blit_at) = trampoline_parts_with(config::Dashboard::Large, true);
        assert_eq!(blit_at, None, "large never replays it");
    }

    #[test]
    fn the_vanilla_option_still_replays_the_blit() {
        // `vanilla` installs no hook at all; if it ever did, it must leave the blit alone.
        let (_, _, blit_at) = trampoline_parts(config::Dashboard::Vanilla);
        assert!(blit_at.is_some());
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
        // means `INV_SRC_ALPHA` (alpha). Bit 0 picks the additive pixel shader. Bit 4 is the
        // overlay latch that screen-blends exactly one quad per transition, so the dashboards stay
        // clear of it - see the constant's docs.
        assert_eq!(BLEND_OPAQUE & 1, 0, "bit 0 must stay clear: ps_modulate");
        assert_eq!(BLEND_OPAQUE & 2, 2, "bit 1 is the alpha-blend bit");
        assert_eq!(
            BLEND_OPAQUE & 0x10,
            0,
            "bit 4 must stay clear: no screen-blend latch"
        );
        assert_eq!(BLEND_OPAQUE, 0x02);
        // The lamp glow and the additive panels keep `DestBlend = ONE`.
        assert_eq!(BLEND_ADDITIVE & 2, 0, "the additive draws stay additive");
        assert_eq!(BLEND_ADDITIVE & 0x10, 0, "and stay out of the latch too");
        assert_eq!(BLEND_ADDITIVE, 0x00);
    }

    #[test]
    fn the_noise_trampoline_skips_only_the_ship_panel() {
        const BASE: usize = 0x1_4004_0000;
        let code = noise_trampoline().build(BASE).expect("builds");
        assert_eq!(NOISE_SITE, 0x1402f7f00);
        assert_eq!(NOISE_RESUME, NOISE_SITE + NOISE_BYTES.len());
        // The gate is called with (width, height) and its result decides via `TEST RAX,RAX`.
        let gate = (noise_gate as *const () as usize as u64).to_le_bytes();
        let call_at = code
            .windows(8)
            .position(|window| window == gate)
            .expect("the gate is called");
        let setup_at = code
            .windows(MOVAPS_WIDTH_HEIGHT.len())
            .position(|window| window == MOVAPS_WIDTH_HEIGHT)
            .expect("the gate receives the rectangle's size");
        let test_at = code
            .windows(TEST_RAX.len())
            .position(|window| window == TEST_RAX)
            .expect("the result is tested");
        assert!(setup_at < call_at && call_at < test_at);
        // The skip path is a bare `RET`, after the 6-byte near conditional jump that leads to the
        // draw path; that path replays the stolen prologue first.
        assert_eq!(
            code[test_at + TEST_RAX.len()],
            0x0f,
            "a near Jcc follows the test"
        );
        assert_eq!(code[test_at + TEST_RAX.len() + 6], RET);
        let stolen_at = code
            .windows(NOISE_BYTES.len())
            .position(|window| window == NOISE_BYTES)
            .expect("the stolen prologue is replayed");
        assert!(test_at < stolen_at, "the skip path precedes the replay");
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (BASE + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, NOISE_RESUME as isize);
    }

    #[test]
    fn the_panel_trampoline_replays_the_entry() {
        const BASE: usize = 0x1_4004_0000;
        let code = panel_trampoline().build(BASE).expect("builds");
        assert_eq!(PANEL_SITE, 0x1402fde80);
        assert_eq!(PANEL_RESUME, PANEL_SITE + PANEL_BYTES.len());
        assert_eq!(&code[..SUB_RSP_8.len()], &SUB_RSP_8);
        let entry = (panel_entry as *const () as usize as u64).to_le_bytes();
        let call_at = code
            .windows(8)
            .position(|window| window == entry)
            .expect("the probe hook runs first");
        assert!(call_at >= SUB_RSP_8.len());
        let add_at = code
            .windows(ADD_RSP_8.len())
            .position(|window| window == ADD_RSP_8)
            .expect("the stack frame is restored");
        let stolen_at = code
            .windows(PANEL_BYTES.len())
            .position(|window| window == PANEL_BYTES)
            .expect("the stolen prologue is replayed");
        assert!(call_at < add_at && add_at < stolen_at);
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (BASE + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, PANEL_RESUME as isize);
    }

    #[test]
    fn the_quad_probe_replays_the_entry_and_returns_the_bridge() {
        const BASE: usize = 0x1_4004_0000;
        let code = quad_probe_trampoline().build(BASE).expect("builds");
        assert_eq!(QUAD_PROBE_SITE, 0x1401720e0);
        assert_eq!(QUAD_PROBE_RESUME, QUAD_PROBE_SITE + QUAD_PROBE_BYTES.len());
        // The stolen prologue is `MOV RAX,RSP` + `MOVSS [RAX+0x20],XMM3`: two whole instructions,
        // replayed after the callback so the shadow-space store still sees the entry stack.
        assert_eq!(&QUAD_PROBE_BYTES[..3], &[0x48, 0x8b, 0xc4]);
        assert_eq!(&QUAD_PROBE_BYTES[3..], &[0xf3, 0x0f, 0x11, 0x58, 0x20]);
        assert_eq!(&code[..SUB_RSP_8.len()], &SUB_RSP_8);
        let probe = (quad_probe as *const () as usize as u64).to_le_bytes();
        let call_at = code
            .windows(8)
            .position(|window| window == probe)
            .expect("the probe is called");
        let setup_at = code
            .windows(MOVAPS_QUAD_POSITION.len())
            .position(|window| window == MOVAPS_QUAD_POSITION)
            .expect("x, y and the rotation are forwarded");
        let add_at = code
            .windows(ADD_RSP_8.len())
            .position(|window| window == ADD_RSP_8)
            .expect("the stack is restored");
        let stolen_at = code
            .windows(QUAD_PROBE_BYTES.len())
            .position(|window| window == QUAD_PROBE_BYTES)
            .expect("the stolen prologue is replayed");
        assert!(setup_at < call_at && call_at < add_at && add_at < stolen_at);
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (BASE + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, QUAD_PROBE_RESUME as isize);
    }

    #[test]
    fn the_backdrop_fix_patches_the_clear_colour_immediate() {
        // `MOV R8D, 0xff323c3c` at the panel's entry feeds the game's own target clear; its immediate
        // is the plate colour, so patching those four bytes is the whole fix.
        assert_eq!(PANEL_CLEAR_INSTRUCTION_SITE, 0x1_402f_dffd);
        assert_eq!(PANEL_CLEAR_INSTRUCTION_SITE + 2, PANEL_CLEAR_COLOUR_SITE);
        assert_eq!(
            &PANEL_CLEAR_INSTRUCTION[2..],
            &PANEL_CLEAR_COLOUR_VANILLA,
            "the patched bytes are the instruction's immediate, in ARGB order"
        );
        assert_eq!(PANEL_CLEAR_COLOUR_VANILLA, [0x3c, 0x3c, 0x32, 0xff]);
        assert_eq!(PANEL_CLEAR_COLOUR_TRANSPARENT, [0x00; 4]);
        assert_eq!(&PANEL_CLEAR_INSTRUCTION[..2], &[0x41, 0xb8]);
        assert_eq!(&PANEL_CLEAR_INSTRUCTION_PATCHED[..2], &[0x41, 0xb8]);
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
        assert_eq!(OFF_TARGET_CREATURE, 0xb00);
        assert_eq!(OFF_FSS_TOTAL, 0x16a8);
        assert_eq!(OFF_FSS_CAPACITY, 0x16ac);
        assert_eq!(OFF_PART_TEMPERATURE, 0x2ec);
        assert_eq!(LINK_STRIDE, 0x18);
    }

    #[test]
    fn the_panel_text_sites_all_reach_the_text_draw() {
        // Each entry is a `CALL rel32` whose displacement must land on
        // `Text_DrawSingleLineFormat`; a wrong site would patch an unrelated instruction away.
        for (site, bytes) in PANEL_TEXT_SITES {
            assert_eq!(bytes[0], 0xe8, "{site:#x} is a near call");
            let displacement = i32::from_le_bytes(bytes[1..].try_into().unwrap()) as isize;
            let target = (site + 5) as isize + displacement;
            assert_eq!(
                target as usize, TEXT_DRAW,
                "{site:#x} calls the wrong function"
            );
        }
        // No two sites share an address (a duplicated line would be patched twice).
        for (index, (site, _)) in PANEL_TEXT_SITES.iter().enumerate() {
            assert!(
                PANEL_TEXT_SITES
                    .iter()
                    .skip(index + 1)
                    .all(|(other, _)| other != site),
                "{site:#x} appears twice"
            );
        }
    }

    #[test]
    fn the_prerelease_palette_covers_the_subsystems() {
        // The game's own three keep their colours and precedence.
        assert_eq!(pre_release_part_colour(CAT_ARMOR), (PRERELEASE_WHITE, true));
        assert_eq!(pre_release_part_colour(CAT_FUEL), (PRERELEASE_BLUE, true));
        assert_eq!(pre_release_part_colour(CAT_AMMO), (PRERELEASE_YELLOW, true));
        // The pre-release additions: guns orange, engines green, crew/generator pink.
        assert_eq!(pre_release_part_colour(CAT_GUN), (PRERELEASE_ORANGE, true));
        assert_eq!(
            pre_release_part_colour(CAT_ENGINE),
            (PRERELEASE_GREEN, true)
        );
        assert_eq!(pre_release_part_colour(CAT_CREW), (PRERELEASE_PINK, true));
        // Hull (bit 7), blocks (bit 6), FSS (bit 2) and unhandled categories keep the hull grey.
        for category in [1 << 7, 1 << 6, 1 << 2, 1 << 16, 0] {
            assert_eq!(
                pre_release_part_colour(category),
                (PRERELEASE_HULL, false),
                "{category:#x}"
            );
        }
        // A combined word follows the same precedence as the game's block.
        assert_eq!(
            pre_release_part_colour(CAT_FUEL | CAT_ARMOR),
            (PRERELEASE_WHITE, true)
        );
        // The engine bit is above the low byte the original `TEST AL` chain could see.
        assert_eq!(CAT_ENGINE, 0x100);
        assert_eq!(CAT_ENGINE & 0xff, 0);
    }

    #[test]
    fn the_lift_patch_picks_the_max_channel_instead_of_the_min() {
        // The 33-byte block ends exactly at the lift arithmetic (0x1402fe580).
        assert_eq!(PALETTE_LIFT_SITE, 0x1402fe55f);
        assert_eq!(PALETTE_LIFT_SITE + PALETTE_LIFT_BLOCK.len(), 0x1402fe580);
        // The original starts with COMISS XMM5,XMM4; JC (a branch chain), not SSE max.
        assert_eq!(&PALETTE_LIFT_BLOCK[..5], &[0x0f, 0x2f, 0xec, 0x72, 0x0a]);
        // The replacement is MOVAPS XMM2,XMM4; MAXSS XMM2,XMM5; MAXSS XMM2,XMM6; NOP padding.
        assert_eq!(
            &PALETTE_LIFT_PATCH[..11],
            &[0x0f, 0x28, 0xd4, 0xf3, 0x0f, 0x5f, 0xd5, 0xf3, 0x0f, 0x5f, 0xd6]
        );
        assert!(PALETTE_LIFT_PATCH[11..].iter().all(|byte| *byte == 0x90));
    }

    #[test]
    fn the_palette_trampoline_forwards_the_part_and_resumes_after_the_block() {
        const BASE: usize = 0x1_4004_0000;
        let code = palette_trampoline().build(BASE).expect("builds");
        assert_eq!(PALETTE_SITE, 0x1402fe39c);
        assert_eq!(PALETTE_RESUME, PALETTE_SITE + PALETTE_BLOCK.len());
        assert_eq!(PALETTE_BLOCK.len(), 147);
        // The block's opening is the `TEST AL,2` armour branch, so a wrong build is caught.
        assert_eq!(&PALETTE_BLOCK[..4], &[0xa8, 0x02, 0x74, 0x2c]);
        let callback = (panel_palette as *const () as usize as u64).to_le_bytes();
        let call_at = code
            .windows(8)
            .position(|window| window == callback)
            .expect("the palette callback is called");
        let setup_at = code
            .windows(MOV_PALETTE_ARGS.len())
            .position(|window| window == MOV_PALETTE_ARGS)
            .expect("the arguments are forwarded");
        assert!(setup_at < call_at);
        let jump_at = code.len() - 5;
        assert_eq!(code[jump_at], 0xe9);
        let displacement = i32::from_le_bytes(code[jump_at + 1..].try_into().unwrap());
        let next = (BASE + jump_at + 5) as isize;
        assert_eq!(next + displacement as isize, PALETTE_RESUME as isize);
    }

    #[test]
    fn the_bloom_kernel_is_a_normalised_two_scale_blur() {
        let taps = bloom_kernel(1.0, 6.0);
        assert_eq!(taps.len(), 50, "two 5 x 5 binomial kernels");
        let total: f32 = taps.iter().map(|(_, _, weight)| weight).sum();
        assert!((total - 1.0).abs() < 1e-5, "unit energy: {total}");
        // The offsets are symmetric about the panel centre and the tight scale stays inside the
        // wide one; both are in panel pixels, scaled by the radius.
        let widest = taps
            .iter()
            .map(|(dx, dy, _)| dx.abs().max(dy.abs()))
            .fold(0.0f32, f32::max);
        assert!(
            (widest - 12.0).abs() < 1e-4,
            "two samples of the wide sigma: {widest}"
        );
        let sum_x: f32 = taps.iter().map(|(dx, _, _)| dx).sum();
        let sum_y: f32 = taps.iter().map(|(dy, _, _)| dy).sum();
        assert!(sum_x.abs() < 1e-4 && sum_y.abs() < 1e-4, "centred");
        let scaled: f32 = bloom_kernel(2.5, 6.0)
            .iter()
            .map(|(_, _, weight)| weight)
            .sum();
        assert!(
            (scaled - 2.5).abs() < 1e-5,
            "strength scales linearly: {scaled}"
        );
        assert!(bloom_kernel(0.0, 6.0).is_empty());
        assert!(bloom_kernel(1.0, 0.0).is_empty());
        assert!(bloom_kernel(f32::NAN, 6.0).is_empty());
        assert!(bloom_kernel(1.0, f32::INFINITY).is_empty());
    }

    #[test]
    fn the_bloom_colour_is_a_grey_multiplier() {
        assert_eq!(grey_colour(1.0), Some(0xffff_ffff));
        assert_eq!(grey_colour(0.5), Some(0xff80_8080));
        assert_eq!(grey_colour(0.0), None);
        assert_eq!(grey_colour(-1.0), None);
        assert_eq!(grey_colour(f32::NAN), None);
        assert_eq!(grey_colour(2.0), Some(0xffff_ffff), "capped to white");
    }

    #[test]
    fn the_blinker_is_off_only_when_the_vanilla_alpha_is_zero() {
        assert!(is_lit(0xff00_0000));
        assert!(is_lit(0x0000_0001 | 0xff00_0000));
        assert!(!is_lit(0x0012_3456));
        // A rate that cannot oscillate leaves the lamp steadily lit instead of silently dark.
        assert_eq!(blink_colour(0xffff_6030, 0.0), Some(0xffff_6030));
        assert_eq!(blink_colour(0xffff_6030, f32::NAN), Some(0xffff_6030));
    }
}
