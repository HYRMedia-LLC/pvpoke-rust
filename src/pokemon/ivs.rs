//! The IV combinations of a species under a CP cap and `MaximizeStat`.

use std::ops::RangeInclusive;

use super::cpm::{CPMS, NUM_CPMS};
use super::stats::set_stats_from_cpm;
use super::{Arena, Ivs, Pokemon, ShadowType};
use crate::gamemaster::Stats;
use crate::order::cmp_f64;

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

/// The IV spreads from 15 down to `floor` in PvPoke's order: HP, then defense, then attack. Spreads with equal
/// stats keep this order in a ranking, so the first one is the rank 1 spread.
pub fn iv_spreads(floor: i32) -> impl Iterator<Item = Ivs> {
    let down = move || (floor..=15).rev();
    down()
        .flat_map(move |hp| down().flat_map(move |def| down().map(move |atk| Ivs { atk, def, hp })))
}

/// Calls `visit` with every spread of `iv_spreads`, in that order, and the index in `CPMS` and the CP of its
/// `highest_level` in `levels`, `None` when no level fits. It is much faster than one `highest_level` call for each
/// spread.
pub fn for_each_highest_level(
    base: Stats,
    floor: i32,
    levels: RangeInclusive<usize>,
    target_cp: i32,
    mut visit: impl FnMut(Ivs, Option<(usize, i32)>),
) {
    let roots = |stat: f64| std::array::from_fn::<f64, 16, _>(|iv| (stat + iv as f64).sqrt());
    let (def_root, hp_root) = (roots(base.def), roots(base.hp));
    let (first, last) = levels.into_inner();
    for hp in (floor..=15).rev() {
        // A lower IV fits at the same level or a higher one, so a search starts at the level of the spread before it:
        // one attack IV higher, or at attack 15 one defense IV higher.
        let mut row_start = first;
        for def in (floor..=15).rev() {
            let mut start = row_start;
            for atk in (floor..=15).rev() {
                let attack = base.atk + f64::from(atk);
                let factor = attack * def_root[def as usize] * hp_root[hp as usize];
                let found = fit(factor, start..=last, target_cp);
                start = found.map_or(start, |(index, _)| start.max(index));
                if atk == 15 {
                    row_start = start;
                }
                visit(Ivs { atk, def, hp }, found);
            }
        }
    }
}

/// `GenerateIVCombinations`: every IV combination (`iv_spreads` from the IV floor) at the highest level that fits
/// the arena CP and this Pokemon's level cap, sorted by `sort` (a stable sort, so ties keep that order) and cut to
/// `count`. A combination is dropped when one of its `filters` stats is below the value. `iv_floor` (0 to 15) 0
/// keeps the floor of the species.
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
    let Some(levels) = level_indexes(p, arena.cp) else {
        return Vec::new();
    };
    // Best first.
    let cmp = |a: f64, b: f64| match order {
        IvOrder::Descending => cmp_f64(b, a),
        IvOrder::Ascending => cmp_f64(a, b),
    };
    let mut best = None;
    let mut out = Vec::with_capacity(if count == 1 { 16 } else { 4096 });
    let floor = lowest_iv(p, iv_floor).max(0);
    for_each_highest_level(p.base_stats, floor, levels, arena.cp, |ivs, found| {
        let Some((index, cp)) = found else { return };
        let c = combination(p.base_stats, ivs, index, cp);
        let v = c.stat(sort);
        if count == 1 {
            if best.is_some_and(|b| cmp(v, b).is_gt()) {
                return;
            }
            best = Some(v);
        }
        if !filters.iter().any(|&(s, v)| c.stat(s) < v) {
            out.push((v, c));
        }
    });
    out.sort_by(|a, b| cmp(a.0, b.0));
    out.truncate(count);
    out.into_iter().map(|(_, c)| c).collect()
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

/// The combination of these IVs at the highest level of `levels` that fits the CP, `None` when no level fits.
/// `levels` holds indexes of `CPMS` (`level_index`). A level whose CP is the limit ends the search, as in PvPoke. When
/// the first level of `levels` is above the CP, the level before it is the result if it fits.
pub fn highest_level(
    base: Stats,
    ivs: Ivs,
    levels: RangeInclusive<usize>,
    target_cp: i32,
) -> Option<IvCombination> {
    let root = |stat: f64, iv: i32| (stat + f64::from(iv)).sqrt();
    let factor = (base.atk + f64::from(ivs.atk)) * root(base.def, ivs.def) * root(base.hp, ivs.hp);
    let (index, cp) = fit(factor, levels, target_cp)?;
    Some(combination(base, ivs, index, cp))
}

/// The index of the highest level of `levels` that fits the CP, with its CP. `factor` is the CP formula without the
/// multiplier.
fn fit(factor: f64, levels: RangeInclusive<usize>, target_cp: i32) -> Option<(usize, i32)> {
    let cp_at = |index: usize| (factor * (CPMS[index] * CPMS[index]) / 10.0).floor() as i32;
    let end = *levels.end();
    let mut index = { levels }.find(|&i| cp_at(i) >= target_cp || i == end)?;
    let mut cp = cp_at(index);
    if cp > target_cp {
        index = index.checked_sub(1)?;
        cp = cp_at(index);
    }
    (cp <= target_cp).then_some((index, cp))
}

fn combination(base: Stats, ivs: Ivs, index: usize, cp: i32) -> IvCombination {
    let cpm = CPMS[index];
    let atk = cpm * (base.atk + f64::from(ivs.atk));
    let def = cpm * (base.def + f64::from(ivs.def));
    let hp = (cpm * (base.hp + f64::from(ivs.hp))).floor();
    IvCombination {
        level: 1.0 + index as f64 / 2.0,
        ivs,
        atk,
        def,
        hp: hp as i32,
        overall: hp * atk * def,
        cp,
    }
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
