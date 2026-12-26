# Changelog

## 1.9.0 - 2026-12-26 - pre-release part palette

New `xray_palette` option (`"vanilla"` by default): `"prerelease"` recreates the pre-release
overview's subsystem colours in the 1.163 ship panels.

* `xray_palette: "prerelease"` detours the part-colour block of `DrawBattleShipPanel` and paints:
  armour white, fuel sky blue, ammo warm yellow, guns amber/orange, engines green, crew quarters
  and generators pink, and the hull and other parts a lighter neutral grey - colours measured from
  the pre-release overview. `"vanilla"` leaves the game's own palette untouched (no hook).
* It also replaces the panel's layer brightness-lift channel pick (`min` to `max`), so the grey
  hull keeps its upper-layer brightening while saturated subsystem colours are not washed to pale
  yellow. The engine category (bit 8) has no colour in the stock 1.163 palette at all.

65 tests. DLL `51A2108CFEE421FCCD0994819186AE05919769B21113CF6867E5BC4A4E8F3398` (563 712 B),
shipped config `B710DACDD075376490B2F7D5B5F250E79D30B3656DE3EA16AAB1825DCC691545` (adds
`xray_palette: "vanilla"`).

## 1.8.0 - 2026-12-26 - x-ray bloom

The pre-release ship overviews had bloom; the 1.163 x-ray panels do not, because the game's battle
bloom chain blurs only the world scene and never the HUD. New `xray_bloom` option (`false` by
default) draws a pre-release-style bloom halo around the ship-panel sprites on both `small` and
`large`: a blurred additive halo under the crisp panel, so the schematic keeps its own colours and
the glow shows around it (and through the translucent hull).

* `xray_bloom`: `true` enables the halo (`false` is the stock unbloomed look).
* `xray_bloom_strength` (default `1.0`): how bright the halo is, as a multiple of the panel image.
* `xray_bloom_radius` (default `6.0`): how soft the halo is, in panel pixels (the 350 x 300
  schematic space); it scales with the panel at any window size.

No new hooks: the halo is drawn in `DefaultShader` passes around the existing ones (`large`:
halo, crisp panels opaque, lamps; `small`: halo, then the opaque frame with the crisp panel
alpha-blended over it). 61 tests. DLL
`94B8928FBA6C0AD5C9858BF3822CBB842EF6EFD2F9EF027FF717B781231838A6` (557 568 B), shipped config
`CDF5572E810929C2F6CA368DE68D18BAB486B22FFD6ADE90168FD1F1EDEF1781`.

## 1.7.1 - 2026-12-02

**Art only.** `Midground6.png` was re-exported (the user's further edits to the two frames; the `.res`
and both rects/hotspots are unchanged), so the DLL differs only in its version string.

* `Midground6.png` 1 411 842 B, `E0A7CC14D7F3DAD5D037D75D7BEE058780FAD60B94E3B498DF9AAF413728CEE7`
  (1.7.0 was 1 410 505 B, `8BB06321…3CAE336`). `Midground6.res` unchanged
  (`B5CB9679…0E57880`).
* DLL `361419F543962C351A3FC63A72B375B283C7C096D2EE4496C9C8E4575A351E0E` (550 912 B), 57 tests,
  config unchanged (`0DA9DE34…418BA94D`).

## 1.7.0 - 2026-12-01

**The English frame ships.** `Midground6` now carries both `large` frames - the Russian `avion_large`
at `rect 0,0,1060,338` and `avion_large_eng` at `0,339` - in the same 4096 x 4096 atlas, so an English
install (see 1.6.0's language detection) draws a fully English cockpit instead of falling back to the
Russian art. No code change beyond the version string; the DLL is otherwise 1.6.0.

* `Midground6.res`: **`example2_panel` is gone** - the pre-1.5.0 alias is replaced by
  `avion_large` (the default `large.frame.sprite`) + `avion_large_eng`. A hand-written config naming
  `example2_panel` must switch to `avion_large`.
* The PNG grew to 1 410 505 B (two frames stacked in the top-left corner of the 4096² canvas).
* Artifacts: 57 tests, DLL
  `EEDF5CE4011A047BC54C9729298C8D92A309FAE7127E6EA9B5A1A21E0736595E` (550 912 B), shipped config
  unchanged (`0DA9DE34…418BA94D`), `Midground6.png` `8BB06321…4CAE336`,
  `Midground6.res` `B5CB9679…0E57880`.

## 1.6.0 - 2026-12-01

**Two fixes from a play check: the player's fuel dial gets its own low-fuel blinker, and the
overheat blinker leaves the dial's full scale.** No behaviour change to the gauges themselves.

* **The player's fuel dial has a blinker.** `large.lamps.fuel` (default on) at `(403, 196)`, centred
  under the `MW` dial, drawn with the same lamp art/colour/pulse as the rest. It lights while your
  own fuel (`m_tele_fuel_total / m_init_fuel`) is below 20 %, the rule the target's fuel gauge
  already used. Config: `{ "draw": true, "at": [403, 196], "size": 13 }`.
* **The overheat blinker lights at 300, not at the dial's full scale.** New top-level
  `overheat_lamp_temp` (default `300.0`); `engine_temp_max` stays the temperature dial's full scale.
  At `engine_temp_max` the engine is already forced into overheat and cools on its next tick, so the
  lamp only ever showed for a single frame - the 300 threshold keeps it lit while the engine is
  actually hot. The lamp still reads the **hottest** engine, so it also catches a single boiling
  bank.
* Artifacts: 57 tests, DLL
  `47E188AA6B1A5BF46D6EBEACA8395ACE4545EEF38C7BD857327860819FC97C1C` (550 912 B), shipped config
  `0DA9DE3434C412D60E09C4709B3F61E6B6D8EA7D880C2BAB0D2DC09D418BA94D`. Installed in the test build.

## 1.5.0 - 2026-11-30

**The four changes asked for on 2026-11-30 - blinkers pulse, the right-most blinker is gone, the x-ray
panels lose their text and grow 15 %, and the lower gauge pair becomes the target's fuel and FSS
charges - plus two gauge switches: per-gauge `lerp`, and `shell_progress` for the round gauges.**
Verified in play 2026-12-01 except the `shell_progress: false` fix, which that check found and which
is new in the rebuilt DLL.

* **A. Lit lamps blink.** `hud::blink_colour` calls the game's own `Color_SetPulsingAlpha`
  (`0x14021c720`), which is the missile-warning blinker's effect: it rounds its sine to alpha 0 or
  255, so a lamp is either drawn or not - never faded. Every lit blinker uses it (the four gauge
  lamps, the overheat and fire lamps, «ЗАРЯД»), one implementation in `example2::draw`. New
  `lamps.pulse` (default `true`) and `lamps.pulse_rate` (default `10.0` rad/s = 0.63 s cycle; the
  vanilla HUD uses 15 and 30).
* **B. The right-most blinker is removed.** That is the «ЗАРЯД» lamp at `(934, 136)`, the reload tell
  at the far right of the frame - `lamps.charge.draw` now defaults to `false` (the key still exists;
  `true` brings it back).
* **C1. No text on the x-ray panels** (`xray_text`, default `true`): the 14 `Text_DrawSingleLineFormat`
  calls inside `DrawBattleShipPanel` are skipped with the same `skip_trampoline` recipe as the
  `xray_skip` composites, so both windows show only their schematics. The string-building calls stay,
  so the panel's own state machine is untouched. All 14 sites are byte-verified first; a mismatch
  leaves the text alone and keeps the dashboard.
* **C2. The panels are 15 % bigger** (`large.windows.oversize`, default `0.15`): the drawn 350 x 300
  panel is `fit_scale x 1.15` (0.483 -> 0.556 screen, 0.6 -> 0.69 player window), centred as before,
  so it spills a little onto the frame art. The window rectangles and the artwork are unchanged.
* **D. The lower gauge pair = the target's fuel and FSS charges** (`source: "fuel"` / `"fss"`):
  `m_tele_fuel_total / m_init_fuel` and `m_tele_fss_total / m_tele_fss_capacity` of the creature
  `DrawBattleShipPanel`'s mode 3 draws - `*[player_ship + 0xb00]` (verified at `0x1402fe0b6`) - which
  is exactly what the panel text used to print. Both read 0 and their blinkers stay dark when there
  is no target. `source: "ammo"` and its reading code remain for players who want the old pair.
* **E. Every gauge's glide is a switch** (`lerp`, optional, default `true`): `false` draws the target
  itself instead of the 0.1 s glide, on the four ship dials and the four gauges alike. The glide state
  keeps advancing either way, so flipping it back on resumes from the live value.
* **F. The round gauges can count the round being loaded** (`shell_progress`, optional, default
  `true`, `source: "magazine"` and `"ammo"`): the needle creeps with the reload (`1 - timer /
  round_time`) instead of stepping when the round lands; `false` counts whole rounds only. For
  `"ammo"` the pool becomes `reserve + loaded + fraction`, and the capacity stays the largest whole
  count, so the fraction never inflates full scale. **Play check 2026-12-01:** the creeping reading
  was confirmed, but `false` changed nothing - the magazine source always counted the loading round
  and ignored the switch. Fixed: `Group` carries `magazine_whole` and `value()` honours the flag for
  both round-based sources. **Still open:** with `"ammo"`, if the game keeps the in-flight round in
  the reserve until it lands, the needle reads up to one round high during a reload (visible on a
  small bought pool); the alternative formula is `remaining - 1 + loading`.
* Verified in play 2026-12-01 (user): A (lamps blink), B («ЗАРЯД» absent), C1 (no text on either
  x-ray), C2 (size), D (no target = both needles fully left, a target shows its fuel % and FSS
  charges), E (lerp off snaps), F (creep confirmed; `false` was inert and is fixed above).
* **G. The frames follow the game's language.** `lang::detect()` reads `CORE_LANGUAGE` from
  `Config.ini` next to the executable once at startup (`1` = Russian, `0` or absent = English, which
  is also the fallback when the file cannot be read or the value is anything else). On an English
  install `hud::sprite` asks for the localised frame first - `avion_main_eng`, `avion_large_eng`,
  the same `_eng` suffix the game uses for `desk_back_eng`/`title_continue_eng` - and falls back to
  the Russian name when that art is missing (one info line: `no 'avion_large_eng' art; drawing
  'avion_large' instead`). Only the frames carry text, so needles/gauges/lamps are untouched. The
  language is read once and the sprite handles are cached, so a switch applies on the next launch.
  The `large` frame animation is now `avion_large` (`example2_panel` stays in `Midground6.res` as the
  old alias, so a pre-1.5.0 config keeps drawing).
* Rebuilt 2026-12-01 with G and the F fix: 57 tests, DLL
  `CA5A5D51EECA2787AA2359F79E12B51063704BBC9AF6684FCEDD720C5EA65DD1` (547 840 B), shipped config
  regenerated from the defaults (same keys as above).
* **D layout reorder** (same day, user request): the two magazines stack in the left column and the
  target's fuel/FSS in the right (`602,162` = fuel, `494,228` = magazine group 1), each lamp moved
  with its gauge and still follows its own rule. Config-only; `GunDials::default`, the shipped
  template and the test install all match. DLL
  `C529EECF695A983FF5CB2874C731E56B3EDDD5F43BA96E08AD629C6E66083DD4` (547 840 B, 57 tests).
* Tests: 54 (was 50) - the 14 text sites decode to `Text_DrawSingleLineFormat`, the 15 % scales, the
  new defaults, the blinker's lit/off rule, and the optional `lerp`/`shell_progress` keys.
* Built 2026-11-30: 54 tests, `cargo fmt` clean, DLL
  `592CC13EBE44B83F6928A09606EF14DAE4F0ACD8AE3C52876EE3CE9C75D4F786` (535 040 B), shipped config
  `33EC7C6B7F76B1E5E67348F3C2998FE44239FF5079D03707C8338D3272694048`. Installed in the test build
  (`large`, `xray_text: false`, verbose).
* Rebuilt 2026-12-01 with the `shell_progress: false` fix (magazine source): 54 tests, DLL
  `2616230684E627CCE94271C57F69384AB409E533C6BC99CD0EF0F33D04D45C8A` (535 040 B), same shipped
  config. Installed in the test build (`large`, `xray_text: false`, `lerp: false`, verbose).

## 1.4.1 - 2026-11-29

**The lower pair of gun gauges now shows the current ammo pool, with no attempt to classify the ammo.**
Fixes the 1.4.0 gauge reading "full" while a bought pool was being fired.

* **What 1.4.0 got wrong:** it assumed the gun's *other* ammo slot (`+0x854`/`+0x85c`) was the special
  pool. In the first play check the bought shells were the **current** type (`+0x850` = 17) while the
  other slot held the free base issue (`+0x854` = 3, **9999** rounds minted by
  `InitBattleGunAmmoReserves`), so the gauge read 9999/9999 as the real pool emptied.
* **The rule now** (user's): show whatever ammo the guns are holding - `reserve + loaded` at
  `+0x858`/`+0x860` - over the largest count that pool has had in this battle. Plain HE is issued 9999
  rounds, so its needle sits at the top of the dial and consumption is not perceptible; a bought type
  is a small pool, so every shot walks the needle down. Switching ammo simply changes which pool is
  shown, and the capacity is remembered per gun **and ammo index**, so switching back does not reset it.
* **`source` renamed** `"special"` -> `"ammo"` (the ammo table/price code added while investigating is
  gone again). The blinker under an ammo gauge still lights below 20 %.
* Per-gun verbose log is now two lines: `current ammo index N: X left of Y issued`, then the magazine
  line (size, loaded, timers), so a wrong field is visible in one battle.
* Built 2026-11-29: 50 tests, `cargo fmt` clean, DLL
  `589C57689998C39AAF54F2794F914B6E17479F1E23EAA12C093F8D295512265C` (523 264 B), shipped config
  `FA0F37B5C2D762071EE99F45BADEF834EA3F5B9D3753CB70F09D58DEBB293AA4`. Installed in the test build
  (`large`, verbose).
* **Released 2026-11-30** as `hf_custom-hud` in
  https://github.com/Duumvir-hf/hf_custom-hud (MIT, tag `v1.4.1`, zip `hf_custom-hud-v1.4.1.zip`).
  Play verdict before the release: "seems to work jankily, but it's good enough, don't change it" -
  the ammo needle is not smoothed the way the user would like while the game rotates the pools, and
  he chose to ship as is instead of tuning it further.

## 1.4.0 - 2026-11-29

**The four `large` gauges under the frame stop showing the engine bank split and show the ship's guns
instead; every needle now glides on a 0.1 s smoothing.** Not verified in play yet.

* **Upper pair = the two fire groups' magazines** (left mouse button, right mouse button): rounds
  loaded over the magazine size, read from the group's gun list (`+0x13a8` / `+0x13c0`), the loaded
  count `+0x860` and the magazine size `Stats +0x148`. `-90°` is empty, `+90°` full. The needle also
  shows the round being loaded: the reload timer (`+0x864`) over one round's `load_time / magazine`
  is exactly the fraction of the next round that is in the gun, so a burst empties the dial and the
  reload climbs it back instead of stepping.
* **Lower pair = the two groups' special ammo**: the gun's second ammo type (`+0x854`) and its reserve
  (`+0x85c`, the pool the pre-combat `AMMO_SELECT2` picker funds), over what that pool held when the
  battle started. A group whose two ammo slots hold the same round has no special ammo and sits
  pinned left. The list is summed per group, so several guns of different types still mean one gauge.
* **Blinkers:** the one under a magazine gauge lights while that group is reloading, the one under a
  special gauge while the pool is below 20 %.
* **`needle_smoothing_seconds`** (default `0.1`): every needle, the four ship dials included, moves
  through one shared helper, `value += (target - value) * (1 - exp(-dt / tau))`, on the game clock
  (frozen by pause). One clock reading per frame, so the first gauge cannot eat the step. `0` snaps.
* **The two `Engine_ApplyThrustForce` detours are gone**, along with the thrust-block recording, its
  statics and their tests: the mod now patches nothing but the battle panel blits. The RASHOD dial
  keeps reading the bank totals, which never needed a hook.
* Config: `large.engine_dials` is replaced by `large.gun_dials` (`draw`, `lamp_size`, four `gauges`
  with `draw`/`source`/`group`/geometry/`lamp`). Old configs fall back to the defaults for the
  missing section; the shipped template documents the new one.
* Tests: 49 (was 41) - the reload-progress fractions (0/25/50/100 %), the per-round load time,
  the special-capacity memory, and the glide converging identically at 60 and 144 fps.
* Built 2026-11-29: `cargo fmt` clean, DLL
  `4CF5AC002F6F1FC19C0A8C951854A28D37AEAA3ACAD4D2E626356863D36376D0` (523 264 B), shipped config
  `8B71DEDFB4380517995492B25762F98D2855FAA67205B70EF8F52C2B6DC5F63E`. Installed in the test build
  (`dashboard: "large"`, `verbose_logging: true`, per-gun readings logged once).

## 1.3.0 - 2026-11-29

**Every gauge is now a config value: a whole cockpit can be built from `dynamic_hud.json` alone, with
no Rust and no rebuild.** The defaults are the 1.2.0 numbers, so an untouched config draws exactly
what it drew before.

* **New `small` and `large` sections** describe both dashboards completely: the frame sprite (and
  whether it is drawn), its position, its screen cut-out / the ship-panel windows, every dial's pivot
  and needle sweep and needle sprite and scale, the four engine dials and their blinkers, and the
  lamps with their sprite, art size and colour.
* **Art sizes are read from the sprite** (`+0x188`/`+0x18c`) and **the frame's hotspot from the art
  itself** (`+0x198`/`+0x19c`), so `hotspot` and `lamps.art_size` can stay `null` and any frame or
  lamp art works - no matching constant.
* **`draw` per gauge**: frame, all four dials, the engine-dial group and each of its four dials, and
  each lamp. A layout can be a subset of the shipped one.
* **Sprite names are read at runtime** and cached (`avion_arrow_01..09`, `fire`, `avion_main`,
  `example2_panel`, ...); a wrong name logs once and skips only that gauge instead of disabling the
  whole dashboard.
* **A dial object has to be complete**, and unknown keys inside a layout are rejected: a typo is a
  parse error with the offending key in the log (the mod then keeps the defaults) instead of a
  silently invisible gauge. Numbers are still taken as written - only a non-finite value falls back.
* Internal only: the needle maths (`dial.rotation`, `engine_dials.angle`), the panel fit and the
  colour parser moved into the new `layout.rs` with 13 tests. No hook, byte or draw-order change.
* Built 2026-11-29: 41 tests, `cargo fmt` clean, DLL
  `AADEA781E8B829EF0DB937F05AF0D68709453C6E4CB164B21E2980D6B5735756` (503 808 B), shipped config
  `80AB4B346614F74B22A8539CDC6C64813A6262A5B7A35E5B9B5CADBC0FFF3211`.
* **Verified in play (2026-11-29):** with `large.dials.thrust.x = 94` instead of `74`, the user saw
  the РАСХОД needle moved to the right as the config asked - so the layout really comes from the
  file. The test value is restored in the test install; the shipped default never left `74`.
  Not yet checked on screen: whether `74` itself is exactly on the art's centre mark (see below).

## 1.2.0 - 2026-11-29

**The x-ray windows no longer cover the frame art.** Verified in play: "the panels are now gone".

* **The backdrop was the game's own clear.** `D3DEngine_SetVertexColor` (`0x1400837a0`) is really
  `D3DEngine_ClearTarget(engine, target, argb)` - it calls
  `ID3D11DeviceContext::ClearRenderTargetView` (vtable `+0x190`, three above the
  `ClearDepthStencilView` that `Gfx_ClearDepthBuffer` uses) with the view at `target + 0x58`.
  `DrawBattleShipPanel` calls it once at its entry with `0xff323c3c` - the blue-grey plate, which is
  why it measured `(50, 60, 60)` with every atlas blank and why no draw, composite, noise layer or
  stale-target theory ever matched: it is a clear, not a draw.
* **The fix is four bytes:** the immediate of `MOV R8D, 0xff323c3c` at `0x1402fdffd` becomes zero, so
  the panel is cleared to transparent black and its target holds only the schematic and the text.
  Verified against the binary, applied after the full six-byte instruction matches, retried while the
  Steam build unpacks.
* **`xray_clear`** (`large` only, default `"transparent"`): `"vanilla"` leaves the game's dark plate.
* **Deleted:** the 1.1.4 draw-based clear and the 1.1.10/1.1.11 `ClearRenderTargetView` code - wrong
  view offset (`+8` instead of `+0x58`) and, worse, the wrong object: the device context is at
  `engine + 0x20`, while reading `HGE + 0x20` lands on the `ID3D11Device` at `engine + 0x18` and
  crashed the game in 1.1.10. The mod now makes no Direct3D calls at all.
* **`probe_draws`** (default `false`): the 1.1.8/1.1.9 draw diagnostics moved behind their own key, so
  a normal `verbose_logging` run installs no extra hooks instead of two hot renderer functions.
  They are what proved "no draw paints the plate" and stay available for the next hunt.

## 1.1.12 - 2026-11-29

The panel's backdrop is the game's own `ClearRenderTargetView` of the panel target, so the mod stops
clearing anything itself and repoints that clear's colour instead (the mechanics are described under
1.2.0). This entry was never played on its own: 1.2.0 is the build that was verified.

## 1.1.11 - 2026-11-29

Fixes the 1.1.10 crash before it was ever played safely: the clear used the device, not the device
context. Superseded by 1.1.12/1.2.0.

## 1.1.10 - 2026-11-29

**Crashed on entering battle** (user report). It called `ClearRenderTargetView` on the
`ID3D11Device` instead of the device context (see 1.2.0), with the view read from `surface + 8`
instead of `surface + 0x58`.

## 1.1.9 - 2026-11-29

The panel's target is cleared **for real** this time, through Direct3D.

* **The 1.1.9 play log closes the case:** inside a live panel render the only draws are the panel's
  clear, its `pre` composite and the part markers (`art 70x70` / `100x100`, `blend 0x6`) - **no quad
  and no one-vertex draw paints a plate**. Since `xray_skip: "all"` still showed the backdrop while
  no composite drew a panel to the screen at all, the backdrop is simply **stale content in the
  panel's render target**: the 1.1.4 clear never took effect.
* **Why it never worked:** it drew the surface's own quad with a `ZERO`/`ZERO` blend descriptor and
  relied on the panel's target being the currently bound one; `Render_SetRasterizerState`
  (`0x1400863c0`) also early-returns when the six blend fields it caches look unchanged. Either way
  nothing was written.
* **The fix:** `ID3D11DeviceContext::ClearRenderTargetView`. `Gfx_ClearDepthBuffer` (`0x140083760`)
  calls `context->ClearDepthStencilView(hge + 0x20 context, target + 8 view, ...)`, so the context is
  at `HGE + 0x20`, a target record keeps its view at `+8`, and `ClearRenderTargetView` is the slot
  three above `ClearDepthStencilView` (`0x190` vs `0x1a8`). The panel is cleared to transparent black
  at its entry; the game then draws only the schematic and the text into it.
* **Safety:** the view pointer is only used when it and its vtable are readable, 8-byte aligned,
  outside the game image and in the same module as the depth record's view (the one the game clears
  itself). Otherwise the old draw-based clear runs instead, and a play log line names the view it
  used.

## 1.1.9 - 2026-11-29

The probe now looks at a real battle instead of the pre-battle screen, and `xray_skip: "all"` is
documented as a dead end.

* **Play check of 1.1.8 (user, 2026-11-29):** with `xray_skip: "all"` the panels show their **raw part
  textures plus the damage overlay** and the **backdrop is still there**, and the panel text
  (`TADS`, the expendables, `FUEL`, `EVAC`, `FSS`) ends up **tiny in the target's top-left corner**.
  Two conclusions: the backdrop is *inside* the panel's render target (with every composite skipped,
  nothing draws a panel to the screen any more, yet our own composite still shows the plate), and
  **`mid` must never be skipped** - it also sets the coordinate space the panel's own text is drawn
  in. `"all"` therefore stays a diagnostic value, not a fix; the shipped default is still `"none"`.
* **The 1.1.8 probe proved three things** (log `Highfleetcracked_2026-11-29_08-13-00.log`): the noise
  gate is called with `350 x 300` and nothing else, so 1.1.3's skip really is the ship panel; our own
  clear runs as the first draw of every panel render (`DrawVertices1ToTarget(engine, surface, 0)`);
  and the one-vertex draws right after a panel are the panel's clear, the sky layers and the panel
  text - no colour plate among them.
* **Probe fixed:** the 300-line budget was exhausted by `art 1300x236` sky quads in the pre-battle
  screen, so nothing from a battle was logged. The window now opens on the first ship-panel render
  **after frame 90** (for two panels), logs the **first 25 quads whatever their size** (a plate drawn
  from a small stretched sprite still shows) and then only quads whose artwork is at least 100 px a
  side, 120 lines per window.

## 1.1.8 - 2026-11-29

The third composite is reachable, and the panels' backdrop gets a diagnostic instead of a guess.

* **`xray_skip` gained `"mid"` and `"all"`.** `DrawBattleShipPanel` has **three** full-panel
  composites, not two: `pre` (`DrawVertices1` with the screen-rect shader), `mid`
  (`DrawVertices1ToTarget`, right after the part loop - the one a normal battle actually runs) and
  `post` (the same call on the *empty-profile* branch, i.e. dead code in a real battle). Skipping
  `pre` + `post` therefore never touched the composite of a real battle; `"all"` does. `"both"` keeps
  its old meaning (`pre` + `post`).
* **The engine facts behind those three calls are corrected in `docs/DESIGN.md`:** `SubmitVertices`'s
  second argument is the **shader**, not a render target, so `0x143a13980` is a screen-rect *shader*
  and `engine + 0x228` really is `ShaderDefault` (as the dashboard's `begin()` already assumed). The
  three calls are one-vertex submissions the shader expands over its own rect; none of them draws a
  coloured plate.
* **`verbose_logging` now installs a diagnostic** (non-fatal: a failed probe logs a warning and the
  dashboard still runs):
  * every sprite safe to be a full-panel plate - artwork at least 150 px on a side - is logged with
    its position, artwork size and blend byte (hooked at `Gfx_QuadSetGeometry` `0x1401720e0`, the one
    geometry builder both `Gfx_QuadRenderEx` and the panel's part markers go through);
  * the **one-vertex** draws of `0x1400834e0` / `0x1400835a0` are logged, but only for the dozen
    draws right after a ship panel starts rendering, so the panel's own composites are visible in the
    log instead of every overlay in the renderer;
  * the noise gate logs each distinct `(width, height)` it is called with, once, which proves which
    calls the 1.1.3 skip really sees.

## 1.1.7 - 2026-11-29

`xray_skip` covers every dashboard, and it is off by default.

* The key now **applies to `small` and `vanilla` as well as `large`**: it patches the ship panel's own
  two in-panel composite draws, which are not dashboard-specific. With `dashboard: "vanilla"` and a
  non-`none` value the mod installs *only* those two patches and draws nothing.
* Default is **`"none"`** - the game's own rendering, no skipped draws, x-ray look intact.
* `"both"` is what produced 1.1.5's raw-texture + damage-overlay look; the single values stay as the
  experiment they were (see `docs/xray-raw-textures.md`).
* The freshly-spawned enemy appearing inside the target window for a second or two is **vanilla
  behaviour**, not something this mod does - the earlier note that the pre draw "copies the screen"
  was wrong and is corrected in the docs.

## 1.1.6 - 2026-11-29

The panel's two in-panel composite draws become a switch, because they are what decides the panel's
look.

* **`xray_skip`** (`large` only): `"pre"` (default), `"post"`, `"both"` or `"none"` - which of the
  panel's own two composite draws stay switched off. Skipping the **post** pass drops the x-ray look
  and leaves the parts with their raw textures plus the red damage overlay; that look is documented in
  `docs/xray-raw-textures.md` (it is a bug for now, a feature candidate later). The default skips only
  the **pre** pass, which is the one that copies the screen - the frame as it stood, background and
  any enemy in view - into the panel's target.
* The dead-target window fix from 1.1.5 stays.

## 1.1.5 - 2026-11-29

Two fixes for the x-ray windows.

* **The backdrop is the screen.** A freshly spawned enemy appearing inside the target window, "as it
  is in the world, with raw part textures and a bit of its surroundings", identified it: inside
  `DrawBattleShipPanel` the panel's own surface is drawn over the whole target twice - `CALL
  D3DEngine_DrawVertices1` at `0x1402fe1e0` and `CALL D3DEngine_DrawVertices1ToTarget` at
  `0x140300323` - and what the target held at that moment is the frame, so the panel's "backdrop" is a
  copy of the screen. The dashboard composites the panel itself, so both calls are now skipped when
  `xray_background` is `false`; the panel's target is still cleared at the function's entry.
* **A dead target no longer keeps its window.** The target panel's blit only runs while the battle has
  a target, and the dashboard kept drawing the last recorded sprite forever, so a destroyed target
  stayed in the frame. Recorded sprites now expire after two frames, and the window empties exactly
  when vanilla's bottom-right panel would.

## 1.1.4 - 2026-11-29

The x-ray windows lose their backdrop for real this time: the panels' render target is cleared.

* `DrawBattleShipPanel` never clears its 350 x 300 colour target, and its first act is to draw that
  target back over itself, so the first content a panel ever had stayed there for the whole battle -
  which is the plate the windows showed (it survived 1.1.3's noise removal, which only proves it is
  not the noise layer).
* The mod now detours the function's entry (`0x1402fde80`, seven bytes: `MOV RAX,RSP` +
  `MOV [RAX+0x18],RBX`, resume `0x1402fde87`) and clears the target to transparent black before the
  game draws anything: it copies the engine's blend descriptor, rewrites `SrcBlend`/`DestBlend`/
  `SrcBlendAlpha`/`DestBlendAlpha` to `D3D11_BLEND_ZERO`, applies it with the engine's own applier
  (`0x1400863c0`), draws the surface's own quad over the whole target
  (`D3DEngine_DrawVertices1ToTarget` `0x1400835a0`) and restores the descriptor. No raw D3D vtable
  slot is involved.
* `SUB RSP,8` around the `preserved_call`, because a function entry is 8 mod 16.

## 1.1.3 - 2026-11-29

The x-ray windows lose their backdrop and their scanlines: they now show the ship schematic and its
text over the frame art, nothing else.

* `DrawNoiseHudOverlay` (`0x1402f7f00`) paints the panel's own backdrop: `noise_01` (a 350 x 315
  plate, the whole panel) plus `noise_strip_01/02/03` - the scanlines. Its first seven prologue bytes
  (`MOV RAX,RSP` + `MOV [RAX+8],RBX`, resume `0x1402f7f07`) are now a trampoline that asks a gate
  with the call's `(width, height)`: the ship panel's own call (height 300) returns straight to the
  caller, everything else - the map screen's `displayShortage` call, height 197 - runs the original.
* Verified on the way: those scanlines are **atlas sprites**, not a shader (`Media/Tex/Midground4`
  rect `3,3765,350,315` plus the `noise_strip_*` strips in `Midground1`/`Midground4`, all dark blue
  at 8-12 % alpha). The panel path draws them through `ShaderDefault` with no extra shader stage.
* Installed only in `large` mode and only while `xray_background` is `false`; `true` keeps the
  vanilla panel, noise included.

## 1.1.2 - 2026-11-29

**The translucent HUD is fixed** - the frame (and, with 1.1.1, the panels) was never being alpha
blended: one quad per transition was drawn with the engine's *screen* blend.

* `Render_SetBlendState` (`0x140086500`) treats **bit 4** of a sprite's blend byte as a latch, not as
  a mode: when a quad asks for bit 4 and the previous quad did not, it saves the blend descriptor,
  binds a special `SrcBlend INV_DEST_COLOR / DestBlend ONE` variant (i.e. `dst + src*(1-dst)`) and
  writes it into the live descriptor; only the *next* call restores the saved one. Exactly one quad
  per such transition is therefore screen-blended.
* In `small` mode the stock panel blit (`0x10`, emitted by the trampoline) eats that transition, which
  is why v1.0.0 was opaque. `large` skips the blit, so the **frame** was the first bit-4 quad after
  the battle pass and came out translucent - the defect reported twice.
* The dashboards now draw `0x02` (plain alpha blending) and `0x00` (plain additive) and leave bit 4
  clear everywhere, so no quad is ever screen-blended and the latch is never armed by the mod.

No layout, art or config change beyond the `xray_background` default of 1.1.1.

## 1.1.1 - 2026-11-29

The x-ray windows stop covering the frame art.

* New `xray_background` key (default `false`), `large` only. The two ship panels are the game's
  350 x 300 ship-panel render targets, and the game composites them **additively** (`0x10`): they add
  their bright content to the battlefield instead of painting over it. The dashboard now does the
  same, in its second (lamp) pass, so a window shows the frame art's own screen with only the ship
  schematic and its text added. `"xray_background": true` brings the old opaque composite back
  (`0x12`, the panel's dark backdrop over the art).
* No gameplay or engine change: the same hook sites, the same art, the same layout. `small` is
  untouched (it uses the game's own blit at its own blend).

## 1.1.0 - 2026-11-29

The **second dashboard**: the earlier pre-release cockpit (the older video's layout), selectable with
the new `dashboard` config key:

| value | result |
|---|---|
| `"small"` (default) | the `avion_main` frame of 1.0.0, unchanged |
| `"large"` | the 1060 × 338 frame at the bottom-left: РАСХОД, altitude, engine temperature, fuel (on the dial the art labels MW) and four per-engine dials (gimballed vs static, split per thrust bank) with boost blinkers, the overheat, fire and «ЗАРЯД» lamps, the player's own x-ray in the 210 × 210 window at the frame's left, and the **target's** x-ray moved out of the bottom-right corner into the frame's central screen |
| `"vanilla"` | nothing is drawn and no hook is installed — the battle HUD stays stock |

In `large` mode both ship panels are drawn **over** the frame art (as the game's own level-data HUD
screens are) and scaled uniformly to fit their windows; the stock blits are suppressed by two hooks —
the left panel (`0x1403090fc`) and the right/target panel (`0x140309151`).

* The `large` artwork is not in the game files, so it ships as `Media/Tex/Midground6.png` plus
  `Media/Tex/Midground6.res`. `Media/media.res` already includes that `.res` path and vanilla leaves
  the file out, so installing it needs no edit to any game file.
* **The PNG must be a 4096 × 4096 atlas** with the 1060 × 338 frame at 1:1 in its top-left corner.
  Every `Media/Tex/*.png` is folded into the game's texture-slice array at that size; a bare
  1060 × 338 PNG (the first two builds) is resampled into a 4096² slice, so the sprite reported
  4096 × 4096, its rect became UV `1060/4096 × 338/4096`, and the frame drew as a magnified crop of
  its own corner.
* Two new hooks, only installed in `large` mode: the `ADDSS`/`MOVSS` bank-sum pair inside
  `Engine_ApplyThrustForce` (`0x140029ab9` bank 1, `0x140029ad1` bank 2). The trampoline stores the
  sum exactly as vanilla does and records the force, so each bank's gimballed/static split is exact.
  An engine is gimballed when it owns its own b2 body (`+0x178`), and its bank comes from its
  command list (`+0x370`: 0x66 / 0x67).
* Lamps: the fire lamp reads the game's own on-fire byte (`ship +0x1658`); «ЗАРЯД» lights while a gun's
  reload timer (`+0x864`) is draining; the temperature lamp is the hottest engine against
  `engine_temp_max`; the engine-block lamps light while a block exceeds its non-boost maximum. They
  are drawn in a **second `ShaderDefault` pass**, because the blend state is bound *before* the
  vertices are emitted and the batch is flushed later: mixing the additive lamp quads into the
  opaque batch turned the frame and the needles additive ("the HUD is translucent" of the third play
  check).
* The `large` frame is drawn by the art's **centre** (`hotspot = 530,169`): the resource parser
  replaces a `hotspot = 0,0` with the rect's centre, and no vanilla resource uses a zero hotspot, so
  a zero hotspot silently shifted the whole frame by half its size.
* Unknown `dashboard` values are rejected by the config parser instead of silently drawing the wrong
  frame.

Artifacts (built 2026-11-29):

| file | sha256 |
|---|---|
| `Modloader/mods/hf_dynamic_hud.dll` (365 568 B) | `60F50A90A7378E016E1D23CB45469C177E65E64AF57EA185A06683AF6128A897` |
| `Modloader/config/dynamic_hud.json` | `06484BE99F94D957E9A73307123EBB69DD10DB16D7DA0DB53B9DCEC9DB234E65` |
| `Media/Tex/Midground6.png` (632 867 B) | `732679766A2563D42811B18E2F44B5EFCBE183C4FC32426A930B11083DD5FE4E` |
| `Media/Tex/Midground6.res` | `095EFC0DAA67AB6F8661C700DB463E4E0D0359E28562D592BA7E1F75022D0F77` |

30 unit tests. Not yet verified in play.

## 1.0.0 — 2026-11-28