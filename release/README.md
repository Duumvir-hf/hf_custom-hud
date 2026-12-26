# hf_custom-hud

**HighFleet Steam 1.163** — puts the pre-release cockpit dashboards back around the battle ship
panel: the later `avion_main` instrument frame, and the earlier pre-release layout from the older
video. Every frame, window, dial, needle and lamp is a config value, so a custom cockpit needs no
rebuild. One dashboard is drawn at a time, chosen in the config; `vanilla` leaves the battle HUD
untouched.

Version **1.9.0** - MIT - [changelog](CHANGELOG.md) - [design notes and engine reference](docs/DESIGN.md)
— [github.com/Duumvir-hf/hf_custom-hud](https://github.com/Duumvir-hf/hf_custom-hud)

The mod's own files keep their original names (`hf_dynamic_hud.dll`,
`Modloader/config/dynamic_hud.json`) so an existing install keeps working; only the project is called
`hf_custom-hud`.

---

The release builds kept the artwork and the gauge machinery of the pre-release cockpit, but the
central `avion_main` panel — the frame, the R-150, altitude, engine-temperature and fuel dials — was
dropped from the code. This mod draws it again and drives its needles from the ship you are flying.

Nothing is replaced. The screen inside the frame is the vanilla battle ship panel, seen through the
artwork's own transparent cut-out, so the ship schematic, its name, speed, TADS timer and honour
ruler are all the game's own. The frame appears only where the game draws that panel, so it comes
and goes with the battle HUD and never lingers on the pre-battle screen.

## The dashboards

| `dashboard` | what you get |
|---|---|
| `"small"` (default) | the later pre-release cockpit: a 547 × 402 frame with **R-150** thrust, **ВЫСОТА**, **ТЕМП. ДВИГ.** and **ТОПЛИВО %**, wrapped around the panel in place |
| `"large"` | the earlier pre-release cockpit: a 1060 × 338 frame at the bottom-left with **РАСХОД**, altitude, engine temperature, fuel (on the dial the art labels **MW**), four gauges (the two fire groups' magazines and the **target's** fuel and FSS charges) and the overheat and fire lamps (they blink). Your own ship's x-ray fills the 210 × 210 window at the frame's left, and the **target's** x-ray moves from the bottom-right of the screen into the frame's central screen — neither panel prints text any more |
| `"vanilla"` | nothing is drawn and nothing is hooked — the battle HUD is exactly stock |

The arcade take-off and landing sequence keeps the game's own cockpit in every mode.

### `small`

| Dial | Reads | Full scale |
|---|---|---|
| **R-150** | current thrust as a fraction of the afterburner maximum | the ship's bank thrust × the Shift multiplier |
| **ВЫСОТА** | hull altitude across the loaded level | level bottom at 9 o'clock, top at 3 o'clock; the printed `100/200/500` are ignored because they are unevenly spaced |
| **ТЕМП. ДВИГ.** | the average temperature of every engine on your ship | `engine_temp_max`, `500` vanilla |
| **ТОПЛИВО %** | the same fuel percentage the vanilla panel prints | — |

The **ТРЕВОГА РАКЕТА** plaque is artwork and is not wired: the game already blinks its own missile
warning.

### `large`

| Where | Reads |
|---|---|
| **РАСХОД** | total thrust (all engines), same full scale as R-150 |
| altitude | hull altitude across the loaded level, as above |
| **ТЕМП. ДВИГ.** + overheat lamp | the average temperature of every engine; the lamp lights when the **hottest** engine reaches `overheat_lamp_temp` (`300` by default, below the dial's full scale so it stays lit while the engine is hot) |
| the dial labelled **MW** | fuel — the same percentage the vanilla panel prints (the fuel gauge's old spot now holds the x-ray); its blinker under the dial blinks while your fuel is below 20 % |
| 4 × gauges, left column | each fire group's **magazine**, stacked: group 0 (left mouse button) on top, group 1 below. `−90°` = empty (left), vertical = half, `+90°` = full (right); while a round is being loaded the needle travels with it, so a burst empties the dial and the reload climbs it back. The blinker under each dial blinks while that group is reloading |
| 4 × gauges, right column | the **target's** condition, stacked: top = its **fuel** (`m_tele_fuel_total / m_init_fuel`, the percentage its x-ray panel used to print), bottom = its **FSS charges left** (`m_tele_fss_total / m_tele_fss_capacity`). Both gauges read empty when the battle has no target; their blinkers blink while the value is below 20 % |
| 210 × 210 window, left | your own ship's x-ray, schematic only |
| central screen | the target's x-ray (the panel that normally sits at the bottom-right of the battle screen), schematic only |
| fire lamp | the game's own "ship on fire" flag (the one the stock panel turns into ON FIRE) |

The two ship panels are drawn **over** the frame art, the way the game's own level-data HUD screens
are, and each is scaled uniformly to fit its window and then made 15 % bigger (`windows.oversize`), so
it spills a little onto the art around the window. The needles and lamps are drawn last, and every
lit lamp blinks (the vanilla on/off cycle, not a fade).

The panel numbers (TADS timer, FUEL, EVAC, FSS, expendables) are gone in `large` mode: the 14 text
draws inside the panel are skipped, so only the schematics remain. `xray_text: true` brings the text
back; the two values that matter in a fight now live on the lower gauge pair.

`xray_bloom: true` gives the ship overviews the pre-release bloom glow: a blurred additive halo
is drawn first and the crisp panel goes over it, so the bright schematic and text bleed a soft
glow around themselves while their own colours stay untouched.
It works on both dashboards that draw the overview (`small` and `large`); the game's own bloom pass
never sees the HUD layer, so the stock HUD has no bloom there either.
`xray_bloom_strength` sets how bright the halo is and `xray_bloom_radius` how soft it is.

The gauge needles and the MW dial are drawn with the `avion_arrow_*` needles shipped in
`Midground4`; the artwork's own needles were removed when the frame was reconstructed from the video
still.

## Install

```
Modloader/mods/hf_dynamic_hud.dll
Modloader/config/dynamic_hud.json
Media/Tex/Midground6.png
Media/Tex/Midground6.res
```

Requires logdot's [Modloader](https://github.com/logdot/HighFleet-Modloader). Steam 1.163 only — the
DLL refuses a different known game version and byte-checks every patch site. If the config file is
missing it is written with the defaults below.

`Media/Tex/Midground6.png` and `.res` are the `large` frame. `Media/media.res` already contains
`Include Media/Tex/Midground6.res` in 1.163 and vanilla ships no such file, so the pair drops in
with **no edit to any game file**; if you never select `large`, they are simply unused. (The DLL only
loads the animation when it draws that dashboard, so a missing pair disables `large` with one log
line and leaves `small` working.)

That PNG is a **4096 × 4096 atlas with the two 1060 × 338 frames stacked in its top-left corner**
(`avion_large` at `0,0` and its English counterpart `avion_large_eng` at `0,339`), because every
`Media/Tex/*.png` is folded into the game's texture-slice array at that size: a smaller standalone
image there is resampled to 4096² and comes back as a magnified crop of itself.

## Config — `Modloader/config/dynamic_hud.json`

| key | default | meaning |
|---|---|---|
| `enabled` | `true` | `false` = not installed at all |
| `dashboard` | `"small"` | `"small"`, `"large"` or `"vanilla"`; any other value is rejected and the defaults are used |
| `engine_temp_max` | `500.0` | the temperature that fills the engine dial; match your overheat threshold |
| `overheat_lamp_temp` | `300.0` | the hottest engine temperature that lights the overheat blinker. Separate from the dial's full scale on purpose: at `engine_temp_max` the engine is already forced into overheat and cools on the next tick, so a lamp there flashes for a single frame |
| `afterburner_multiplier` | `2.0` | the Shift thrust multiplier; the thrust dial divides by `bank thrust × this` |
| `frame_offset_x` | `0.0` | extra horizontal nudge of the frame in pixels |
| `frame_offset_y` | `0.0` | extra vertical nudge of the frame in pixels |
| `needle_smoothing_seconds` | `0.1` | the time constant of the needle glide: a needle covers ~63 % of a step in this time and ~95 % in three times it. `0` (or less) snaps like a bare gauge |
| `xray_background` | `false` | `large` only: `false` (default) draws the two x-ray panels additively and skips their own backdrop/scanline layer, so a window shows only the ship schematic and its text over the frame art; `true` keeps the stock panel exactly as the game draws it, backdrop, scanlines and opaque composite included |
| `xray_clear` | `"transparent"` | `large` only: the panels' own backdrop. The game clears each panel's render target to a flat blue-grey (`0xff323c3c`) before drawing into it; `"transparent"` turns that clear transparent so only the schematic and the text show, `"vanilla"` keeps the dark plate |
| `xray_text` | `true` | `large` only: `false` skips the 14 text draws the ship panels do inside themselves, so both x-ray windows show only the ship schematic. The target's fuel and FSS values are on the lower gauge pair instead |
| `xray_bloom` | `false` | `small` and `large`: `true` adds the pre-release-style bloom halo around the x-ray ship panels (a blurred additive halo under the crisp panel, so the schematic keeps its colours); `false` is the stock unbloomed look |
| `xray_bloom_strength` | `1.0` | how bright the bloom halo is, as a multiple of the panel image's own brightness: `1.0` adds a blurred copy of equal energy |
| `xray_bloom_radius` | `6.0` | how soft the bloom halo is, in panel pixels (the 350 × 300 schematic space); it scales with the panel where the panel is drawn enlarged |
| `xray_palette` | `"vanilla"` | the part colours of the x-ray panels: `"vanilla"` is the game's own four-colour look (armour white, fuel blue, ammo yellow, everything else dark grey); `"prerelease"` paints the pre-release subsystem colours (guns orange, engines green, crew/generator modules pink, hull a lighter neutral grey). Applies to the game's own panel draws, so it also reaches `vanilla` |
| `xray_skip` | `"none"` | **all dashboards, `vanilla` included**: which of the ship panel's three in-panel composite draws stay switched off — `"none"` (default, the game's own rendering), `"pre"`, `"mid"`, `"post"`, `"both"` (pre + post) or `"all"`. `"both"` leaves the panels drawing their raw part textures plus the red damage overlay instead of the x-ray look; `"mid"`/`"all"` also break the panel text layout, so they are diagnostics, not settings. See `docs/xray-raw-textures.md` |
| `verbose_logging` | `false` | one line per battle with the values and the frame position, plus the live blend state once |
| `probe_draws` | `false` | diagnostics: logs the big sprite draws and the draws right after a ship panel starts rendering (it hooks two renderer functions, so leave it off for normal play) |
| `small` | see below | the `small` cockpit's frame, screen cut-out and four dials |
| `large` | see below | the `large` cockpit's frame, ship-panel windows, four dials, four gauges and lamps |

Numbers are taken as written; only a non-finite value falls back to its default. Unknown keys are
reported and ignored.

The frames already sit exactly on their artwork, so the offsets are for non-1080p layouts or for
nudging them out of another mod's way.

## Building your own cockpit

Everything either dashboard draws is in the `small` and `large` objects, so a custom layout is a
config edit — no Rust and no rebuild. Positions are pixels inside the frame artwork, measured from the
frame's top-left corner; angles are degrees clockwise from 12 o'clock; sizes are pixels. The shipped
file spells both layouts out in full, so copying a dial object out of it is the quickest way to start.

### A dial (used by both dashboards)

| key | meaning |
|---|---|
| `draw` | `false` hides this gauge and its needle, leaving everything else alone |
| `x`, `y` | the needle's pivot inside the frame |
| `start` | the needle's angle at a value of 0 |
| `sweep` | how far the needle travels for a full value (`-225` reverses it) |
| `scale` | the needle art's size multiplier |
| `sprite` | the needle animation, e.g. `"avion_arrow_04"` |
| `lerp` | optional, `true` by default: glide the needle to a new value over `needle_smoothing_seconds`; `false` snaps it there |

`dials.thrust` is the total-thrust dial (R-150 on `small`, РАСХОД on `large`); the other three are
`altitude`, `temperature` and `fuel`. Which ship value each one reads is fixed, the geometry is not.

### The frame

| key | dashboard | meaning |
|---|---|---|
| `frame.draw` | both | draw the frame art at all; `false` leaves only the gauges |
| `frame.sprite` | both | the frame animation (`"avion_main"` / `"avion_large"`) |
| `frame.hotspot` | both | the point of the art placed at the frame position; `null` uses the sprite's own hotspot, which is what the game's code does |
| `frame.above_panel` | `large` | how far the frame's top edge sits above the ship panel's, in pixels |
| `screen_cutout` | `small` | where the stock 350 × 300 ship panel shows through the art, relative to the frame's top-left |
| `needle_art_offset` | both | the needle art points down at rotation 0, so a needle aimed `a` clockwise from 12 is rotated `a - 180`; set `0` for art that points up |

### The `large` ship-panel windows

`windows.target` (`[x, y, width, height]`), `windows.player` (the same), `windows.panel_size`
(the stock panel's own size, which each window scales to fit and centres) and `windows.oversize`
(how much larger than the window the panel is drawn: `0.15` = 15 % bigger, `0.0` fits exactly, a
negative value shrinks it).

### The `large` gauges

`gun_dials.draw` hides the whole group and `gun_dials.lamp_size` is every blinker's width. `gauges`
holds exactly four objects of `{ "draw", "source", "group", "x", "y", "start", "sweep", "scale",
"sprite", "lamp": [x, y] }` plus the optional `lerp` (as on a dial) and `shell_progress`: `source` is
`"magazine"`, `"ammo"`, `"fuel"` or `"fss"`, `group` is `0` (left mouse button) or `1` (right) and is
ignored by `"fuel"`/`"fss"`, and the rest is the needle as in a dial (`-90` idle/empty at the left,
`+90` full at the right). The shipped layout is the two magazines on the upper row and the target's
fuel and FSS below; any arrangement of four is legal, including two gauges on the same value.

The magazine needle reads `sum(loaded + round in progress) / sum(magazine size)` over the group, and a
round's progress comes from the live reload timer, so it travels with the load instead of jumping when
the round lands. `"fuel"` and `"fss"` read the creature `DrawBattleShipPanel`'s mode 3 draws — the
player's target — as fractions of full. `"ammo"` is the older per-group reading: the current ammo
pool over the largest count it has had this battle. `shell_progress` (optional, `true` by default)
applies to `"magazine"` and `"ammo"`: `true` counts the round being loaded as a fraction, so the
needle creeps; `false` counts whole rounds and steps like a plain counter. Plain HE is issued 9999
rounds and so reads full all battle, while a bought type is a small pool that falls with every shot.

### The `large` lamps

`lamps.sprite` is the lamp art (the stock `"fire"` glow), `lamps.art_size` is its own width — `null`
reads the art's extents, so any art works — and `lamps.colour` is `"0xffff6030"` (ARGB) or
`"#ff6030"` (RGB, opaque). `temperature` (the hottest engine reached `overheat_lamp_temp`), `fuel`
(your own fuel is below 20 %, under the player's fuel dial), `fire` (the game's own "ship on fire"
flag) and `charge` (a gun is reloading) are each `{ "draw", "at": [x, y], "size" }`; `charge` is the
«ЗАРЯД» lamp at the far right of the frame and is **off by default** (set `draw: true` to bring it
back).

`lamps.pulse` (default `true`) makes every lit lamp blink with the game's own pulsing alpha — the
missile-warning blinker's on/off cycle — and `lamps.pulse_rate` is the oscillator's angular rate in
radians per second (`10.0` is a 0.63 s cycle; the vanilla HUD blinkers use 15 and 30). `pulse: false`
keeps the lamps steadily lit.

### Sprite names

Any animation in the game's `.res` files can be named, for example `avion_main`, `avion_arrow_01` …
`avion_arrow_09` and `avion_arrow_clock_01/02` from `Midground1`/`Midground2`, the `fire` glow from
`Midground2`, and `avion_large` / `avion_large_eng` from this mod's own `Media/Tex/Midground6.res`. A
name that does not exist logs once and skips that one gauge. On an English install the two frames are
asked for as `avion_main_eng` / `avion_large_eng` first, falling back to the name in the config.

### Rules that keep a typo visible

Each object has to be **complete** when you write it (a dial needs all seven keys), and a key the mod
does not know is rejected rather than ignored, so a misspelt gauge is a parse error naming the key
instead of a silently missing needle. When the file is rejected, the defaults are used for the whole
run and the log says why. A gauge that fails to load is skipped on its own; only a missing **frame**
disables its dashboard.

## Notes and compatibility

* **It shakes with the battle HUD**, because it is part of it. `highfleet-qol`'s
  `enable_anti_wobble` pins the whole HUD, dashboard included.
* **`highfleet-allies` draws extra 175 × 150 panels** at the bottom-left, over the dashboard's
  gauge cluster. They are additive HUD sprites (the game's own panel look), so they look faint rather
  than solid. Nothing to configure here; it is a layout overlap.
* **Other HUD mods** that hook the same panel blits (`0x1403090fc`, and `0x140309151` in `large`
  mode) will collide. The mod checks the bytes first and refuses to install rather than patching
  something else.
* **The `small` frame's bottom edge sits a few pixels below the screen**, exactly like the
  pre-release build.
* The `small` frame is drawn from the sprites already in `Midground4`. The `large` frames are
  hand-cleaned reconstructions of pre-release HighFleet cockpit art, shipped with this mod as
  `Media/Tex/Midground6.png` (a 4096² atlas holding the Russian frame at `0,0` and the English one at
  `0,339`) and declared by `Media/Tex/Midground6.res`.
* **Language.** The mod reads the game's own setting once at startup from `Config.ini` next to the
  executable (`CORE_LANGUAGE=1` = Russian, `0` or no line = English) and, on an English install, asks
  for the English frame art first: `avion_large_eng` for the `large` dashboard and `avion_main_eng`
  for `small` — the same `_eng` suffix the game uses for its own localised media. English art ships for
  `large`; the `small` frame has no English version yet, so there it draws the Russian one instead of
  disappearing. Needles, gauges and lamps carry no text and never change. A language change applies on
  the next launch, because the sprite is resolved once per session.

## Log

With `verbose_logging` on, one line per battle:

```
hf_dynamic_hud: frame at (-4, 684) for panel (0, 780); values 0.000 / 0.973 / 0.000 / 1.000 (thrust / altitude / engine temp / fuel)
```

and for `large`:

```
hf_dynamic_hud: large dashboard frame at (0, 742) for panel (0, 780); values ... ; gun groups magazine 0.500/1.000, ammo 1.000/1.000; target 0x1f2a3c40 fuel 0.420, FSS 0.750
hf_dynamic_hud: target 0x1f2a3c40 first seen: fuel 0.420 of full, FSS 0.750 of capacity
hf_dynamic_hud: gun group 0 0x1f2a3c40: current ammo index 17: 10 left of 10 issued
hf_dynamic_hud: gun group 0 0x1f2a3c40: magazine 4 rounds, loaded 2.00, reload timer 0.000s, load time 1.000s
```

The two `gun groups` pairs are the fire groups' magazine and ammo fractions, in group order (0 = left
mouse button, 1 = right); `target` is the creature the enemy x-ray shows (0 = no target) with the two
values its lower gauges read. The per-gun lines are printed once per gun per battle and are the fastest way
to see whether a field reads what it should: the ammo line gives the current ammo index and how much of
its issued pool is left, and the magazine line gives the Stats `m_weapon_load_amount` as float, the
live `+0x860` loaded count and the Stats `m_weapon_load_time`. Once per session the blend state the
HUD leaves behind is printed too (`dest 6` is alpha blending, `dest 2` would be additive).

## Licence

MIT © 2026 Duumvir-hf — see [LICENSE](LICENSE). `hf-dynamic-hud` is a standalone mod; it is not
affiliated with the HighFleet developers or with logdot's Modloader, which it depends on.
