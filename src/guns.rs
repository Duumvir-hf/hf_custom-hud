//! The two fire groups a gun gauge reads: their magazine load and their current ammo pool.
//!
//! Group `0` is the left mouse button, group `1` the right; both are `Link` vectors on the creature
//! (`+0x13a8` / `+0x13c0`, stride `0x18`, the gun part at `+8`). Those are the same lists the game
//! fires and reloads, and the same ones `Creature_ResetWeaponReloadTimers` walks.
//!
//! Per gun (`docs/DESIGN.md` §9 has the field table):
//!
//! * `+0x860` is the rounds in the magazine (a float; `FireGun` decrements it), `Stats +0x148` its
//!   size, `+0x864` the reload timer and `Stats +0x14c` the time one **round** takes. Rounds are
//!   loaded one at a time, so `1 - timer / (load_time / magazine)` is exactly how much of the next
//!   round is loaded - that is what lets the needle travel with the reload instead of stepping when
//!   the round lands.
//! * `+0x850`/`+0x858` is the ammo the guns are loaded with **now** and its reserve, `+0x860` the
//!   rounds already in the magazines. `+0x854`/`+0x85c` is the *other* type the player picked, which
//!   `Gun_SwapAmmoCounters` (`0x1401b6e00`) rotates into the current slot when the pool runs dry.
//!
//! The ammo gauge therefore reads the **current** pool and nothing else - no attempt to work out
//! whether the round is "special": `reserve + loaded` over the largest count that pool has had in
//! this battle. Default HE is minted 9999 rounds per gun, so its needle sits at the top of the dial
//! and barely creeps; a bought type falls as it is fired. The capacity is remembered per gun **and
//! ammo index**, so the readout survives an ammo switch instead of jumping.

use std::sync::Mutex;

use crate::layout::GunSource;
use crate::{config, hud, mem};

/// The creature's two gun lists: left mouse button, right mouse button.
pub(crate) const GROUP_OFFSETS: [usize; 2] = [0x13a8, 0x13c0];

/// Gun part: the current ammo and its reserve, and the reload state.
const OFF_AMMO_CURRENT: usize = 0x850;
const OFF_RESERVE: usize = 0x858;
const OFF_LOADED: usize = 0x860;
const OFF_RELOAD_TIMER: usize = 0x864;

/// Stats: the rounds a magazine holds and the time one round takes to load, in seconds.
const OFF_STATS_MAGAZINE: usize = 0x148;
const OFF_STATS_LOAD_TIME: usize = 0x14c;

/// Far past any flown design; a longer list is truncated.
const MAX_GUNS: usize = 32;

/// One fire group, already turned into the two gauge fractions.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Group {
    /// Rounds in the group's magazines, the one being loaded included, over their total size.
    pub(crate) magazine: f32,
    /// The current ammo pool, over what it held when the battle started.
    pub(crate) ammo: f32,
    /// Some gun of the group has ammo with a known pool (so the ammo gauge means something).
    pub(crate) ammo_active: bool,
    /// Some gun of the group is loading a round.
    pub(crate) reloading: bool,
    /// How many guns were read.
    pub(crate) guns: usize,
}

impl Group {
    /// The fraction that a gauge reading `source` shows for this group.
    pub(crate) fn fraction(&self, source: GunSource) -> f32 {
        match source {
            GunSource::Magazine => self.magazine,
            GunSource::Ammo => self.ammo,
        }
    }
}

/// One pool's capacity, remembered for this battle.
#[derive(Clone, Copy)]
struct Capacity {
    gun: usize,
    /// The ammo index this capacity belongs to (the current index changes as the pools rotate).
    index: i32,
    capacity: i32,
}

struct Memory {
    ship: usize,
    capacities: Vec<Capacity>,
    logged: bool,
}

static MEMORY: Mutex<Memory> = Mutex::new(Memory {
    ship: 0,
    capacities: Vec::new(),
    logged: false,
});

fn memory() -> std::sync::MutexGuard<'static, Memory> {
    // A dashboard must not die because a panic poisoned the lock.
    MEMORY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What one gun contributed, before the group is turned into fractions.
#[derive(Clone, Copy, Default)]
struct GunReading {
    loaded: f32,
    magazine: f32,
    /// The round being loaded, as a 0..1 fraction of one round.
    loading: f32,
    reloading: bool,
    /// The ammo the gun is loaded with now: the index, its reserve and how many rounds are left.
    current_index: i32,
    remaining: i32,
}

impl GunReading {
    /// The current pool as (ammo index, rounds left), or `None` for a gun with no ammo set up.
    ///
    /// The loaded rounds are part of the pool: they are the same ammo, and they are what the
    /// magazine reloaded from, so a magazine of 2 with an empty reserve is still 2 rounds.
    fn pool(&self) -> Option<(i32, i32)> {
        if self.current_index <= 0 {
            return None;
        }
        Some((self.current_index, self.remaining))
    }
}

/// The two groups of `ship`, from the live gun lists.
///
/// Call it once per frame: it records the pool capacities as it reads them.
///
/// # Safety
///
/// `ship` must be a live creature; the gun lists are only valid inside a battle.
pub(crate) unsafe fn groups(ship: usize) -> [Group; 2] {
    let mut memory = memory();
    if memory.ship != ship || hud::needles_snapped() {
        // A new battle: forget the previous one's pools and log this one's guns once.
        memory.ship = ship;
        memory.capacities.clear();
        memory.logged = false;
    }
    let verbose = config::get().verbose_logging && !memory.logged;
    let mut groups = [Group::default(); 2];
    for (index, offset) in GROUP_OFFSETS.iter().enumerate() {
        groups[index] = unsafe { read_group(ship, *offset, index, &mut memory, verbose) };
    }
    if verbose {
        memory.logged = true;
    }
    groups
}

/// One group's two fractions.
///
/// # Safety
///
/// `ship` must be a live creature.
unsafe fn read_group(
    ship: usize,
    offset: usize,
    group_index: usize,
    memory: &mut Memory,
    verbose: bool,
) -> Group {
    let mut group = Group::default();
    let mut loaded = 0.0f32;
    let mut magazine = 0.0f32;
    let mut ammo_left = 0i32;
    let mut capacity = 0i32;

    let begin = unsafe { hud::rd::<usize>(ship + offset) };
    let end = unsafe { hud::rd::<usize>(ship + offset + 8) };
    if begin < 0x1_0000 || end <= begin {
        return group;
    }
    let count = ((end - begin) / hud::LINK_STRIDE).min(MAX_GUNS);
    for index in 0..count {
        let record = begin + index * hud::LINK_STRIDE;
        if !mem::readable(record, hud::LINK_STRIDE) {
            continue;
        }
        let part = unsafe { hud::rd::<usize>(record + 8) };
        if part < 0x1_0000 || !mem::readable(part + OFF_LOADED, 8) {
            continue;
        }
        let gun = unsafe { read_gun(part) };
        loaded += gun.loaded + gun.loading;
        magazine += gun.magazine;
        group.reloading |= gun.reloading;
        group.guns += 1;

        let pool = gun.pool();
        if let Some((index, remaining)) = pool {
            ammo_left += remaining;
            let pool_capacity = remember(&mut memory.capacities, part, index, remaining);
            capacity += pool_capacity;
            group.ammo_active |= pool_capacity > 0;
            if verbose {
                log::info!(
                    "hf_dynamic_hud: gun group {group_index} 0x{part:x}: current ammo index \
                     {index}: {remaining} left of {pool_capacity} issued",
                );
            }
        }

        if verbose {
            log::info!(
                "hf_dynamic_hud: gun group {group_index} 0x{part:x}: magazine {:.0} rounds, loaded \
                 {:.2}, reload timer {:.3}s, load time {:.3}s",
                gun.magazine,
                gun.loaded,
                unsafe { hud::rd::<f32>(part + OFF_RELOAD_TIMER) },
                unsafe { hud::part_stat(part, OFF_STATS_LOAD_TIME) }.unwrap_or(0.0),
            );
        }
    }

    group.magazine = hud::fraction(loaded, magazine);
    group.ammo = hud::fraction(ammo_left as f32, capacity as f32);
    group
}

/// # Safety
///
/// `part` must be a live gun part.
unsafe fn read_gun(part: usize) -> GunReading {
    let loaded = unsafe { hud::rd::<f32>(part + OFF_LOADED) }.max(0.0);
    let reserve = unsafe { hud::rd::<i32>(part + OFF_RESERVE) }.max(0);
    let mut gun = GunReading {
        loaded,
        magazine: unsafe { hud::part_stat_int(part, OFF_STATS_MAGAZINE) }
            .unwrap_or(0)
            .max(0) as f32,
        current_index: unsafe { hud::rd::<i32>(part + OFF_AMMO_CURRENT) },
        remaining: reserve + loaded.round().max(0.0) as i32,
        ..GunReading::default()
    };

    let timer = unsafe { hud::rd::<f32>(part + OFF_RELOAD_TIMER) };
    gun.reloading = timer.is_finite() && timer > 0.0;
    if gun.reloading {
        let load_time = unsafe { hud::part_stat(part, OFF_STATS_LOAD_TIME) }.unwrap_or(0.0);
        gun.loading = loading_progress(timer, load_time, gun.magazine);
    }
    gun
}

/// How much of the next round is in the gun, as a 0..1 fraction.
///
/// The reload timer is seeded with `load_time / magazine` for every round and counts down, so the
/// fraction loaded is `1 - timer / (load_time / magazine)`. A magazine smaller than one round or a
/// missing load time means the game cannot be reloading, and reads 0.
fn loading_progress(timer: f32, load_time: f32, magazine: f32) -> f32 {
    if !timer.is_finite() || timer < 0.0 || !(load_time > 0.0) || !(magazine >= 1.0) {
        return 0.0;
    }
    let round_time = load_time / magazine;
    if !(round_time > 0.0) {
        return 0.0;
    }
    (1.0 - timer / round_time).clamp(0.0, 1.0)
}

/// The capacity of one gun's pool: the largest count seen in this battle.
fn remember(capacities: &mut Vec<Capacity>, gun: usize, index: i32, count: i32) -> i32 {
    if let Some(entry) = capacities
        .iter_mut()
        .find(|entry| entry.gun == gun && entry.index == index)
    {
        entry.capacity = entry.capacity.max(count);
        return entry.capacity;
    }
    capacities.push(Capacity {
        gun,
        index,
        capacity: count,
    });
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_takes_the_load_time_over_the_magazine() {
        // `MDL_CANNON_130`: `Stats +0x14c` 1.0 s for 4 rounds -> 0.25 s a round, which is exactly
        // the gun's 240 rpm. `MDL_CANNON_30_6`: 2.0 s for 50 rounds -> 0.04 s.
        assert_eq!(loading_progress(0.25, 1.0, 4.0), 0.0);
        assert_eq!(loading_progress(0.04, 2.0, 50.0), 0.0);
        assert!(loading_progress(0.02, 2.0, 50.0) > 0.0);
    }

    #[test]
    fn the_loading_fraction_runs_from_zero_to_one_over_one_round() {
        // A one-round magazine: the timer starts at the whole reload and reaches zero when loaded.
        let (load_time, magazine) = (5.0, 1.0);
        assert_eq!(loading_progress(5.0, load_time, magazine), 0.0);
        assert_eq!(loading_progress(3.75, load_time, magazine), 0.25);
        assert_eq!(loading_progress(2.5, load_time, magazine), 0.5);
        assert_eq!(loading_progress(1.25, load_time, magazine), 0.75);
        assert_eq!(loading_progress(0.0, load_time, magazine), 1.0);
    }

    #[test]
    fn a_four_round_magazine_steps_a_quarter_at_a_time() {
        // 1.0 s for 4 rounds: each round covers a quarter of the dial in 0.25 s.
        let (load_time, magazine) = (1.0, 4.0);
        assert_eq!(loading_progress(0.25, load_time, magazine), 0.0);
        assert_eq!(loading_progress(0.125, load_time, magazine), 0.5);
        assert!((loading_progress(0.24, load_time, magazine) - 0.04).abs() < 1e-4);
        // The timer never runs past its own round; anything longer reads "not started".
        assert_eq!(loading_progress(0.5, load_time, magazine), 0.0);
    }

    #[test]
    fn a_missing_load_time_or_magazine_does_not_fake_progress() {
        assert_eq!(loading_progress(1.0, 0.0, 4.0), 0.0);
        assert_eq!(loading_progress(1.0, 1.0, 0.0), 0.0);
        assert_eq!(loading_progress(1.0, f32::NAN, 4.0), 0.0);
        assert_eq!(loading_progress(f32::NAN, 1.0, 4.0), 0.0);
        assert_eq!(loading_progress(-1.0, 1.0, 4.0), 0.0);
    }

    #[test]
    fn the_magazine_fraction_is_what_the_user_asked_for() {
        // Magazine 4: 0 rounds left, 2 in, 4 full.
        assert_eq!(hud::fraction(0.0, 4.0), 0.0);
        assert_eq!(hud::fraction(2.0, 4.0), 0.5);
        assert_eq!(hud::fraction(4.0, 4.0), 1.0);
        // A partial round moves the needle without stepping.
        assert_eq!(hud::fraction(1.5, 4.0), 0.375);
        // No magazine (a launcher, an empty group) reads empty rather than full.
        assert_eq!(hud::fraction(0.0, 0.0), 0.0);
    }

    #[test]
    fn the_ammo_gauge_counts_the_current_pool_and_nothing_else() {
        // Default HE: 9999 free rounds, so the needle sits at the top of the dial.
        let he = GunReading {
            loaded: 0.0,
            magazine: 4.0,
            current_index: 3,
            remaining: 9999,
            ..GunReading::default()
        };
        assert_eq!(he.pool(), Some((3, 9999)));
        // A bought type in the same slot reads its own pool.
        let bought = GunReading {
            current_index: 17,
            remaining: 10,
            ..he
        };
        assert_eq!(bought.pool(), Some((17, 10)));
        // Loaded rounds are part of the pool: empty reserve, 2 in the magazine.
        let chambered = GunReading {
            loaded: 2.0,
            current_index: 17,
            remaining: 2,
            ..GunReading::default()
        };
        assert_eq!(chambered.pool(), Some((17, 2)));
        // A gun with no ammo set up contributes nothing (the gauge then reads empty).
        let empty = GunReading {
            current_index: 0,
            remaining: 0,
            ..GunReading::default()
        };
        assert_eq!(empty.pool(), None);
    }

    #[test]
    fn the_capacity_is_the_largest_count_of_that_ammo_index() {
        let mut capacities = Vec::new();
        assert_eq!(remember(&mut capacities, 0x1000, 7, 30), 30);
        assert_eq!(
            remember(&mut capacities, 0x1000, 7, 29),
            30,
            "the max holds"
        );
        // An ammo switch rotates the pools: a different index is its own entry.
        assert_eq!(remember(&mut capacities, 0x1000, 3, 9999), 9999);
        assert_eq!(remember(&mut capacities, 0x1000, 3, 9998), 9999);
        // A later, larger issue of the same ammo raises the capacity (the max, not the first).
        assert_eq!(remember(&mut capacities, 0x1000, 7, 40), 40);
        // Another gun keeps its own entry.
        assert_eq!(remember(&mut capacities, 0x2000, 7, 5), 5);
        assert_eq!(capacities.len(), 3);
    }

    #[test]
    fn a_group_without_guns_reads_empty() {
        let group = Group {
            magazine: 0.25,
            ammo: 0.5,
            ammo_active: true,
            reloading: true,
            guns: 2,
        };
        assert_eq!(group.fraction(GunSource::Magazine), 0.25);
        assert_eq!(group.fraction(GunSource::Ammo), 0.5);
        let none = Group::default();
        assert_eq!(none.fraction(GunSource::Ammo), 0.0);
        assert!(!none.ammo_active);
    }
}
