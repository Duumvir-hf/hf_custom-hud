//! The layout of both cockpits, as the config describes it.
//!
//! Every frame, window, needle and lamp both dashboards draw is one of these numbers, so a custom
//! cockpit is a `Modloader/config/dynamic_hud.json` edit and not a rebuild. Positions are pixels
//! inside the frame artwork, measured from the frame's top-left corner; angles are degrees
//! clockwise from 12 o'clock; sizes are pixels.
//!
//! The defaults are the 1.2.0 constants, so an untouched config draws exactly what it drew before.
//! Numbers are taken as written - nothing is clamped - and only a non-finite value falls back to
//! its default ([`sanitised`]). Each object has to be complete when it is present: a missing key is
//! a parse error (the mod then keeps the defaults and says so), never a silently invisible gauge.
//! Object order inside the frame is code, not config: the frame first, then the needles, then the
//! ship panels, then the additive lamps.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Replaces a number the JSON cannot express (`1e400` reads as infinity) with its default.
fn finite(value: &mut f32, fallback: f32) {
    if !value.is_finite() {
        *value = fallback;
    }
}

fn finite_pair(value: &mut [f32; 2], fallback: [f32; 2]) {
    for (index, number) in value.iter_mut().enumerate() {
        finite(number, fallback[index]);
    }
}

fn finite_quad(value: &mut [f32; 4], fallback: [f32; 4]) {
    for (index, number) in value.iter_mut().enumerate() {
        finite(number, fallback[index]);
    }
}

/// A sprite colour, written `"0xffff6030"` (ARGB) or `"#ff6030"` (RGB, opaque).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Colour(pub(crate) u32);

impl Serialize for Colour {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("0x{:08x}", self.0))
    }
}

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Number(u64),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Number(value) => {
                let value = u32::try_from(value)
                    .map_err(|_| D::Error::custom("a colour is at most 0xffffffff"))?;
                Ok(Colour(value))
            }
            Raw::Text(text) => {
                let digits = text
                    .trim()
                    .trim_start_matches("0x")
                    .trim_start_matches("0X")
                    .trim_start_matches('#');
                let value = u32::from_str_radix(digits, 16)
                    .map_err(|_| D::Error::custom(format!("'{text}' is not a hex colour")))?;
                // Six digits is the friendly form: an opaque colour.
                Ok(Colour(match digits.len() {
                    6 => 0xffff_0000 | value,
                    8 => value,
                    _ => {
                        return Err(D::Error::custom(format!(
                            "'{text}' needs six (RGB) or eight (ARGB) hex digits"
                        )))
                    }
                }))
            }
        }
    }
}

/// One gauge: where its needle pivots and how far it travels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Dial {
    /// `false` hides this gauge and its needle without changing anything else.
    pub draw: bool,
    /// The needle's pivot, in pixels inside the frame.
    pub x: f32,
    pub y: f32,
    /// The needle's angle at a value of 0, in degrees clockwise from 12 o'clock.
    pub start: f32,
    /// How far the needle travels for a full value, in degrees.
    pub sweep: f32,
    /// The needle art's size multiplier.
    pub scale: f32,
    /// The animation drawn as the needle. The game ships `avion_arrow_01` .. `avion_arrow_09`
    /// (plus `avion_arrow_clock_01/02`); the cockpits' own needles are `avion_arrow_02` (small),
    /// `avion_arrow_04` (medium) and `avion_arrow_07` (long).
    pub sprite: String,
}

impl Dial {
    /// The needle's rotation in radians for a 0..1 value.
    ///
    /// `art_offset` is [`SmallLayout::needle_art_offset`]: the needles in the game's files point
    /// down at rotation 0, so a needle aimed `angle` clockwise from 12 o'clock is rotated by
    /// `angle - 180`.
    pub(crate) fn rotation(&self, art_offset: f32, value: f32) -> f32 {
        let value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        (self.start + value * self.sweep - art_offset).to_radians()
    }

    fn sanitised(&self, default: &Dial) -> Dial {
        let mut dial = self.clone();
        finite(&mut dial.x, default.x);
        finite(&mut dial.y, default.y);
        finite(&mut dial.start, default.start);
        finite(&mut dial.sweep, default.sweep);
        finite(&mut dial.scale, default.scale);
        dial
    }
}

/// The four needles both cockpits share, in the order they read the ship.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Dials {
    /// Total thrust, over the afterburner maximum.
    pub thrust: Dial,
    pub altitude: Dial,
    /// Mean engine temperature, over `engine_temp_max`.
    pub temperature: Dial,
    /// `m_tele_fuel_total / m_init_fuel`.
    pub fuel: Dial,
}

impl Dials {
    /// The `large` cockpit's four dials (1.2.0 constants).
    pub(crate) fn large() -> Dials {
        Dials {
            thrust: Dial {
                draw: true,
                x: 74.0,
                y: 66.0,
                start: 270.0,
                sweep: 225.0,
                scale: 0.8,
                sprite: String::from("avion_arrow_02"),
            },
            altitude: Dial {
                draw: true,
                x: 271.0,
                y: 156.0,
                start: 270.0,
                sweep: 180.0,
                scale: 0.85,
                sprite: String::from("avion_arrow_04"),
            },
            temperature: Dial {
                draw: true,
                x: 274.0,
                y: 271.0,
                start: 150.0,
                sweep: 285.0,
                scale: 1.0,
                sprite: String::from("avion_arrow_04"),
            },
            fuel: Dial {
                draw: true,
                x: 367.0,
                y: 160.0,
                start: 150.0,
                sweep: 330.0,
                scale: 0.5,
                sprite: String::from("avion_arrow_07"),
            },
        }
    }

    /// The `small` cockpit's four dials (1.2.0 constants).
    pub(crate) fn small() -> Dials {
        Dials {
            thrust: Dial {
                draw: true,
                x: 406.0,
                y: 137.0,
                start: 270.0,
                sweep: 225.0,
                scale: 1.0,
                sprite: String::from("avion_arrow_04"),
            },
            altitude: Dial {
                draw: true,
                x: 410.0,
                y: 210.0,
                start: 270.0,
                sweep: 180.0,
                scale: 1.0,
                sprite: String::from("avion_arrow_04"),
            },
            temperature: Dial {
                draw: true,
                x: 482.0,
                y: 207.0,
                start: 150.0,
                sweep: 285.0,
                scale: 1.0,
                sprite: String::from("avion_arrow_02"),
            },
            fuel: Dial {
                draw: true,
                x: 437.0,
                y: 326.0,
                start: 150.0,
                sweep: 330.0,
                scale: 1.0,
                sprite: String::from("avion_arrow_07"),
            },
        }
    }

    fn sanitised(&self, default: &Dials) -> Dials {
        Dials {
            thrust: self.thrust.sanitised(&default.thrust),
            altitude: self.altitude.sanitised(&default.altitude),
            temperature: self.temperature.sanitised(&default.temperature),
            fuel: self.fuel.sanitised(&default.fuel),
        }
    }
}

/// The `small` cockpit's frame: the `avion_main` art from `Midground4`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SmallFrame {
    pub draw: bool,
    pub sprite: String,
    /// The point of the art placed at the frame position. `null` (the default) uses the sprite's
    /// own hotspot, which is what the game's own code places.
    pub hotspot: Option<[f32; 2]>,
}

impl Default for SmallFrame {
    fn default() -> Self {
        Self {
            draw: true,
            sprite: String::from("avion_main"),
            hotspot: None,
        }
    }
}

/// The `large` cockpit's frame: `example2_panel` from `Media/Tex/Midground6`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct LargeFrame {
    pub draw: bool,
    pub sprite: String,
    /// The frame's top edge, this many pixels above the battle ship panel's top edge.
    pub above_panel: f32,
    /// See [`SmallFrame::hotspot`].
    pub hotspot: Option<[f32; 2]>,
}

impl Default for LargeFrame {
    fn default() -> Self {
        Self {
            draw: true,
            sprite: String::from("example2_panel"),
            above_panel: 38.0,
            hotspot: None,
        }
    }
}

/// The `small` cockpit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SmallLayout {
    pub frame: SmallFrame,
    /// Where the frame's screen cut-out sits, relative to its top-left: the stock 350 x 300 ship
    /// panel lands there.
    pub screen_cutout: [f32; 2],
    /// See [`Dial::rotation`].
    pub needle_art_offset: f32,
    pub dials: Dials,
}

impl Default for SmallLayout {
    fn default() -> Self {
        Self {
            frame: SmallFrame::default(),
            screen_cutout: [4.0, 96.0],
            needle_art_offset: 180.0,
            dials: Dials::small(),
        }
    }
}

impl SmallLayout {
    pub(crate) fn sanitised(&self) -> SmallLayout {
        let default = SmallLayout::default();
        let mut layout = self.clone();
        finite_pair(&mut layout.screen_cutout, default.screen_cutout);
        finite(&mut layout.needle_art_offset, default.needle_art_offset);
        layout.frame.hotspot = sanitised_hotspot(layout.frame.hotspot, default.frame.hotspot);
        layout.dials = layout.dials.sanitised(&default.dials);
        layout
    }
}

/// The `large` cockpit's two ship-panel windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Windows {
    /// The target's x-ray: `[x, y, width, height]` inside the frame.
    pub target: [f32; 4],
    /// The player's own x-ray.
    pub player: [f32; 4],
    /// The size of the stock ship panel, which each window scales to fit.
    pub panel_size: [f32; 2],
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            target: [675.0, 139.0, 187.0, 145.0],
            player: [4.0, 124.0, 210.0, 210.0],
            panel_size: [350.0, 300.0],
        }
    }
}

impl Windows {
    /// The uniform scale that makes a stock ship panel fit entirely inside `window`.
    pub(crate) fn fit_scale(&self, window: [f32; 4]) -> f32 {
        (window[2] / self.panel_size[0]).min(window[3] / self.panel_size[1])
    }

    fn sanitised(&self) -> Windows {
        let default = Windows::default();
        let mut windows = self.clone();
        finite_quad(&mut windows.target, default.target);
        finite_quad(&mut windows.player, default.player);
        finite_pair(&mut windows.panel_size, default.panel_size);
        windows
    }
}

/// One of the four `large` gun gauges: a needle plus the blinker under it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GunGauge {
    pub draw: bool,
    pub source: GunSource,
    /// The fire group: `0` is the left mouse button, `1` the right.
    pub group: u8,
    /// The needle's pivot inside the frame, in pixels.
    pub x: f32,
    pub y: f32,
    /// The needle's angle at a value of 0, in degrees clockwise from 12 o'clock.
    pub start: f32,
    /// How far the needle travels for a full value, in degrees.
    pub sweep: f32,
    /// The needle art's size multiplier.
    pub scale: f32,
    /// The needle animation.
    pub sprite: String,
    /// The blinker's centre (`[x, y]`), usually a little below the dial.
    pub lamp: [f32; 2],
}

/// What a gun gauge reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum GunSource {
    /// The rounds in the group's magazines over their magazine size: empty is fully left, a full
    /// magazine fully right, and while a round is being loaded the needle travels with it.
    Magazine,
    /// The group's **current** ammo pool - whatever the guns are loaded with now - over what that
    /// pool held when the battle started. Default HE is minted 9999 rounds, so its needle sits at
    /// the top of the dial and only creeps; a bought type falls as it is fired.
    Ammo,
}

impl GunSource {
    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            GunSource::Magazine => "magazine",
            GunSource::Ammo => "ammo",
        }
    }
}

impl GunGauge {
    /// The needle's rotation in radians for a 0..1 fraction (see [`Dial::rotation`]).
    pub(crate) fn rotation(&self, art_offset: f32, value: f32) -> f32 {
        let value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        (self.start + value * self.sweep - art_offset).to_radians()
    }

    fn sanitised(&self, default: &GunGauge) -> GunGauge {
        let mut gauge = self.clone();
        finite(&mut gauge.x, default.x);
        finite(&mut gauge.y, default.y);
        finite(&mut gauge.start, default.start);
        finite(&mut gauge.sweep, default.sweep);
        finite(&mut gauge.scale, default.scale);
        finite_pair(&mut gauge.lamp, default.lamp);
        gauge
    }
}

fn gun_gauge(source: GunSource, group: u8, x: f32, y: f32, lamp: [f32; 2]) -> GunGauge {
    GunGauge {
        draw: true,
        source,
        group,
        x,
        y,
        start: -90.0,
        sweep: 180.0,
        scale: 0.75,
        sprite: String::from("avion_arrow_04"),
        lamp,
    }
}

/// The four `large` gun gauges: the two fire groups' magazines on top, their current ammo below.
///
/// The order is the layout's, not the game's: each gauge says which group and which pool it reads,
/// so moving or swapping them is a config edit. The blinker under a magazine gauge lights while that
/// group is reloading, the one under an ammo gauge while its pool is below 20 %.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct GunDials {
    /// `false` hides all four gauges and their blinkers.
    pub draw: bool,
    pub lamp_size: f32,
    pub gauges: [GunGauge; 4],
}

impl Default for GunDials {
    fn default() -> Self {
        Self {
            draw: true,
            lamp_size: 13.0,
            gauges: [
                gun_gauge(GunSource::Magazine, 0, 493.0, 161.0, [524.0, 187.0]),
                gun_gauge(GunSource::Magazine, 1, 602.0, 162.0, [634.0, 187.0]),
                gun_gauge(GunSource::Ammo, 0, 494.0, 228.0, [525.0, 255.0]),
                gun_gauge(GunSource::Ammo, 1, 604.0, 228.0, [635.0, 255.0]),
            ],
        }
    }
}

impl GunDials {
    fn sanitised(&self) -> GunDials {
        let default = GunDials::default();
        let mut dials = self.clone();
        finite(&mut dials.lamp_size, default.lamp_size);
        for (index, gauge) in dials.gauges.iter_mut().enumerate() {
            *gauge = gauge.sanitised(&default.gauges[index]);
        }
        dials
    }
}

/// One blinker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Lamp {
    pub draw: bool,
    /// Its centre, in pixels inside the frame.
    pub at: [f32; 2],
    /// How wide the lamp is drawn, in pixels.
    pub size: f32,
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            draw: true,
            at: [0.0, 0.0],
            size: 13.0,
        }
    }
}

impl Lamp {
    fn sanitised(&self, default: &Lamp) -> Lamp {
        let mut lamp = self.clone();
        finite_pair(&mut lamp.at, default.at);
        finite(&mut lamp.size, default.size);
        lamp
    }
}

/// The `large` cockpit's blinkers. All of them share one sprite and one colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Lamps {
    pub sprite: String,
    /// The sprite's own size, if the lamp is scaled from it. `null` (the default) reads the
    /// art's extents, so any art can be named.
    pub art_size: Option<f32>,
    pub colour: Colour,
    /// The hottest engine reached `engine_temp_max`.
    pub temperature: Lamp,
    /// The game's own "ship on fire" flag.
    pub fire: Lamp,
    /// A gun of the ship is reloading.
    pub charge: Lamp,
}

impl Default for Lamps {
    fn default() -> Self {
        Self {
            sprite: String::from("fire"),
            art_size: None,
            colour: Colour(0xffff_6030),
            temperature: Lamp {
                draw: true,
                at: [324.0, 313.0],
                size: 17.0,
            },
            fire: Lamp {
                draw: true,
                at: [689.0, 313.0],
                size: 13.0,
            },
            charge: Lamp {
                draw: true,
                at: [934.0, 136.0],
                size: 14.0,
            },
        }
    }
}

impl Lamps {
    fn sanitised(&self) -> Lamps {
        let default = Lamps::default();
        let mut lamps = self.clone();
        lamps.art_size = match lamps.art_size {
            Some(size) if size.is_finite() => Some(size),
            Some(_) => default.art_size,
            None => None,
        };
        lamps.temperature = lamps.temperature.sanitised(&default.temperature);
        lamps.fire = lamps.fire.sanitised(&default.fire);
        lamps.charge = lamps.charge.sanitised(&default.charge);
        lamps
    }
}

/// The `large` cockpit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct LargeLayout {
    pub frame: LargeFrame,
    pub windows: Windows,
    /// See [`Dial::rotation`].
    pub needle_art_offset: f32,
    pub dials: Dials,
    pub gun_dials: GunDials,
    pub lamps: Lamps,
}

impl Default for LargeLayout {
    fn default() -> Self {
        Self {
            frame: LargeFrame::default(),
            windows: Windows::default(),
            needle_art_offset: 180.0,
            dials: Dials::large(),
            gun_dials: GunDials::default(),
            lamps: Lamps::default(),
        }
    }
}

impl LargeLayout {
    pub(crate) fn sanitised(&self) -> LargeLayout {
        let default = LargeLayout::default();
        let mut layout = self.clone();
        finite(&mut layout.frame.above_panel, default.frame.above_panel);
        layout.frame.hotspot = sanitised_hotspot(layout.frame.hotspot, default.frame.hotspot);
        layout.windows = layout.windows.sanitised();
        finite(&mut layout.needle_art_offset, default.needle_art_offset);
        layout.dials = layout.dials.sanitised(&default.dials);
        layout.gun_dials = layout.gun_dials.sanitised();
        layout.lamps = layout.lamps.sanitised();
        layout
    }
}

/// A hotspot with a non-finite component falls back to the default (usually `None`, i.e. the
/// sprite's own hotspot).
fn sanitised_hotspot(value: Option<[f32; 2]>, default: Option<[f32; 2]>) -> Option<[f32; 2]> {
    match value {
        Some([x, y]) if x.is_finite() && y.is_finite() => Some([x, y]),
        Some(_) => default,
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 1.2.0 constants, transcribed before they were deleted from `avion.rs`/`example2.rs`.
    #[test]
    fn the_small_defaults_are_the_120_layout() {
        let layout = SmallLayout::default();
        assert_eq!(layout.frame.sprite, "avion_main");
        assert_eq!(layout.frame.hotspot, None, "the art's own centre");
        assert!(layout.frame.draw);
        assert_eq!(layout.screen_cutout, [4.0, 96.0]);
        assert_eq!(layout.needle_art_offset, 180.0);

        let dials = &layout.dials;
        assert_eq!((dials.thrust.x, dials.thrust.y), (406.0, 137.0), "R-150");
        assert_eq!(
            (dials.thrust.start, dials.thrust.sweep, dials.thrust.scale),
            (270.0, 225.0, 1.0)
        );
        assert_eq!(dials.thrust.sprite, "avion_arrow_04");
        assert_eq!((dials.altitude.x, dials.altitude.y), (410.0, 210.0));
        assert_eq!(
            (
                dials.altitude.start,
                dials.altitude.sweep,
                dials.altitude.scale
            ),
            (270.0, 180.0, 1.0)
        );
        assert_eq!(dials.altitude.sprite, "avion_arrow_04");
        assert_eq!((dials.temperature.x, dials.temperature.y), (482.0, 207.0));
        assert_eq!(
            (
                dials.temperature.start,
                dials.temperature.sweep,
                dials.temperature.scale
            ),
            (150.0, 285.0, 1.0)
        );
        assert_eq!(dials.temperature.sprite, "avion_arrow_02");
        assert_eq!((dials.fuel.x, dials.fuel.y), (437.0, 326.0));
        assert_eq!(
            (dials.fuel.start, dials.fuel.sweep, dials.fuel.scale),
            (150.0, 330.0, 1.0)
        );
        assert_eq!(dials.fuel.sprite, "avion_arrow_07");
    }

    /// The 1.2.0 constants of the reconstructed `example2` cockpit.
    #[test]
    fn the_large_defaults_are_the_120_layout() {
        let layout = LargeLayout::default();
        assert_eq!(layout.frame.sprite, "example2_panel");
        assert_eq!(layout.frame.above_panel, 38.0);
        assert_eq!(layout.frame.hotspot, None, "530,169 - the art's own centre");
        assert_eq!(layout.needle_art_offset, 180.0);

        assert_eq!(layout.windows.target, [675.0, 139.0, 187.0, 145.0]);
        assert_eq!(layout.windows.player, [4.0, 124.0, 210.0, 210.0]);
        assert_eq!(layout.windows.panel_size, [350.0, 300.0]);

        let dials = &layout.dials;
        assert_eq!((dials.thrust.x, dials.thrust.y), (74.0, 66.0), "RASHOD");
        assert_eq!(
            (dials.thrust.start, dials.thrust.sweep, dials.thrust.scale),
            (270.0, 225.0, 0.8)
        );
        assert_eq!(dials.thrust.sprite, "avion_arrow_02");
        assert_eq!((dials.altitude.x, dials.altitude.y), (271.0, 156.0));
        assert_eq!(
            (
                dials.altitude.start,
                dials.altitude.sweep,
                dials.altitude.scale
            ),
            (270.0, 180.0, 0.85)
        );
        assert_eq!(dials.altitude.sprite, "avion_arrow_04");
        assert_eq!((dials.temperature.x, dials.temperature.y), (274.0, 271.0));
        assert_eq!(
            (
                dials.temperature.start,
                dials.temperature.sweep,
                dials.temperature.scale
            ),
            (150.0, 285.0, 1.0)
        );
        assert_eq!(dials.temperature.sprite, "avion_arrow_04");
        assert_eq!((dials.fuel.x, dials.fuel.y), (367.0, 160.0));
        assert_eq!(
            (dials.fuel.start, dials.fuel.sweep, dials.fuel.scale),
            (150.0, 330.0, 0.5)
        );
        assert_eq!(dials.fuel.sprite, "avion_arrow_07");

        let engines = &layout.gun_dials;
        let places: Vec<(GunSource, u8, f32, f32, [f32; 2])> = engines
            .gauges
            .iter()
            .map(|gauge| (gauge.source, gauge.group, gauge.x, gauge.y, gauge.lamp))
            .collect();
        assert_eq!(
            places,
            vec![
                (GunSource::Magazine, 0, 493.0, 161.0, [524.0, 187.0]),
                (GunSource::Magazine, 1, 602.0, 162.0, [634.0, 187.0]),
                (GunSource::Ammo, 0, 494.0, 228.0, [525.0, 255.0]),
                (GunSource::Ammo, 1, 604.0, 228.0, [635.0, 255.0]),
            ],
            "the upper pair is the magazines, the lower pair the current ammo"
        );
        assert_eq!(engines.lamp_size, 13.0);
        for gauge in &engines.gauges {
            assert_eq!(
                (gauge.start, gauge.sweep, gauge.scale),
                (-90.0, 180.0, 0.75)
            );
            assert_eq!(gauge.sprite, "avion_arrow_04");
        }

        let lamps = &layout.lamps;
        assert_eq!(lamps.sprite, "fire");
        assert_eq!(lamps.art_size, None, "32 x 32 read from the sprite");
        assert_eq!(lamps.colour, Colour(0xffff_6030));
        assert_eq!(lamps.temperature.at, [324.0, 313.0]);
        assert_eq!(lamps.temperature.size, 17.0);
        assert_eq!(lamps.fire.at, [689.0, 313.0]);
        assert_eq!(lamps.fire.size, 13.0);
        assert_eq!(lamps.charge.at, [934.0, 136.0]);
        assert_eq!(lamps.charge.size, 14.0);
    }

    #[test]
    fn one_moved_number_moves_one_needle() {
        let layout: LargeLayout = serde_json::from_str(
            r#"{ "dials": {
                "thrust": { "draw": true, "x": 94.0, "y": 66.0, "start": 270.0, "sweep": 225.0,
                            "scale": 0.8, "sprite": "avion_arrow_02" },
                "altitude": { "draw": true, "x": 271.0, "y": 156.0, "start": 270.0,
                              "sweep": 180.0, "scale": 0.85, "sprite": "avion_arrow_04" },
                "temperature": { "draw": true, "x": 274.0, "y": 271.0, "start": 150.0,
                                 "sweep": 285.0, "scale": 1.0, "sprite": "avion_arrow_04" },
                "fuel": { "draw": true, "x": 367.0, "y": 160.0, "start": 150.0, "sweep": 330.0,
                          "scale": 0.5, "sprite": "avion_arrow_07" } } }"#,
        )
        .expect("parses");
        assert_eq!(layout.dials.thrust.x, 94.0);
        assert_eq!(
            layout.dials.altitude.x, 271.0,
            "the other dials stay default"
        );
        assert_eq!(layout.gun_dials, GunDials::default());
    }

    #[test]
    fn a_missing_dial_key_is_an_error_not_a_hidden_gauge() {
        // An incomplete dial object is rejected; the mod then keeps the defaults and says so.
        assert!(serde_json::from_str::<Dials>(r#"{ "thrust": { "x": 94.0 } }"#).is_err());
        // A misspelt key is rejected too, instead of drawing a silently different gauge.
        assert!(serde_json::from_str::<Lamps>(r#"{ "temprature": { "at": [1, 2] } }"#).is_err());
    }

    #[test]
    fn draw_false_hides_a_gauge() {
        let layout: LargeLayout =
            serde_json::from_str(r#"{ "gun_dials": { "draw": false } }"#).expect("parses");
        assert!(!layout.gun_dials.draw);
        assert_eq!(layout.gun_dials.gauges, GunDials::default().gauges);
    }

    #[test]
    fn a_colour_reads_hex_and_rgb() {
        let parse = |text: &str| serde_json::from_str::<Colour>(text).expect("parses");
        assert_eq!(parse(r#""0xffff6030""#), Colour(0xffff_6030));
        assert_eq!(parse("\"#ff6030\""), Colour(0xffff_6030), "RGB is opaque");
        assert_eq!(parse(r#""0x80ff6030""#), Colour(0x80ff_6030));
        assert_eq!(parse("4294926384"), Colour(0xffff_6030), "the raw value");
        assert!(serde_json::from_str::<Colour>(r#""0x6030""#).is_err());
        assert!(serde_json::from_str::<Colour>(r#""pink""#).is_err());
        assert_eq!(
            serde_json::to_string(&Colour(0xffff_6030)).unwrap(),
            "\"0xffff6030\""
        );
    }

    #[test]
    fn the_needle_angle_is_the_120_formula() {
        let dial = &LargeLayout::default().dials.fuel;
        // 150 + 0..330 - 180 = -30 .. 300 degrees.
        assert!((dial.rotation(180.0, 0.0).to_degrees() + 30.0).abs() < 1e-3);
        assert!((dial.rotation(180.0, 1.0).to_degrees() - 300.0).abs() < 1e-3);
        assert!((dial.rotation(180.0, 2.0).to_degrees() - 300.0).abs() < 1e-3);
        assert!((dial.rotation(180.0, f32::NAN).to_degrees() + 30.0).abs() < 1e-3);
        // A needle that points up at rotation 0 needs no offset at all.
        assert!((dial.rotation(0.0, 0.0).to_degrees() - 150.0).abs() < 1e-3);
    }

    #[test]
    fn a_gun_needle_is_left_at_zero_and_right_at_a_full_magazine() {
        let gauge = &GunDials::default().gauges[0];
        // With no art offset the sweep is literal: -90 deg (left) at empty, +90 (right) at full.
        assert_eq!(gauge.rotation(0.0, 0.0).to_degrees(), -90.0);
        assert_eq!(gauge.rotation(0.0, 0.5).to_degrees(), 0.0, "half full");
        assert_eq!(gauge.rotation(0.0, 1.0).to_degrees(), 90.0);
        assert_eq!(gauge.rotation(0.0, 3.0).to_degrees(), 90.0, "clamped");
        assert_eq!(gauge.rotation(0.0, f32::NAN).to_degrees(), -90.0);
        // The stock art points down, so the 1.2.0 offset simply rotates the same sweep by 180.
        let wrap = |degrees: f32| ((degrees % 360.0) + 360.0) % 360.0;
        assert_eq!(wrap(gauge.rotation(180.0, 0.0).to_degrees()), 90.0);
        assert_eq!(wrap(gauge.rotation(180.0, 1.0).to_degrees()), 270.0);
    }

    #[test]
    fn a_gun_gauge_names_its_pool_and_group() {
        let layout: LargeLayout = serde_json::from_str(
            r#"{ "gun_dials": { "gauges": [
                { "draw": true, "source": "ammo", "group": 1, "x": 1.0, "y": 2.0,
                  "start": -90.0, "sweep": 180.0, "scale": 0.75, "sprite": "avion_arrow_04",
                  "lamp": [3.0, 4.0] },
                { "draw": false, "source": "magazine", "group": 0, "x": 1.0, "y": 2.0,
                  "start": -90.0, "sweep": 180.0, "scale": 0.75, "sprite": "avion_arrow_04",
                  "lamp": [3.0, 4.0] },
                { "draw": true, "source": "magazine", "group": 1, "x": 1.0, "y": 2.0,
                  "start": -90.0, "sweep": 180.0, "scale": 0.75, "sprite": "avion_arrow_04",
                  "lamp": [3.0, 4.0] },
                { "draw": true, "source": "ammo", "group": 0, "x": 1.0, "y": 2.0,
                  "start": -90.0, "sweep": 180.0, "scale": 0.75, "sprite": "avion_arrow_04",
                  "lamp": [3.0, 4.0] } ] } }"#,
        )
        .expect("parses");
        let gauges = &layout.gun_dials.gauges;
        assert_eq!((gauges[0].source, gauges[0].group), (GunSource::Ammo, 1));
        assert!(!gauges[1].draw);
        assert_eq!((gauges[3].source, gauges[3].group), (GunSource::Ammo, 0));
        // The names are the ones the config writes.
        assert_eq!(GunSource::Magazine.name(), "magazine");
        assert_eq!(GunSource::Ammo.name(), "ammo");
        assert!(serde_json::from_str::<GunSource>(r#""mag""#).is_err());
    }

    #[test]
    fn a_gun_gauge_object_has_to_be_complete() {
        // `group` is the easy one to forget, so make sure its absence is loud.
        assert!(serde_json::from_str::<GunGauge>(
            r#"{ "draw": true, "source": "magazine", "x": 1.0, "y": 2.0, "start": -90.0,
                 "sweep": 180.0, "scale": 0.75, "sprite": "avion_arrow_04", "lamp": [3.0, 4.0] }"#
        )
        .is_err());
    }

    #[test]
    fn the_panels_fit_inside_their_windows() {
        let windows = Windows::default();
        let scale = windows.fit_scale(windows.player);
        assert!((scale - 0.6).abs() < 1e-4, "350x300 into 210x210");
        let scale = windows.fit_scale(windows.target);
        assert!((scale - 145.0 / 300.0).abs() < 1e-4, "height-bound");
    }

    #[test]
    fn non_finite_numbers_fall_back_to_the_defaults() {
        let mut layout = LargeLayout::default();
        layout.dials.thrust.x = f32::NAN;
        layout.windows.target[2] = f32::INFINITY;
        layout.frame.above_panel = f32::NEG_INFINITY;
        layout.gun_dials.gauges[3].lamp[1] = f32::NAN;
        layout.lamps.charge.size = f32::INFINITY;
        layout.lamps.art_size = Some(f32::NAN);
        assert_eq!(layout.sanitised(), LargeLayout::default());

        let mut small = SmallLayout::default();
        small.screen_cutout[0] = f32::NAN;
        small.dials.fuel.y = f32::INFINITY;
        assert_eq!(small.sanitised(), SmallLayout::default());
    }

    #[test]
    fn a_round_trip_keeps_the_layout() {
        let layout = LargeLayout::default();
        let text = serde_json::to_string(&layout).expect("serialises");
        assert_eq!(
            serde_json::from_str::<LargeLayout>(&text).expect("parses"),
            layout
        );
        let layout = SmallLayout::default();
        let text = serde_json::to_string(&layout).expect("serialises");
        assert_eq!(
            serde_json::from_str::<SmallLayout>(&text).expect("parses"),
            layout
        );
    }
}
