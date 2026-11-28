# Design notes: hf-dynamic-hud on Steam 1.163

Everything here was read in the unpacked Steam 1.163 executable (image base `0x140000000`) or
observed in play. The Ghidra-era names quoted below are the ones the workspace notes use; several
of the `Render_*` names in the database are misleading and are corrected here.

## 1. The artwork

The pre-release cockpit art is still shipped in `Media/Tex/Midground4.png` and declared in
`Media/Tex/Midground4.res`:

| resource | rect | hotspot | note |
|---|---|---|---|
| `avion_main` | `3541,2276,547,402` | `273,201` | the frame; its screen cut-out is transparent |
| `avion_main_black` | `3259,2816,547,402` | `273,201` | white panel-body mask, unused |
| `avion_main_red` | `3259,3222,547,402` | `273,201` | red dial faces, unused |
| `avion_start` | — | — | the arcade "START TURBINE" plate, used only for diagnostics during development |
| `avion_arrow_01..09` | — | needle hub | the needle art points **down** at rotation 0 |

No executable string in 1.163 or 1.151 references `avion_main`: the arcade cockpit builder
(`handleBattleBackgrounds_` `0x1401cf890`) still creates the side plates and the gauges, but the
central panel was dropped.

Measured layout, in frame pixels from the frame's top-left:

* the cut-out is **350 × 300 at (4, 96)** — exactly the battle ship panel, which the game blits at
  `(0, height - 300)` at 1080p;
* dial centres: R-150 `(406, 137)`, altitude `(410, 210)`, engine temperature `(482, 207)`,
  fuel `(437, 326)`;
* needles: `avion_arrow_04` (37 px) for R-150 and altitude, `avion_arrow_02` (27 px) for
  temperature, `avion_arrow_07` (80 px) for fuel.

Sweeps are degrees clockwise from 12 o'clock, as the needle *points*: R-150 `270 + 0..225`,
altitude `270 + 0..180` (9 o'clock = level bottom, 3 o'clock = top), temperature `150 + 0..285`,
fuel `150 + 0..330`. The draw rotation is `angle - 180` because the art rests pointing down.

## 2. Where it draws

`VideoTask_RenderBattleScene` emits the left battle ship panel at `0x1403090fc`
(`CALL Gfx_QuadPositionFromExtents`) and the right one at `0x140309151`. The left call only runs when
the game actually found a player ship, which gives the mod a free lifecycle: no panel, no dashboard,
and the pre-battle screen never reaches it.

The detour is a `patchy` trampoline over those five bytes (`e8 bf 94 e6 ff`, resume `0x140309101`):

```
preserved_call(remember_overlay, MOVAPS XMM0,XMM1; MOVAPS XMM1,XMM2)
absolute_call(0x1401725c0)          # replay the panel blit with the preserved arguments
preserved_call(draw_overlay)        # the dashboard, after the panel quad
jmp 0x140309101
```

`preserved_call` is used with a small argument-setup so the callback receives the panel's top-left in
`XMM0`/`XMM1`; the blit needs `RCX` (the sprite) and `XMM1`/`XMM2` (the position) untouched.

Traps that cost earlier builds:

* `preserved_call` restores `RCX`/`RDX` **after** the result-handling bytes, so a replayed
  `MOV RCX,[...]` is silently overwritten. If a callback needs a register set, call the helper with an
  explicit absolute setup instead.
* A RIP-relative instruction must never be replayed verbatim inside the trampoline; rebuild it with
  `MOV RAX,imm64; MOV RCX,[RAX]`.
* `VideoTask_RenderBattleScene` has `SUB RSP,0x8d0`, so `RSP` is 0 mod 16 at this site — the calls
  need no extra padding. A function-entry hook would.

## 3. The effect recipe

Sprites submit through `Gfx_RenderQuad` (`0x14016cc80`) → `Gfx_SubmitQuadA` (`0x140085f40`), which
calls `Render_SetBlendState(HGE+8, quad+0x168)` and then the **current** effect's
`EmitVerticesA` (`+0x40`). The battle renderer may leave its own deferred effect current, so the
dashboard swaps the engine's current effect to `ShaderDefault` (`engine+0x228`, vtable
`0x1403570c8`) for its batch:

* read `engine = [0x1439e8670] + 8` (cross-checked against `[0x143a13950]`);
* release the outgoing effect (`vtable +0x28`) to flush the panel quad the game just submitted;
* point `engine+0x1a0` at `ShaderDefault`, draw, then release `ShaderDefault` to flush the batch and
  restore `engine+0x1a0` and the depth selector.

`ShaderDefault` stages vertices: `EmitVerticesA` (`0x14008ce70`) picks the technique per quad, but
nothing is drawn until the effect is released (`Effect_Release` `0x140088340`). That is why the
dashboard must flush before restoring the previous effect.

`ShaderDefault` binds `Texture2D _base[32]` (`Shaders/Default_ps.hlsl`); the vertex's third texture
coordinate is the **array slot** (`texture + 0x24 + 0.5` when `texture + 0x10 == 1`, else `0.5`), not
a mip level.

## 4. The blend byte — the one thing that makes sprites opaque

The sprite's `+0x168` value decides how the picture combines with the screen. `Render_SetBlendState`
(`0x140086500`) copies the blend descriptor the engine keeps at `+0x7c` and rewrites **only**
`DestBlend`:

```c
DestBlend = (flags & 2 | 1) * 2;   /* 2 = ONE (additive), 6 = INV_SRC_ALPHA (alpha) */
```

The descriptor itself is ordinary alpha blending (`SrcBlend 5 SRC_ALPHA`, `DestBlend 6
INV_SRC_ALPHA`, `BlendOp 1 ADD`, `SrcBlendAlpha 2 ONE`, `DestBlendAlpha 1 ZERO`, mask `0x0f`).
Bits 0 and 4 do something else: bit 0 selects the additive pixel-shader technique, bit 4 selects the
HUD's overlay composite variant.

The battle ship panels are set to **`0x10`** at `0x14030908d` (`MOV dword [RAX+0x168], 0x10`): bit 4
on, bit 1 **off** — additive, translucent over the battlefield on purpose. Copying that value is the
obvious thing to do and it makes any new HUD art a ghost over the terrain.

This mod draws with **`0x12`**: bit 4 keeps the HUD's overlay/depth handling, bit 1 turns on real
alpha blending, so the metal covers the terrain.

Additive vs alpha can be told apart from one screenshot: fit `drawn = slope × art + offset` against
the atlas. Additive gives a slope near 1 and an offset equal to the scene; alpha at `a` needs
`offset = (1 − a) × scene`. A white test sprite is useless — white saturates under addition and
always looks solid.

`engine + 0x1c4` is **not** a blend flag: `Render_SelectBlendState` (`0x140086d00`, misnamed) selects
one of three **depth-stencil** states from it (`+0x68` when 0, `+0x60`/`+0x58` otherwise) and binds it
with `OMSetDepthStencilState`. `0` is the depth-test-off state the HUD wants, so the mod writes it
before every draw (a batch flush may have set it again).

## 5. Where the numbers come from

| Dial | Field / source |
|---|---|
| R-150 | `creature+0x17fc` + `+0x1800` (the two bank force sums written by `Engine_ApplyThrustForce`) over (`+0x1664` + `+0x1668`) × `afterburner_multiplier` |
| altitude | hull `+0x1844` mapped linearly across `LVL_HIGH.y` (`0x1403c2bc4`) … `LVL_LOW.y` (`0x1403c2bcc`); world y points down, so `LVL_HIGH.y` is the level bottom |
| engine temperature | the mean of every engine part's `+0x2ec`, walked from the `thrusters` `CVec<Link>` at `+0x1390` (stride `0x18`, part at `+8`) |
| fuel | `m_tele_fuel_total` (double `+0x1638`) / `m_init_fuel` (float `+0x1994`) — the numbers the vanilla panel prints |

The ship is `Get_Profile_` (`0x140292a90`) → `Profile_GetPlayerCreature` (`0x1402924b0`).

**`creature+0x1824` is a trap**: `Creature_AccumulatePartStats` (`0x140071380`) adds to it only for
parts whose `m_mdl_thrust == 0`, i.e. it sums non-engines and the dial never moves.

All four values are clamped to 0…1; a non-finite value reads 0, and a non-positive or non-finite full
scale reads 0.

## 6. Failure behaviour

* The hook site's five bytes are checked first (20 × 100 ms retries while the loader unpacks). If
  they differ, nothing is patched and the log says why.
* A loader that names a **different known** game version is refused. `Unknown` / empty is accepted
  with a warning, because the experimental Modloader cannot identify a repacked executable and the
  site is byte-checked anyway.
* `ShaderDefault` or the engine pointer is validated before anything is written; if the check fails,
  the dashboard is not drawn (never drawn through a foreign effect) and one error is logged.
* `Effect_Release`, the previous effect and the depth selector are restored on every exit, including
  the `Drop` guard after a panic.
* A missing sprite disables the dashboard instead of drawing garbage.
