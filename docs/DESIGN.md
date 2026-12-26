# Design notes: hf-dynamic-hud on Steam 1.163

Everything here was read in the unpacked Steam 1.163 executable (image base `0x140000000`) or
observed in play. The Ghidra-era names quoted below are the ones the workspace notes use; several
of the `Render_*` names in the database are misleading and are corrected here.

Two dashboards are built from the same plumbing; §1-§6 describe the `small` one (the `avion_main`
frame, released v1.0.0) and §7 the `large` one. `dashboard = "vanilla"` installs no hook at all, so
the battle HUD is stock.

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
Bit 0 selects the additive pixel-shader technique. **Bit 4 is a latch, not a mode** (found
2026-11-29, the `large` frame's translucency):

```c
if ((flags & 0x10) && !(engine->last_flags & 0x10)) {      /* armed only on the transition */
    save(engine->descriptor);                               /* -> DAT_1403ef140 */
    special.src = 10 /* INV_DEST_COLOR */; special.dest = 1 /* ONE */;
    apply(special);                                         /* writes it into engine + 0x7c */
    latch = 1;
} else {                                                    /* every other quad */
    if (latch) { apply(saved); latch = 0; }                  /* undo it first */
    ... rewrite DestBlend and apply ...
}
```

So the **first** quad that asks for bit 4 after any quad without it is drawn with
`dst + src × (1 − dst)` — a screen blend, which reads as "translucent" — and the next quad restores
the descriptor. The stock panel blit (`0x10`) normally eats that transition; a dashboard that skips
the blit (the `large` frame) eats it itself. The mod therefore draws **`0x02`** (plain alpha) and
`0x00` (plain additive) and leaves bit 4 clear everywhere.

The battle ship panels are set to **`0x10`** at `0x14030908d` (`MOV dword [RAX+0x168], 0x10`): bit 4
on, bit 1 **off** — additive, translucent over the battlefield on purpose. Copying that value is the
obvious thing to do and it makes any new HUD art a ghost over the terrain.

This mod draws with **`0x02`**: real alpha blending (bit 1) and no latch (bit 4 clear), so the metal
covers the terrain and no quad is ever screen-blended. `0x10`/`0x12` were used until 1.1.2, when the
bit-4 latch above was found to be the cause of the `large` frame's translucency.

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
* A sprite that cannot be loaded skips its gauge (one log line naming the animation); only a missing
  **frame** abandons that dashboard, because every other position is relative to it.
* Nothing but the panel blits is patched any more: 1.4.0 removed the two `Engine_ApplyThrustForce`
  bank-store detours, so the gun gauges read creature/part fields and cannot desync the game.

## 7. The `large` dashboard (phase 2, v1.1.0)

The earlier pre-release cockpit. Its artwork is gone from the game, so the frame is our own texture;
everything else is the same hook, shader and blend recipe as §2-§4.

### 7.1 The texture

`Media/Tex/Midground6.png` is a **4096 x 4096 atlas** holding two 1060 x 338 frames at 1:1 stacked from
the top-left corner - `avion_large` at `0,0` and `avion_large_eng` at `0,339` (the rest is fully
transparent; the file is ~1.4 MB). That size is not optional:
`Init_HGE` builds the game's texture-**slice array** from `Media/Tex/*.png`, and a slice is
4096 x 4096, so any other size is resampled into that box. The first two `large` builds shipped the
bare 1060 x 338 PNG; the sprite then came back wrapped as an array slice reporting 4096 x 4096, the
Animation's rect turned into UV `1060/4096 x 338/4096`, and the frame drew as a magnified crop of its
own top-left corner (the play screenshots show exactly the plate-with-screws strip of the art).

`Media/Tex/Midground6.res` declares both animations over the one texture (rect and hotspot identical,
only `rect`'s `y` differs):

```
Texture Midground6
{
 filename = Media/Tex/Midground6.png
 resgroup = 0
}
Animation avion_large
{
 texture = Midground6
 rect = 0,0,1060,338
 hotspot = 530,169
 ...
}
Animation avion_large_eng
{
 texture = Midground6
 rect = 0,339,1060,338
 hotspot = 530,169
 ...
}
```

The pre-1.5.0 alias `example2_panel` is **gone** as of 1.7.0 - a hand-written config naming it must say
`avion_large` (which is the default).

`Media/media.res` line 50 already says `Include Media/Tex/Midground6.res`, and vanilla ships no such
file - the include simply fails silently today. Dropping the pair in therefore needs **no edit to a
game file**. The file uses CRLF like every vanilla `.res`. The art is built by
`art/build_atlas.ps1`, which places a 1060 x 338 frame at 1:1 in the 4096² canvas (and can erase the
two panel windows for a behind-the-art draw order).

**The hotspot must be the art's centre (`530,169`).** `Gfx_QuadRenderEx` places the sprite's origin
(`sprite + 0x198`, the Animation's `hotspot`), and the resource parser replaces a `hotspot = 0,0`
with the rect's centre - no vanilla resource uses a zero hotspot, so the zero case is untested
engine behaviour that silently shifts the art by half its size (the first `large` build drew the
frame 530 px left and 169 px up, which is exactly what the first play screenshot shows). The draw is
therefore `Gfx_QuadRenderEx(sprite, frame_x + 530, frame_y + 169, 0, 1, 1)`.

The frame is drawn 1:1 at `(panel_x, panel_y - 38)`: the stock panel is blitted at `(0, H - 300)` and
the frame is 338 tall, so its top edge is 38 px above the panel's.

### 7.2 The two ship-panel windows

The detour at `0x1403090fc` (left panel) records the panel's position and sprite; a second detour at
`0x140309151` (the right/target panel, `e8 6a 94 e6 ff`, resume `0x140309156`) records the target's
sprite. Neither replays its stock blit, so the bottom-right target panel disappears and the
dashboard draws both panels itself, **over** the frame art - the same order the game's own
level-data HUD screens use (`m_gui` elements on a body).

| window (artwork px) | contents |
|---|---|
| 187 x 145 at (675, 139) | the **target's** x-ray (the former bottom-right panel) |
| 210 x 210 at (4, 124) | the **player's** own x-ray |

Each panel is 350 x 300 (the game blits it at `(0, H - 300)`), so it is scaled uniformly to fit its
window and centred: `0.483` (169 x 145) in the screen, `0.6` (210 x 180) in the left window. Because
the panels draw over the art, the windows are **not** alpha 0 in the shipped art - the art's opaque
dark screens show around a letterboxed panel, which reads as a bezel.

`Gfx_QuadRenderEx` places the sprite's hotspot, so each draw position is
`window top-left + (window size - drawn size) / 2 + scale * hotspot`; the hotspot is read from
`sprite + 0x198` rather than assumed.

**The panel's colour target: the game clears it, and that clear was the backdrop.** The 1.1.4 attempt
to clear it by drawing the surface's own quad with a `ZERO`/`ZERO` blend descriptor never worked (a
play log showed the plate surviving every skippable draw); the clear that matters is the game's own,
described in §7.2a: `DrawBattleShipPanel`'s entry calls `D3DEngine_ClearTarget` with `0xff323c3c`, and
the mod patches that immediate to zero (`xray_clear: "transparent"`). The old entry detour survives
only as the `probe_draws` window.

**The blend (`xray_background`).** By default the panels are drawn with plain additive blending
(`0x00`, `DestBlend ONE`), in the second (lamp) pass, because that is what the vanilla battle HUD
does and what a window wants: additive blending adds only what is bright on the panel, so the art's
screen stays visible underneath. The panel's own backdrop layer is switched off at the same time (see
below), so what remains is the schematic and the text. With `xray_background: true` the panels are
drawn with plain alpha (`0x02`) in the opaque pass and the backdrop layer stays on, i.e. the stock
panel as the game draws it. Bit 4 of the blend byte stays clear in both cases (see §4: it would
screen-blend one quad per transition), and §7.5 explains why the pass matters.

### 7.2a The three full-panel composites of `DrawBattleShipPanel`

`DrawBattleShipPanel` draws its own 350 x 300 render target onto whatever target is bound **three**
times, with three different engines calls and at three different points:

| site | call | when |
|---|---|---|
| `0x1402fe1e0` (`pre`) | `DrawVertices1(engine, shader = 0x143a13980, src = panel surface, 0, 0)` | right before the part loop |
| `0x1402fe760` (`mid`) | `DrawVertices1ToTarget(engine, src = panel surface, 0, resize = true)` | right after the part loop, before the text - **the one a normal battle runs** |
| `0x140300323` (`post`) | the same `DrawVertices1ToTarget` | reached only from the branch whose player loop found no player at all, i.e. dead code in a real battle |

The engine facts, read from the program rather than assumed (2026-11-29):

* `D3DEngine_SubmitVertices` (`0x1400830f0`) submits **one vertex** and switches the engine's current
  shader (`engine + 0x1a0`) to its **second argument** - so these are not quad draws at all, the
  shader expands the single vertex over its own rect. Its comment "render target / shader object"
  resolves to *shader*: `param_2 == 0` selects `engine + 0x228`, which the dashboard's
  `DefaultShader::begin` had already identified as `ShaderDefault` (vtable `0x1403570c8`).
* Consequently `0x143a13980` is a **screen-rect shader**, not the "pre-built full-screen quad" the
  earlier notes assumed: the game calls its vtable slot `+0x80` with the rect `Gfx_DrawScreenRect`
  builds from `ZOOM_LEVEL` / `TARGET_SCREEN_X_` / `TARGET_SCREEN_Y_` right before the draw.
* `D3DEngine_DrawVertices1ToTarget`'s `resize` flag calls the default shader's own slot `+0x88` with
  the source's `(height, width)` and then submits the source's vertex with the *default* shader.
* `Render_SetBlendEnabled(engine, 0)` runs immediately before the `mid` call, and the pass itself
  starts from a freshly built alpha-blend descriptor (`RenderState_ConstructorEx` `0x140082290`,
  `Src 5 / Dest 6`).

None of the three draws paints a colour: each one redraws the panel surface's own texture. That is
why skipping `pre` + `post` (`xray_skip: "both"`) could not remove the panels' backdrop - the
composite of a real battle is `mid`, which was never patched. `xray_skip: "all"` patches all three;
on the `large` dashboard that only removes the game's own panel draw, because the dashboard
composites both panels itself.

**The backdrop itself: the game clears the panel target, and that is the plate.** `D3DEngine_SetVertexColor`
(`0x1400837a0`, a misnomer carried from the pre-release build) is
`D3DEngine_ClearTarget(engine, target, argb)`:

```
context = *(engine + 0x20)                                  // ID3D11DeviceContext; engine+0x18 is the device
context->vtable[0x190](context, *(target + 0x58), &rgba)     // ClearRenderTargetView(rtv, colour)
```

* the slot is three above `ClearDepthStencilView` (`+0x1a8`, the one `Gfx_ClearDepthBuffer`
  `0x140083760` calls), i.e. `ID3D11DeviceContext` indices 50..53;
* a *colour* target record keeps its view at **`+0x58`**, while the *depth* record's view is at `+8`
  (that is what makes `Gfx_ClearDepthBuffer` work);
* `DrawBattleShipPanel` calls it once, at its entry (`0x1402fe00d`), with `0xff323c3c` - the plate:
  `(50, 60, 60)`, measured exactly that with every atlas blank and `(75, 90, 90)` in play, because
  the dark blue noise layer used to sit on top until 1.1.3.

So the panel's backdrop is not a sprite, not a stale frame and not a composite - it is a clear, which
is why the noise skip, the target clear, the composite skips and the draw probes all changed nothing.
The fix is the immediate of `MOV R8D, 0xff323c3c` at `0x1402fdffd` (`41 b8 3c 3c 32 ff`): patched to
zero, the game clears the panel to transparent black and the target then carries only the schematic
and the text (`xray_clear: "transparent"`, the default; `"vanilla"` leaves the plate).

**The draw diagnostic** (`probe_draws`, off by default; 1.1.8/1.1.9 shipped it under
`verbose_logging`) logs every sprite whose artwork is at least 100 px on a side through
`Gfx_QuadSetGeometry` `0x1401720e0` - the geometry builder both `Gfx_QuadRenderEx` and the panel's
part markers go through - plus the one-vertex draws (`0x1400834e0`, `0x1400835a0`) for the twelve
draws after a ship panel starts rendering. It is what proved that no draw paints the plate; note that
a window opened in the pre-battle screen is wasted on `art 1300x236` sky quads, so it is frame-gated.

**The panel's backdrop (`DrawNoiseHudOverlay`, `0x1402f7f00`).** `DrawBattleShipPanel` ends bypainting its render target with `noise_01` (`Midground4` rect `3,3765,350,315`, i.e. the whole panel)
and the `noise_strip_01/02/03` scanlines - all dark blue at 8-12 % alpha, drawn from the atlases, not
by a shader. The mod detours the function's first seven bytes (`MOV RAX,RSP` + `MOV [RAX+8],RBX`,
resume `0x1402f7f07`) with a trampoline that reads the call's `(width, height)` in `XMM2`/`XMM3`: the
ship panel's call (`0,0,350,300`) returns straight to the caller, the map screen's `displayShortage`
call (`0x1402fa094`, 287 x 197) continues into the original. The trampoline needs `SUB RSP,8` around
its `preserved_call`, because a function entry is 8 mod 16 while patchy's bridge assumes a
mid-function site. `hf_wish_tilt` hooks the panel's *call site* (`0x14030033c`), which still lands on
this entry hook, so the two coexist.

The target panel is only blitted when the battle has a target, so its sprite is recorded one frame
late; the pointer is stable for the whole battle, so that is invisible.

### 7.3 The gimballed/static split of a thrust bank (REMOVED in 1.4.0)

The 1.1.0 `large` dashboard gave each thrust bank two dials (gimballed / static), which needed the two
bank sums to be split where the game adds to them: `Engine_ApplyThrustForce` stores each engine's force
with one `ADDSS xmm10,[r15+sum]` + `MOVSS [r15+sum],xmm10` pair per bank (`0x140029ab9` bank 1,
`0x140029ad1` bank 2; resume `0x140029acb` / `0x140029ae3`, `RSP` 0 mod 16 at both), and the mod
detoured both to record `(part, force, bank)` and split it by `part +0x178 != 0` (owns a b2 body =
gimballed). Both detours are **gone in 1.4.0**, when the four gauges became gun gauges (section 9):
the dashboard no longer patches anything outside the panel blits.

Kept because the engine facts are still true and useful:

* `part +0x178` is the part's own b2 body; zero means it is a fixture on the Frame (mounted parts),
  and `Body_AddForceAtPoint` (`0x14001b2c0`) then applies to the master's body.
* The engine's bank comes from its command list (`+0x370 .. +0x378`, int32 codes): `0x66` = bank 1,
  otherwise `0x67` = bank 2 - the same precedence the force handler uses.
* A block's maximum is the sum of its engines' `Stats.m_mdl_thrust` (`GetStats(part + 0x188)`, then
  `+0xf8`), which is what `GetThrust` multiplies by command strength and `cos`.
* The RASHOD dial still reads the *totals* (`+0x17fc` + `+0x1800` over
  `(+0x1664 + +0x1668) * afterburner_multiplier`), which never needed a hook.

### 7.4 The lamps

| lamp | condition |
|---|---|
| overheat (17 px, next to the temperature dial) | the hottest engine (`+0x2ec`) >= `engine_temp_max` |
| fire (13 px, bottom-left) | `byte [ship + 0x1658] != 0`, the same flag `DrawBattleShipPanel` (`0x1402ff2a3`) tests |
| «ЗАРЯД» (14 px, right) | any gun's reload timer `+0x864 > 0` |

The magazine timer is `Part_Tick`'s per-step countdown: `Creature_ResetWeaponReloadTimers`
(`0x140074250`) seeds it with `random * m_weapon_load_time`, `Part_Tick` drains it and adds
`m_weapon_load_amount` rounds when it reaches zero. The gun lists are the two fire groups
(`+0x13a8` LMB, `+0x13c0` RMB, `Link` stride 0x18, part at `+8`), checked as the reset does.

The lamp art is the stock `fire` Animation (`Midground2`, rect `4056,2440,32,32`, hotspot 16,16)
scaled to 13-17 px and drawn **additively** (`0x00`), so it glows inside the ring the frame art
bakes around each lamp; tinted `0xffff6030`.

### 7.5 Traps found in this phase

* **`Media/Tex/*.png` is an atlas slice, at 4096 x 4096.** `Init_HGE` builds a texture-slice array
  from every PNG in that folder; a sprite whose texture came from there reports 4096 x 4096 and its
  rect becomes UV `rect/4096`. A 1060 x 338 PNG dropped in as `Midground6.png` was resampled into
  that box (stretched), so the frame drew as a 4x-magnified crop of its own top-left corner. Ship
  the art on a 4096² atlas with the picture in the corner, or keep it out of `Media/Tex` (the
  engine's static `Post_lamp`/`tv_screen` textures live in `Media/Tex_Extra` for that reason).
* **`hotspot = 0,0` is not honoured**: the parser substitutes the rect's centre.
* **The level-data HUD draws its screens over the art, not behind it.** Panels drawn under an opaque
  frame art are invisible; draw the frame first and the panels on top, sized to fit their windows.
* **Blend state is bound before the vertices are emitted, so the state at flush time decides the
  whole batch.** A `0x10` (additive) lamp drawn into the same `ShaderDefault` batch as the frame
  turned the frame and the needles additive - the "translucent HUD" of the third play check. The
  lamps now get their own `DefaultShader` pass; `example2::log_pass` prints the bound
  `last flags`/`dest blend` of each pass so a regression is visible in the log.
* `Gfx_QuadRenderEx` places the hotspot, not the top-left. Art wanted at a pixel position needs
  `position + scale * hotspot`; the hotspot of the relocated panel is read from the sprite.
* The (now removed) `Engine_ApplyThrustForce` store site was a *mid-function* site with `RSP` 0 mod 16, while
  a function-entry hook needs `SUB RSP,8` (the hf_hitscan rule).
* A sprite's `+0x168` is left at whatever the last draw wrote; the game rewrites the stock panel's
  `0x10` before each blit, so the panel is safe, but every dashboard sprite is set explicitly.

## 8. The layout is config (v1.3.0)

Both cockpits are described by `layout::SmallLayout` / `layout::LargeLayout` in
`Modloader/config/dynamic_hud.json`, so a new cockpit needs no Rust. The renderer only walks the
config: `hud::draw_dial` / `hud::draw_needle` are the two needle paths everywhere (both take the layout's
`needle_art_offset`), `layout::Windows::fit_scale` is the one panel fit, and `example2` no longer
holds a single position.

What stays in code, deliberately:

* **Draw order and the two `DefaultShader` passes.** The frame and the needles go into the opaque
  pass, the ship panels and the additive lamps into the second one; see §4 and §7.5 for why mixing
  them turned the frame translucent. A layout cannot express that, and it should not: it is one
  shared batch state, not a per-gauge property.
* **The order of the four gun gauges is the config's**, but each gauge names its own pool and group
  (`source`, `group`), so a layout can show any arrangement of four - including two gauges on the
  same pool. The pools themselves are read from the game's two fire-group lists (§9.1).
* **The panel composite and the `xray_*` keys**, and the artwork a custom frame needs (the atlas
  recipe in §7.1 - the mod ships `Midground6`, a player's own frame needs its own texture).

Art sizes and the frame's hotspot are **read from the sprite** at runtime (`hud::sprite_hotspot`
`+0x198`, `hud::sprite_size` `+0x188`), which is what makes "point it at any animation" work: the
`.res` already carries the rect and the hotspot, so the config only has to name the animation. The
shipped defaults are `null` there and resolve to the same 530,169 / 273,201 / 32 x 32 the 1.2.0
constants hard-coded.

Sprite names are resolved once through `hud::sprite`, a `Mutex<Vec<(String, Option<usize>)>>`
cache, because `load_sprite` wants a NUL-terminated name and the old code only had `&'static [u8]`
constants. A failed name is cached as `None`, so a broken gauge logs one line and then draws
nothing - the dashboard itself keeps running (only a missing **frame** abandons the draw, since
every other position is relative to it).

The dial maths lives in `layout.rs` and is unit-tested there: `Dial::rotation` and
`GunGauge::rotation` (`start + value * sweep - art_offset`, value clamped to 0..1, NaN reads 0).
`config::Config::sanitised` walks both layouts and replaces only non-finite numbers with that field's
default - no clamps, per the house rule.

## 9. The gun gauges (v1.4.0, ammo rule v1.4.1): magazines, ammo pools and the needle glide

The four `large` gauges under the frame's dials stopped showing the engine bank split (7.3) and show
the ship's guns instead: the two fire groups' **magazines** on the upper row, their **current ammo
pool** on the lower one. Nothing is hooked for this - the guns are read from the creature each frame.

### 9.1 Fields (1.163)

| what | where |
|---|---|
| group 0 (left mouse) / group 1 (right) gun lists | `creature +0x13a8..+0x13b0` / `+0x13c0..+0x13c8`, `Link` stride `0x18`, the gun part at `+8` |
| rounds in the magazine (float) | gun `+0x860` |
| magazine size (int) | `Stats +0x148` (`m_weapon_load_amount`) |
| reload timer | gun `+0x864` |
| one **round**'s reload time | `Stats +0x14c` (`m_weapon_load_time`) / magazine size |
| current ammo index / reserve | gun `+0x850` / `+0x858` |
| the other picked type / reserve | gun `+0x854` / `+0x85c` |
| stats record | `GetStats 0x140281e00` from the part's index at `+0x188` else the engine stats would sum wrong |

Rounds reload **one at a time**: `Part_Tick` seeds the timer with `load_time / magazine` and adds one
round when it reaches zero, draining at `dt * 1.75` for the player's ship and `dt` for everyone else.
So `1 - timer / (load_time / magazine)` is exactly the fraction of the next round that is in the gun,
and the needle can ride the timer instead of stepping when the round lands. The x1.75 is invisible to
the dashboard because it reads the live timer.

**The ammo gauge reads the current pool and nothing else** (v1.4.1): `reserve + loaded` at
`+0x858`/`+0x860` over the largest count that pool has had in this battle. There is deliberately no
"is this special ammo" test. 1.4.0 guessed that the *other* slot (`+0x854`/`+0x85c`) was the special
pool; in the first play check the user's bought shells were the **current** type (index 17) and the
other slot held the free base issue (index 3, 9999 rounds, minted by `InitBattleGunAmmoReserves`), so
the gauge read 9999/9999 as the pool emptied - a full needle. It also had to guess by price
(`AmmoDefList[index] + 0x170`, the flag the pre-combat refund tests), which would misclassify a
custom round with price 0 and needs the `ammo-extended`-replaced table word.

The user's rule is simpler and self-correcting: **whatever ammo the guns are holding, show its pool.**
Plain HE is issued 9999 rounds, so its needle sits at the top of the dial and consumption is not
perceptible; a bought type is a small pool, so every shot visibly walks the needle down. Switching ammo
(`Gun_SwapAmmoCounters` `0x1401b6e00` rotates the two slots) simply changes which pool is shown, which
is what the pilot wants. The capacity is remembered per gun **and ammo index**, so switching back and
forth does not reset the reading.
### 9.2 The needle glide

Every needle (the four ship dials and the four gun gauges) goes through `hud::needle`, one shared
state array of eight slots. `hud::needles_begin_frame` takes **one** clock reading per frame -
`HGE + 0xd68`, the application clock, which freezes when the game is paused - and one `dt` for all
gauges; a per-gauge clock read would let the first gauge eat the frame's whole step (the same trap
`hf_wish_tilt` hit in 0.1.2). The step is `value += (target - value) * (1 - exp(-dt / tau))` with
`tau = needle_smoothing_seconds` (0.1 s), so a step is 63 % done after one tau and 95 % after three,
at any frame rate (tested at 60 and 144 fps).

Snap frames - the first frame, a different player creature, a clock that went backwards or a gap over
30 s (the map between battles) - jump every needle to its target and also clear the remembered ammo
capacities, so nothing from the previous battle glides or lingers.

Since 1.5.0 the glide is a per-gauge switch (`lerp`, optional, default `true`): a gauge with
`lerp: false` draws its target directly. The needle state is still advanced every frame, so turning
the glide back on resumes from the live value instead of jumping.

### 9.3 Intra-shell progress on the round gauges (1.5.0)

`shell_progress` (optional, default `true`) adds the round currently being loaded as the same 0..1
fraction the magazine uses (`1 - timer / round_time`). It applies to both round-based sources:
`"magazine"` (`sum(loaded) / sum(size)`, plus the fraction while loading) and `"ammo"`
(`reserve + loaded` over the largest whole count that pool has had in this battle, plus the fraction).
`false` reads whole rounds only and the needle steps when the round lands.

Play check 2026-12-01: `false` was inert on `"magazine"`, which always added the loading round - the
switch only branched for `"ammo"`. `Group` now carries `magazine_whole` and `value()` honours the flag
for both sources.

For `"ammo"` the capacity is remembered from the **whole** count, so the fraction can never inflate the
dial's full scale; `fraction` clamps the reading to 1.

The one unverified fact is the reserve timing. If `Part_Tick` decrements `+0x858` when the reload
*starts*, `reserve + loaded + loading` is exact. If it decrements when the round *lands*, the
in-flight shell is still in the reserve and the reading is up to one shell high during a reload
(visible on a small bought pool); the alternative numerator is `remaining - 1 + loading`. The play
check settles it - a 20-shell pool that creeps above its rest value and then steps down means the
completion-timed form is the right one.

## 10. v1.5.0: pulsing lamps, no panel text, bigger panels, the target's gauges

### 10.1 The vanilla blinker (`Color_SetPulsingAlpha` `0x14021c720`)

```
int Color_SetPulsingAlpha(uint rgb, float rate)
    a = clamp(round(Math_OscillateSin(rate, 0, 1, 0)), 0, 1)
    return (a * 255) << 24 | (rgb & 0xffffff)
```

`Math_OscillateSin` (`0x140265990`) is `(sin(t*rate + phase) + 1) * 0.5 * (crest - trough) + trough`
on `Xtime_get_ticks`, i.e. wall-clock - the vanilla HUD blinkers keep blinking on a paused frame,
which is the effect being reused. The rounding makes the alpha exactly 0 or 255, so the lamp is
either drawn or skipped; the mod calls the game helper and gates on `argb >> 24`, drawing with the
configured colour. Vanilla rates seen in the binary: `0x14035281c` = 15.0 and `0x1403524dc` = 30.0
(BattleHud markers); the default here is 10.0 (0.63 s cycle).

### 10.2 The panel text (`xray_text`)

`DrawBattleShipPanel` prints its numbers through 14 `CALL Text_DrawSingleLineFormat` (`0x14016f290`)
sites, all 5-byte `e8 rel32`, verified from the program (addresses and bytes in
`hud::PANEL_TEXT_SITES`):

```
0x1402fef0f 0x1402ff17c 0x1402ff345 0x1402ff3e8 0x1402ff5d6 0x1402ff713 0x1402ff83f
0x1402ff96f 0x1402ffb19 0x1402ffc5a 0x1402ffdfe 0x1402fff0a 0x14030007b 0x140300195
```

Each becomes a `skip_trampoline(site + 5)`; the functions that build the strings
(`Text_RightPadInteger`, `Gui_LookupStringByKey`, `Font_SetColor`) keep running, which is why the
panel's state machine stays consistent. Only installed for `dashboard: "large"` - the panels are the
game's own and `small`/`vanilla` show them stock.

### 10.3 The target creature (the lower gauges)

`DrawBattleShipPanel`'s mode test is at `0x1402fe0a7` (`CMP R15D, 3`); mode 3 does
`MOV RDI, [RAX + 0xb00]` at `0x1402fe0b6` where `RAX` is `Profile_GetPlayerCreature(profile, 0)` - so
the ship the enemy panel draws is `*[player_ship + 0xb00]`. That is the pointer the fuel/FSS gauges
read. If it is null the panel returns without drawing (`0x1403002fc`), and the mod reads 0.

| value | field |
|---|---|
| fuel | `m_tele_fuel_total` **f64** `+0x1638` / `m_init_fuel` **f32** `+0x1994` - the same division the panel's FUEL text does (`MOVSD`/`DIVSD` at `0x1402ffa07`) |
| FSS charges | `m_tele_fss_total` `+0x16a8` / `m_tele_fss_capacity` `+0x16ac`, both **f32** (`ADDSS` in `Creature_AccumulatePartStats`, `MOVSS` in the panel at `0x1402fff64`) |

### 10.4 The 15 % oversize

`windows.oversize` (0.15) multiplies `fit_scale`: the screen panel goes 0.4833 -> 0.5558, the player
window 0.6 -> 0.69, both still centred in their rectangles. The panel is 350 x 300, so the screen one
now overflows its 187 x 145 window by a few pixels on each side and lands on the frame art - accepted,
because the text that used to occupy that ring is gone.

### 10.5 The overheat lamp threshold and the player's fuel blinker (v1.6.0)

The overheat lamp used to compare against `engine_temp_max` - the temperature dial's full scale. That
is also where the engine is forced into overheat, and it cools immediately, so the lamp was lit for
exactly one frame. `overheat_lamp_temp` (default `300.0`) is now its own number: the dial keeps its
500 full scale, and the lamp lights while any engine is above 300 (`values.hottest`, the hottest
single engine, so one boiling bank is enough). Both are plain config; nothing is clamped.

The player's fuel dial gained the blinker it never had: `lamps.fuel` at `(403, 196)` - the user's
measurement from the animation's top-left corner, the same origin the dials use - lit while
`m_tele_fuel_total / m_init_fuel` is below 20 %, exactly the rule the target's fuel gauge lamp uses.
It is an ordinary `Lamp`, so it shares the art, colour, pulse and `pulse_rate` of the other blinkers.




## 11. The frames follow the game's language (v1.5.0)

HighFleet stores its UI language in `Config.ini` next to the executable: `CORE_LANGUAGE=1` is
Russian, `CORE_LANGUAGE=0` or no line at all is English. `lang::detect()` reads that file once from
`init` (via `std::env::current_exe()` -> `Config.ini`), keeps the answer in an atomic and logs one
line: `language english (...\Config.ini no CORE_LANGUAGE or 0)`. A missing/unreadable file means
English, so a botched path cannot leave a Russian-only dashboard on an English install.

`hud::sprite` is the only place a name becomes a sprite, so the choice lives there: on an English
install it first asks the media for the localised frame (`ENGLISH_ART`: `avion_main` ->
`avion_main_eng`, `avion_large` -> `avion_large_eng`), the same `_eng` suffix vanilla uses for
`desk_back_eng`, `title_continue_eng` and friends. When that name ships no animation, it falls back
to the requested name and logs `no '<eng>' art; drawing '<name>' instead`. Only the two frames carry
text; the needles, gauges and lamps have no localised variant and are never re-named.

`Media/Tex/Midground6.res` declares `avion_large` and `avion_large_eng` over the same texture (rect
`0,0` and `0,339`, one shared hotspot), so the English frame ships with the mod and the Russian one is
the fallback name. Nothing is re-read per frame - the cache holds the resolved handle - so a language
change applies on the next launch.

## 12. The x-ray bloom (`xray_bloom`, v1.8.0, 2026-12-26)

The pre-release ship overviews had bloom on them; 1.163's ship panels do not. The frame's motion and
aim layers still show the game's own battle bloom, but it never includes the HUD: the two panel blits
(`0x1403090fc` / `0x140309151`) do happen before the bloom call at `0x1403099ce`, yet
`Bloom_RenderChainBattle` (`0x1402f5f20`) builds its blurred inputs from `DAT_14800eed0` / RT
`0x14800eed8`, the world-scene snapshot, and only `ps_final`'s crisp `_base` samples the frame target
(`param_1`). So the panels can be in the crisp base and never in the blur; the mod has to provide the
halo itself.

The mod's bloom is a **blurred additive copy** of each panel sprite, i.e. the same sum the game's
`Bloom_ps ps_final` does (`base + bloom2 + bloom4 + bloom8 + bloom16`, with no bright-pass):

* `hud::bloom_kernel(strength, radius)` builds 50 taps in panel pixels: two separable 5 x 5 binomial
  kernels (`[1,4,6,4,1]/16`, variance = one sample spacing, so the spacing is the Gaussian sigma), the
  tight one at `0.5 * radius` with a `0.45` share and the wide one at `radius` with the `0.55` share.
  The weights sum to `strength`, so `1.0` adds a blurred copy of equal energy.
* `hud::bloom_panel` draws every tap as the same panel sprite with `Gfx_QuadRenderEx` in
  `hud::BLEND_ADDITIVE` (`0x00`: `ps_modulate` with `DestBlend ONE`, bit 4 clear - the §4 trap),
  offset by `tap * draw_scale` and coloured by `grey_colour(weight)` (RGB = alpha = the multiplier;
  `ps_modulate` multiplies the texture by it and additively blends `rgb * alpha`). A tap above white
  is split into several white/partial copies instead of being clamped.
* `large` draws the halo for both panels in its own additive `DefaultShader` pass, then draws the
  crisp panels in an opaque pass (`BLEND_OPAQUE`) on top; the additive lamp pass follows. The
  panels are skipped in the first opaque pass and in the lamp pass while `xray_bloom` is on, in
  both `xray_background` modes. `small` opens an additive pass for the halo before its opaque pass,
  draws the frame, then composites the crisp panel alpha-blended over it (the trampoline skips the
  stock blit when `dashboard == "small"` and `xray_bloom` is on, so the schematic is not drawn
  twice).
* **The halo must sit under the crisp panel, not over it.** Probe 1 drew the additive halo on top
  of the additive panel: `1 + 1 = 2` on every pixel turned the whole schematic white (the hull's
  brightness lift saturates, and the coloured parts clip to white), user report 2026-12-26. With
  the halo first and the panel alpha-blended over it, opaque parts keep their own colour and the
  halo only shows around them (or through a translucent hull, where `(1 - alpha)` lets it bleed),
  so `xray_bloom_strength` can be raised without washing the colours out.
* The radius is in panel pixels and multiplied by the panel draw scale, so the halo keeps its
  proportion to the schematic in both dashboards and in either `large` window.
* `xray_bloom` defaults to `false` (the stock unbloomed panels); `vanilla` installs no hook and
  draws nothing, as always. The keys are `xray_bloom`, `xray_bloom_strength` (1.0) and
  `xray_bloom_radius` (6.0).

## 13. The pre-release part palette (`xray_palette`)

`DrawBattleShipPanel`'s part loop calls `GetPartFlagsWord` (`0x1400457d0` -> `Stats + 0xb0`,
`m_category`) and its colour-selection block at `0x1402fe39c..0x1402fe42f` tests only the low byte
(147 bytes, three `TEST AL` branches): bit 1 (armour) sets white, bit 0 (fuel) sets
`(105, 172, 240)`, bit 4 (ammo) sets yellow, everything else keeps `(51, 50, 45)`. The engine bit
is bit 8 (`0x100`), which `TEST AL` cannot see, so the stock palette has no engine colour; 1.163
also has no colour for guns (`0x20`), crew/generator (`0x800`) or a brighter hull. The pre-release
overviews show those subsystem colours.

`xray_palette: "prerelease"` detours the whole 147-byte block to `hud::panel_palette`: the
trampoline forwards `category = EAX`, `body = RBX` and a pointer to the caller's colour array
(`[RSP+0x38]`, which is `[RSP+0xF8]` inside patchy's preserved call: 7 pushes + 0x88), the
callback writes the RGB floats and `A = 1.0`, then the trampoline jumps straight to the
damage/burning code at `0x1402fe42f`. As the original branches do, coloured parts get
`body + 0x944 = 0` and grey ones `body + 0x98c = 1.0`. Precedence keeps the original tests first
(armour, fuel, ammo), then gun orange `(1.0, 0.60, 0.08)`, engine green `(0.55, 1.0, 0.35)`, crew
pink `(1.0, 0.5, 1.0)`; everything else (hull, blocks, FSS, sensors, ...) gets the lighter cooler
grey `(0.34, 0.35, 0.39)`. Damage and burning are applied by the code after `0x1402fe42f` as
before. Default is `"vanilla"` (no hook); the palette is a property of the panel render, so it
also applies to the `vanilla` dashboard when switched on.

**The brightness lift.** After the colour block, the same loop adds
`min(2 * layer / 40, (1 - min(R,G,B)) / 1.5)` grey to R, G and B (clamped at 1). That is why the
vanilla grey hull gets lighter on upper layers - and why probes 1 and 2 saw the saturated engines,
guns and ammo as pale yellow `(240,255,189)`: adding +0.4 to a green `(0.68,0.97,0.47)` lifts red
and blue to 1.0. `"prerelease"` therefore also overwrites the 33-byte min-channel selection at
`0x1402fe55f..0x1402fe580` (`COMISS`/`JC` chain) with `MOVAPS XMM2,XMM4; MAXSS XMM2,XMM5;
MAXSS XMM2,XMM6` + NOPs: the cap becomes `(1 - max(R,G,B)) / 1.5`, which is zero for every colour
that has a 1.0 channel (all subsystem colours) and unchanged for neutral grey (min == max). The
pre-release palette colours themselves were measured from the user's pre-release screenshots:
white `(0.97,0.97,0.97)`, fuel blue `(0.50,0.74,0.96)`, ammo yellow `(0.98,0.90,0.20)`, guns amber
`(0.95,0.72,0.04)`, engines green `(0.68,0.97,0.47)`, crew/generator pink `(0.97,0.60,0.97)`, hull
grey base `(0.31,0.32,0.33)` (lift gives ~`(140..186)` cool greys).
