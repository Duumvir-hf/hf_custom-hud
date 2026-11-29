# The raw-texture panel look (`xray_skip`) - how it happens

Status: **observed in play 2026-11-29 (v1.1.5, user)**, documented on request. It is a *side effect*
of the backdrop work, treated as a bug for now and as a feature candidate later.
Related: `docs/DESIGN.md` section 7.2, `NEXTCHATMESSAGE.md` section 4b.

## What the user sees

With `xray_skip` at its default (`"both"`, i.e. both in-panel composite draws switched off), the ship
panels inside the `large` dashboard's windows draw **the ship's real part textures** - the metal hull,
the module faces, the colours - plus the **red damage overlay**, instead of the vanilla x-ray look
where only bumpmaps show and every part reads as a flat coloured silhouette.

In the user's words (2026-11-29): "the overview screens do not apply the x-ray effect. now they just
show the effect-less parts with their textures (when in vanilla, the x-ray only used their bumpmaps).
this is a VERY neat effect, as it combines the raw texture and the red damage overlay."

## Why

`DrawBattleShipPanel` (`0x1402fde80`, 1.163) renders one 350 x 300 panel per call and composites it
**through its own draws**, not only through the caller's blit. Two of those draws are the ones the mod
now skips:

| # | site | call | position in the render |
|---|---|---|---|
| pre | `0x1402fe1e0` | `D3DEngine_DrawVertices1(engine, [0x143a13980], panel_surface, 0, 0)` | after the projection is set, **before** the schematic loop |
| post | `0x140300323` | `D3DEngine_DrawVertices1ToTarget(engine, panel_surface, 0, true)` | after the text, **before** `DrawNoiseHudOverlay` |

* `D3DEngine_DrawVertices1(engine, target, src, arg4, flag)` submits the one full-screen vertex that
  lives at `src + 0x58` into `target` (`D3DEngine_SubmitVertices`), i.e. it re-draws a surface/quad
  over the whole target. `[0x143a13980]` is one of the objects `Init_HGE` builds early (the
  `R8+0x248..0x268` block) and the panel also calls `[0x143a13980] + 0x80` to set the projection.
* `D3DEngine_DrawVertices1ToTarget(engine, src, state, resize)` does the same through the engine's
  `ShaderDefault` instance at `engine + 0x228`, resizing it to the surface first.

Between them, these passes turn the panel's accumulated content (parts drawn at panel zoom with their
**real textures**, plus the red damage tint) into the **x-ray/bumpmap look** the game shows. Skipping
them leaves the raw render standing - which is exactly the look the user likes. So the x-ray look is
not a property of the part sprites: it is a *post pass over the finished panel*.

The post pass is the likely x-ray source (it runs last, after the parts and the text). `xray_skip`
therefore has four values, and it applies to **every dashboard, `vanilla` included** - it changes how
the game draws its own ship panels, so it is not a `large`-only effect:

| `xray_skip` | skips | result |
|---|---|---|
| `"none"` (default) | neither | the game's own rendering, x-ray look intact |
| `"pre"` | pre only | untested in play |
| `"post"` | post only | untested in play |
| `"both"` | pre + post | raw part textures + red damage overlay, no x-ray look |

**Observed in play:** 1.1.5 skipped both and produced the raw-texture look, so at least one of the two
draws is required for the x-ray look, and the raw look needs *both* gone. The single values were never
checked against a screenshot - they stay as an experiment, not as a shipped mode.

Correction (2026-11-29, user): a **freshly spawned enemy appearing inside the target window for ~1-2
seconds is vanilla behaviour**, not caused by these passes. An earlier revision of this file claimed
the pre draw "copies the screen" into the panel; that was inferred from the spawn symptom and is
wrong.

Skipping the post pass also removes the panel's last composite of the frame, which is why the panels
still appear: the dashboard draws the panel sprite itself (the `large` trampoline skips the stock
blits at `0x1403090fc` / `0x140309151` and draws both panels into the frame's windows).

## If this becomes a feature

* The look is "the game's own panel render, without its post pass" - no new art, no new shader, no
  config beyond the switch.
* It needs the panel's colour target to be cleared each frame (v1.1.4, entry hook at `0x1402fde80`,
  seven bytes `48 8b c4` + `48 89 58 18`, resume `0x1402fde87`), otherwise the raw parts accumulate.
* The red damage overlay comes from the panel's own part palette (`hp/hp_max` scaling), so it needs no
  work of ours.
* Name it something neutral (`raw_textures`?) rather than tying it to `xray_skip`, which describes the
  implementation, not the effect.
