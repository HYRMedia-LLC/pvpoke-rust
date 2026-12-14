//! The IV combinations of a species under a CP cap and `MaximizeStat`.

use std::cmp::Ordering;

use super::cpm::{CPMS, NUM_CPMS};
use super::{Arena, Ivs, Pokemon, ShadowType};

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

impl Pokemon<'_> {
    /// `GenerateIVCombinations`: every IV combination (HP, then defense, then attack IV, from 15 down to the IV
    /// floor) at the highest level that fits the arena CP and this Pokemon's level cap, sorted by `sort` (a
    /// stable sort, so ties keep that order) and cut to `count`. A combination is dropped when one of its
    /// `filters` stats is below the value. `iv_floor` 0 keeps the floor of the species.
    ///
    /// The IV floor: 1 for legendaries and ultra beasts (not wild legendaries), 6 for their shadow forms, then
    /// `iv_floor` when given, 10 for untradeable Pokemon, 2 when RETURN is selected. With `count` 1 a
    /// combination is kept only when it is at least as good as the best so far.
    pub fn generate_iv_combinations(
        &self,
        arena: &Arena,
        sort: IvStat,
        order: IvOrder,
        count: usize,
        filters: &[(IvStat, f64)],
        iv_floor: i32,
    ) -> Vec<IvCombination> {
        let target_cp = arena.cp;
        let mut best = match order {
            IvOrder::Descending => f64::NEG_INFINITY,
            IvOrder::Ascending => f64::INFINITY,
        };
        let legendary = self.has_tag("legendary") || self.has_tag("ultrabeast");
        let mut floor = 0;
        if legendary && !self.has_tag("wildlegendary") {
            floor = 1;
        }
        if legendary && (self.shadow_type == ShadowType::Shadow || self.has_tag("shadow")) {
            floor = 6;
        }
        if iv_floor != 0 {
            floor = iv_floor;
        }
        if self.has_tag("untradeable") {
            floor = 10;
        }
        if self.has_move("RETURN") {
            floor = 2;
        }

        let base = self.base_stats;
        let cp_at = |partial: f64, index: usize| {
            (partial * (CPMS[index] * CPMS[index]) / 10.0).floor() as i32
        };
        let max_index = (((self.level_cap - 1.0) * 2.0).ceil() as i64).min(NUM_CPMS as i64 - 1);
        let start = if target_cp > 500 {
            ((self.base_level_floor - 1.0) * 2.0) as i64
        } else {
            -1 // level 0.5 for Little Cup
        };
        let lo = (start + 1).max(0) as usize;
        if max_index < 0 || lo > max_index as usize {
            return Vec::new();
        }
        let hi = max_index as usize;
        let mut out = Vec::with_capacity(if count == 1 { 16 } else { 4096 });
        for hp_iv in (floor..=15).rev() {
            let sh = (base.hp + f64::from(hp_iv)).sqrt();
            for def_iv in (floor..=15).rev() {
                let sd = (base.def + f64::from(def_iv)).sqrt();
                for atk_iv in (floor..=15).rev() {
                    // Levels are counted in table indexes (level = 1 + index / 2).
                    // First index in [lo..=hi] with cp >= target_cp (or hi if all < target_cp),
                    // matching the original linear scan in O(log N) via binary search.
                    let partial = (base.atk + f64::from(atk_iv)) * sd * sh;
                    let rel = CPMS[lo..=hi].partition_point(|&cpm| {
                        ((partial * (cpm * cpm) / 10.0).floor() as i32) < target_cp
                    });
                    let mut index = (lo + rel).min(hi) as i64;
                    let mut cp = cp_at(partial, index as usize);
                    if cp > target_cp {
                        index -= 1;
                        if index < 0 {
                            continue; // no level fits
                        }
                        cp = cp_at(partial, index as usize);
                    }
                    if cp > target_cp {
                        continue;
                    }
                    let cpm = CPMS[index as usize];
                    let atk = cpm * (base.atk + f64::from(atk_iv));
                    let def = cpm * (base.def + f64::from(def_iv));
                    let hp = (cpm * (base.hp + f64::from(hp_iv))).floor();
                    let c = IvCombination {
                        level: 1.0 + index as f64 / 2.0,
                        ivs: Ivs {
                            atk: atk_iv,
                            def: def_iv,
                            hp: hp_iv,
                        },
                        atk,
                        def,
                        hp: hp as i32,
                        overall: hp * atk * def,
                        cp,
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
                    if filters.iter().any(|&(s, v)| c.stat(s) < v) {
                        valid = false;
                    }
                    if valid {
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

    /// `MaximizeStat`: the IVs and level of the best combination for `sort` under the arena CP and the level
    /// cap (15/15/15 at the level cap when none fits), with the stats again; marks the Pokemon custom. The
    /// moves do not change.
    pub fn maximize_stat(&mut self, sort: IvStat, arena: &Arena) {
        let best = self.generate_iv_combinations(arena, sort, IvOrder::Descending, 1, &[], 0);
        match best.first() {
            Some(c) => {
                self.ivs = c.ivs;
                self.set_level(c.level);
            }
            None => {
                self.ivs = Ivs {
                    atk: 15,
                    def: 15,
                    hp: 15,
                };
                self.set_level(self.level_cap);
            }
        }
        self.set_stats_from_cpm();
        self.hp = self.stats.hp;
        self.start_hp = self.hp;
        self.cp = self.calculate_current_cp();
        self.is_custom = true;
    }
}
