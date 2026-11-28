# Changelog

## 1.0.0 — 2026-11-28

First public release, MIT © 2026 Duumvir-hf.
The pre-release cockpit dashboard, restored and verified in play: the 547 × 402 `avion_main` frame
around the battle ship panel, its transparent screen cut-out showing the vanilla panel, and four
needles driven from live ship data (R-150 thrust, altitude, average engine temperature, fuel).

Behaviour as the internal 0.3.1 build; the crate, DLL and config were renamed from `hf_prehud` /
`prehud.json` for the public name. `verbose_logging` ships `false`.

* The frame draws with **alpha blending** (`sprite +0x168 = 0x12`).
  The battle ship panels use the additive `0x10` by design, which is why copying their setup makes a
  sprite see-through over the terrain [docs/DESIGN.md](docs/DESIGN.md).
* The `ShaderDefault` effect is swapped in for the dashboard's batch and released to flush it; the
  previous effect and depth selector are restored afterwards.
* Version tolerance: a loader that reports `Unknown version` (the experimental Modloader cannot
  identify a repacked executable) warns and continues, because the patch site is byte-checked.

Artifacts (built 2026-11-28):

| file | sha256 |
|---|---|
| `Modloader/mods/hf_dynamic_hud.dll` (348 672 B) | `E437C5D22BF4D0BFD5B50BA5F87F711553C599D9911AE1390A8B02A2BA54044E` |
| `Modloader/config/dynamic_hud.json` | `2E984C7F2237288C7E9BC8F33E7C8EE17C6F630CAF7BC8C1B99458FBA01DD01C` |

15 unit tests.
