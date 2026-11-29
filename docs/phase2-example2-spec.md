# Phase 2 — the earlier pre-release dashboard (`example2`) — layout spec

Reference: `ref\example2_full.png` (1920 × 1080 still), `ref\example2_highres.png` and
`ref\example2_highres_crop_colorcoded.png` (1088 × 457, both 1:1 crops at offset **(0, +622)**).
Local-only; `ref/` is gitignored.

This is **not** the `avion_main` dashboard that v1.0.0 restores: it is the older layout, and none of
its artwork ships in 1.163. Everything below is measured from the colour map (exact-fill regions) and,
where relevant, from the uncoloured crop inside them.

## Frame

Anchored to the **bottom-left**, clipped by the screen edges: top of the left plate ≈ y 768, main top
edge ≈ y 745, right end (hazard-striped, diagonal corner) ≈ x 1075, bottom edge below y 1080.
At 1080p it is about **1075 × 335**, drawn at `(0, 1080 − 335)`.

The game renders a fixed **1920 × 1080 virtual frame** (letterboxed/scaled to the window), so this art
is authored in virtual pixels and needs no resolution logic: on 1440p it scales with everything else,
exactly proportional to the ship panel (user, 2026-11-28: "it should stay the exact same 1:1 on
1440p").

## Measured regions (screen coordinates = crop + 622)

| element | colour | bbox | size | centre |
|---|---|---|---|---|
| РАСХОД dial (total thrust) | `255,255,0` | (50,782)-(98,831) | 49×50 | 74,807 |
| altitude dial | `0,255,0` | (235,861)-(306,932) | 72×72 | 271,897 |
| engine-temp dial | `0,0,255` | (222,961)-(325,1063) | 104×103 | 274,1012 |
| … its overheat blinker | `0,0,255` | (316,1046)-(332,1062) | 17×17 | 324,1054 |
| MW dial (undecided) | `0,0,0` | (328,863)-(406,940) | 79×78 | 367,901 |
| fuel dial | `255,0,0` | (38,880)-(179,1018) | 142×139 | 109,949 |
| engine dial, left gimballed | `255,127,127` | (469,878)-(516,925) | 48×48 | 493,902 |
| engine dial, right gimballed | `255,127,127` | (578,878)-(626,927) | 49×50 | 602,903 |
| … blinker (left) | `255,127,127` | (518,922)-(530,934) | 13×13 | 524,928 |
| … blinker (right) | `255,127,127` | (628,923)-(639,934) | 12×11 | 634,928 |
| engine dial, left static | `127,127,255` | (470,946)-(517,992) | 48×47 | 494,969 |
| engine dial, right static | `127,127,255` | (580,945)-(628,992) | 49×48 | 604,969 |
| … blinker (left) | `127,127,255` | (519,990)-(531,1001) | 13×12 | 525,996 |
| … blinker (right) | `127,127,255` | (629,989)-(641,1002) | 13×14 | 635,996 |
| screen (ship panel) | `255,127,255` | (675,880)-(862,1025) | 188×146 | 769,952 |
| «ПОВРЕЖДЕНИЯ ПОДСИСТЕМ» plate | `255,127,255` | (750,1035)-(856,1071) | 107×37 | 803,1053 |
| fire blinker | `255,127,255` | (683,1049)-(695,1060) | 13×12 | 689,1054 |
| magazine body | `127,0,255` | (897,916)-(969,1057) | 73×142 | 933,989 |
| «ЗАРЯД» lamp (mag reloading) | `127,0,255` | (927,870)-(940,883) | 14×14 | 934,877 |
| «В БУДУЩЕМ ЗДЕСЬ…» plate | `255,255,255` | (172,782)-(334,850) | 163×69 | 253,816 |
| «МЕСТО ЗАРЕЗЕРВИРОВАНО» plate | `255,255,255` | (340,956)-(418,1043) | 79×88 | 379,1000 |

The two white plates are static art (reserved slots).

## The ship panel

The stock left panel is blitted at `(0, H-300)`, 350 × 300; here it belongs inside the screen rect
(188 × 146). At **scale 0.5** it is 175 × 150, so the bezel clips ~2 px top and bottom (user: "do what
you need to do"). The game itself already chooses between `(0, H-300)` and `(1545, 40)` for the arcade
HUD, so the position is caller-side and the detour can simply replace the replayed blit with
`Gfx_QuadRenderEx(sprite, x, y, 0, 0.5, 0.5)` and `+0x168 = 0x12`.
The stock **right (target) panel is left alone** (user).

The screen content is **our own ship**, not the enemy: the relocated left panel gives exactly that.

## Gauges and rules (confirmed by the user, 2026-11-28)

| dial | value | mapping |
|---|---|---|
| РАСХОД | total thrust | full = all engines afterburning, empty = idle (v1's R-150 formula) |
| altitude | hull height across the level's vertical bounds | v1's mapping; the printed 100/300/500 is uneven and stays as-is for now |
| engine temp | mean engine temperature | full scale `engine_temp_max` (500) |
| fuel | `m_tele_fuel_total / m_init_fuel` | the number the stock panel prints |
| 4 × engine dials | thrust of one bank split by engine type | **−90° = idle, 0° (vertical) = working without boost, +90° = boosting**; salmon = gimballed left/right, periwinkle = static left/right; the block's blinker lights while that block boosts |

* **Banks vs type**: the two thrust banks are `creature+0x1664`/`+0x1668` (`m_mdl_thrust` sums). The
  gimballed/static split has to be derived per engine part. Leads (user, 2026-11-28: "slot/couplings
  bitfield, bit 3/4/5"): structurally a gimballed engine owns its own b2 body and carries a revolute
  joint in its joint list (`part+0x230`), while a frame-mounted part is only a fixture on the Frame;
  `Stats+0x108` (`m_mdl_rotation`) is what the swivel servo uses. Verify in Ghidra, then in game.
* **Fire blinker**: the game's own "ship on fire" flag — the one the stock panel uses for its ON FIRE
  text (`ship+0x1658`), not a scan for burning parts.
* **Magazine**: art only for now. The «ЗАРЯД» blinker is active while the magazine is **reloading**
  (user correction 2026-11-28), not when it is full; the ammo counter is ignored for now.
* **MW dial**: undecided; art with a resting needle, possibly an allies-stat readout much later.
* Blinker **art**: the lamp texture is **`fire`**, `Midground2.res` rect `4056,2440,32,32` (hotspot
  16,16) — user, 2026-11-29, verified in the .res. The lamp rings are baked into the frame, so the mod
  only draws the lit `fire` sprite (scaled to 12-17 px, tinted) in the hole. `rocket_glow*` was a
  wrong lead.

## Art (ready, 2026-11-29)

The user cleaned the gauges by hand: **`ref/example2_cleangauges.png`** is 1060 × 338, 32-bpp,
**needles removed and background removed** (alpha is binary: opaque art or fully transparent, no
anti-aliased edge). It aligns with the still at **offset (0, 741)**, i.e. it is drawn 1:1 at
`(0, 1080 - 338)`.

**`art/example2_panel.png`** (sha256 `73BCBB0DD364F7D8EC3E2CE729AE8BE903362144F47664982642657F0713DD49`,
584 236 B) is the same image with the **screen interior cut to alpha 0** — the colour-map pink bbox
(675,880)-(862,1025) screen = (675,139)-(862,284) in the asset, verified visually.

Shipping the texture still needs a `Texture` + `Animation` entry and a home for the PNG: Modloader
only loads DLLs, so the texture lives in the game tree like other data mods do
(`Media/Tex_Extra/...`) and the release zip/README must say so.

**Both dashboards must remain available** (user, 2026-11-29): the restored `avion_main` one that ships
in the game files **and** this one. That means a config switch (e.g. `dashboard: "avion" | "example2"`)
rather than replacing v1.

## Open items

1. The stats field that distinguishes a gimballed engine from a static one.
2. What, if anything, the MW dial shows.
3. The config switch design and the texture packaging (see above).
