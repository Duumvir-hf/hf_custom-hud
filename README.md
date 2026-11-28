# hf-dynamic-hud

**HighFleet Steam 1.163** — puts the pre-release cockpit dashboard back around the battle ship panel:
the 547 × 402 instrument frame with four live dials, drawn over the ordinary battle screen.

Version **1.0.0** — MIT — [changelog](CHANGELOG.md) — [design notes and engine reference](docs/DESIGN.md)

---

The release builds kept the artwork and the gauge machinery of the pre-release cockpit, but the
central `avion_main` panel — the frame, the R-150, altitude, engine-temperature and fuel dials — was
dropped from the code. This mod draws it again and drives its needles from the ship you are flying.

Nothing is replaced. The screen inside the frame is the vanilla battle ship panel, seen through the
artwork's own transparent cut-out, so the ship schematic, its name, speed, TADS timer and honour
ruler are all the game's own. The frame appears only where the game draws that panel, so it comes
and goes with the battle HUD and never lingers on the pre-battle screen.

## The four dials

| Dial | Reads | Full scale |
|---|---|---|
| **R-150** | current thrust as a fraction of the afterburner maximum | the ship's bank thrust × the Shift multiplier |
| **ВЫСОТА** | hull altitude across the loaded level | level bottom at 9 o'clock, top at 3 o'clock; the printed `100/200/500` are ignored because they are unevenly spaced |
| **ТЕМП. ДВИГ.** | the average temperature of every engine on your ship | `engine_temp_max`, `500` vanilla |
| **ТОПЛИВО %** | the same fuel percentage the vanilla panel prints | — |

The **ТРЕВОГА РАКЕТА** plaque is artwork and is not wired: the game already blinks its own missile
warning. The dashboard is drawn in ordinary fleet battles only; the arcade take-off and landing
sequence keeps the game's own cockpit.

## Install

```
Modloader/mods/hf_dynamic_hud.dll
Modloader/config/dynamic_hud.json
```

Requires logdot's [Modloader](https://github.com/logdot/Highfleet-Modloader). Steam 1.163 only — the
DLL refuses a different known game version and byte-checks its patch site. If the config file is
missing it is written with the defaults below.

## Config — `Modloader/config/dynamic_hud.json`

| key | default | meaning |
|---|---|---|
| `enabled` | `true` | `false` = not installed at all |
| `engine_temp_max` | `500.0` | the temperature that fills the engine dial; match your overheat threshold |
| `afterburner_multiplier` | `2.0` | the Shift thrust multiplier; the R-150 divides by `bank thrust × this` |
| `frame_offset_x` | `0.0` | extra horizontal nudge of the frame in pixels |
| `frame_offset_y` | `0.0` | extra vertical nudge of the frame in pixels |
| `verbose_logging` | `false` | one line per battle with the four values and the frame position, plus the live blend state once |

Numbers are taken as written; only a non-finite value falls back to its default. Unknown keys are
reported and ignored.

The frame already wraps the panel exactly, so the offsets are for non-1080p layouts or for nudging it
out of another mod's way.

## Notes and compatibility

* **It shakes with the battle HUD**, because it is part of it. `highfleet-qol`'s
  `enable_anti_wobble` pins the whole HUD, dashboard included.
* **`highfleet-allies` draws extra 175 × 150 panels** at the bottom-left, over the dashboard's
  gauge cluster. They are additive HUD sprites (the game's own panel look), so they look faint rather
  than solid. Nothing to configure here; it is a layout overlap.
* **Other HUD mods** that hook the same panel blit (`0x1403090fc`) will collide. The mod checks the
  bytes first and refuses to install rather than patching something else.
* **The frame's bottom edge sits a few pixels below the screen**, exactly like the pre-release build.
* No game artwork is redistributed: the mod draws the sprites that are already in `Midground4`.

## Log

With `verbose_logging` on, one line per battle:

```
hf_dynamic_hud: frame at (-4, 684) for panel (0, 780); values 0.000 / 0.973 / 0.000 / 1.000 (thrust / altitude / engine temp / fuel)
```

and, once per session, the blend state the HUD leaves behind (`dest 6` is alpha blending, `dest 2`
would be additive). `frame at` is the dashboard's top-left corner; `values` are the four needles as
0…1.

## Licence

MIT © 2026 Duumvir-hf — see [LICENSE](LICENSE). `hf-dynamic-hud` is a standalone mod; it is not
affiliated with the HighFleet developers or with logdot's Modloader, which it depends on.
