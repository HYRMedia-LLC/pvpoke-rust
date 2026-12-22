//! The IV combinations of a species under a CP cap and `MaximizeStat`.

use std::cmp::Ordering;
use std::ops::RangeInclusive;

use super::cpm::{CPMS, NUM_CPMS};
use super::stats::set_stats_from_cpm;
use super::{Arena, Ivs, Pokemon, ShadowType};
use crate::gamemaster::Stats;

/// The stat that orders the IV combinations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IvStat {
    Level,
    Atk,
    Def,
    Hp,
    Overall,
    Cp,
}

/// One IV combination at the highest level that fits the CP cap: `atk`, `def` and `hp` are the stats at
/// `level` (`hp` floored, without the minimum of 10), `overall` is hp * atk * def.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IvCombination {
    pub level: f64,
    pub ivs: Ivs,
    pub atk: f64,
    pub def: f64,
    pub hp: i32,
    pub overall: f64,
    pub cp: i32,
}

impl IvCombination {
    pub fn stat(&self, s: IvStat) -> f64 {
        match s {
            IvStat::Level => self.level,
            IvStat::Atk => self.atk,
            IvStat::Def => self.def,
            IvStat::Hp => f64::from(self.hp),
            IvStat::Overall => self.overall,
            IvStat::Cp => f64::from(self.cp),
        }
    }
}

/// The direction of the order of `generate_iv_combinations`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IvOrder {
    Descending,
    Ascending,
}

/// `GenerateIVCombinations`: every IV combination (HP, then defense, then attack IV, from 15 down to the IV
/// floor) at the highest level that fits the arena CP and this Pokemon's level cap, sorted by `sort` (a
/// stable sort, so ties keep that order) and cut to `count`. A combination is dropped when one of its
/// `filters` stats is below the value. `iv_floor` 0 keeps the floor of the species.
///
/// The IV floor: 1 for legendaries and ultra beasts (not wild legendaries), 6 for their shadow forms, then
/// `iv_floor` when given, 10 for untradeable Pokemon, 2 when RETURN is selected. With `count` 1 a
/// combination is kept only when it is at least as good as the best so far.
pub fn generate_iv_combinations(
    p: &Pokemon,
    arena: &Arena,
    sort: IvStat,
    order: IvOrder,
    count: usize,
    filters: &[(IvStat, f64)],
    iv_floor: i32,
) -> Vec<IvCombination> {
    let mut best = match order {
        IvOrder::Descending => f64::NEG_INFINITY,
        IvOrder::Ascending => f64::INFINITY,
    };
    let Some(levels) = level_indexes(p, arena.cp) else {
        return Vec::new();
    };
    let floor = lowest_iv(p, iv_floor);
    let mut out = Vec::with_capacity(if count == 1 { 16 } else { 4096 });
    for hp in (floor..=15).rev() {
        for def in (floor..=15).rev() {
            for atk in (floor..=15).rev() {
                let ivs = Ivs { atk, def, hp };
                let Some(c) = highest_level(p.base_stats, ivs, &levels, arena.cp) else {
                    continue;
                };
                let mut valid = true;
                if count == 1 {
                    let v = c.stat(sort);
                    valid = match order {
                        IvOrder::Descending => v >= best,
                        IvOrder::Ascending => v <= best,
                    };
                    if valid {
                        best = v;
                    }
                }
                if valid && !filters.iter().any(|&(s, v)| c.stat(s) < v) {
                    out.push(c);
                }
            }
        }
    }
    out.sort_by(|a, b| {
        let o = b
            .stat(sort)
            .partial_cmp(&a.stat(sort))
            .unwrap_or(Ordering::Equal);
        match order {
            IvOrder::Descending => o,
            IvOrder::Ascending => o.reverse(),
        }
    });
    out.truncate(count);
    out
}

/// The IV floor of `generate_iv_combinations`.
fn lowest_iv(p: &Pokemon, iv_floor: i32) -> i32 {
    let tag = |t: &str| p.data.has_tag(t);
    let legendary = tag("legendary") || tag("ultrabeast");
    if p.has_move("RETURN") {
        2
    } else if tag("untradeable") {
        10
    } else if iv_floor != 0 {
        iv_floor
    } else if legendary && (p.shadow_type == ShadowType::Shadow || tag("shadow")) {
        6
    } else if legendary && !tag("wildlegendary") {
        1
    } else {
        0
    }
}

/// The levels to search as indexes of `CPMS` (level = 1 + index / 2), `None` when there are none.
fn level_indexes(p: &Pokemon, target_cp: i32) -> Option<RangeInclusive<usize>> {
    let max_index = (((p.level_cap - 1.0) * 2.0).ceil() as i64).min(NUM_CPMS as i64 - 1);
    let start = if target_cp > 500 {
        ((p.base_level_floor - 1.0) * 2.0) as i64
    } else {
        -1 // level 0.5 for Little Cup
    };
    let lo = (start + 1).max(0) as usize;
    if max_index < 0 || lo > max_index as usize {
        return None;
    }
    Some(lo..=max_index as usize)
}

/// The combination of these IVs at the highest level that fits the CP, `None` when no level fits.
fn highest_level(
    base: Stats,
    ivs: Ivs,
    levels: &RangeInclusive<usize>,
    target_cp: i32,
) -> Option<IvCombination> {
    let sh = (base.hp + f64::from(ivs.hp)).sqrt();
    let sd = (base.def + f64::from(ivs.def)).sqrt();
    let partial = (base.atk + f64::from(ivs.atk)) * sd * sh;
    let cp_at = |cpm: f64| (partial * (cpm * cpm) / 10.0).floor() as i32;
    // The first index with cp >= target_cp (or the last one if all < target_cp), matching the original linear scan
    // in O(log N) via binary search.
    let rel = CPMS[levels.clone()].partition_point(|&cpm| cp_at(cpm) < target_cp);
    let mut index = (levels.start() + rel).min(*levels.end());
    let mut cp = cp_at(CPMS[index]);
    if cp > target_cp {
        index = index.checked_sub(1)?;
        cp = cp_at(CPMS[index]);
    }
    if cp > target_cp {
        return None;
    }
    let cpm = CPMS[index];
    let atk = cpm * (base.atk + f64::from(ivs.atk));
    let def = cpm * (base.def + f64::from(ivs.def));
    let hp = (cpm * (base.hp + f64::from(ivs.hp))).floor();
    Some(IvCombination {
        level: 1.0 + index as f64 / 2.0,
        ivs,
        atk,
        def,
        hp: hp as i32,
        overall: hp * atk * def,
        cp,
    })
}

/// `MaximizeStat`: the IVs and level of the best combination for `sort` under the arena CP and the level
/// cap (15/15/15 at the level cap when none fits), with the stats again; marks the Pokemon custom. The
/// moves do not change.
pub fn maximize_stat(p: &mut Pokemon, sort: IvStat, arena: &Arena) {
    let best = generate_iv_combinations(p, arena, sort, IvOrder::Descending, 1, &[], 0);
    match best.first() {
        Some(c) => {
            p.ivs = c.ivs;
            p.set_level(c.level);
        }
        None => {
            p.ivs = Ivs {
                atk: 15,
                def: 15,
                hp: 15,
            };
            p.set_level(p.level_cap);
        }
    }
    set_stats_from_cpm(p);
    p.hp = p.stats.hp;
    p.start_hp = p.hp;
    p.cp = p.calculate_cp(p.cpm, p.ivs);
    p.is_custom = true;
}
