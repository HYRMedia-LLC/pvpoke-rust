//! CP, stats, IV combinations and the start HP.

use pvpoke_rust::gamemaster::{LEAGUES, LEVEL_CAPS};
use pvpoke_rust::pokemon::*;
use pvpoke_rust::teamranker::{Settings, apply_settings_to_pokemon};

use crate::draws::{Draws, check};
use crate::{GM, built};

fn pokemon(d: &mut Draws) -> (Arena, Pokemon<'static>) {
    let arena = Arena::new(*d.pick(&LEAGUES), f64::from(*d.pick(&LEVEL_CAPS)));
    let p = built(&d.pick(&GM.pokemon).species_id, &arena);
    (arena, p)
}

/// The search of PvPoke's generateIVCombinations, level by level, for one spread.
fn reference(p: &Pokemon, target_cp: i32, ivs: Ivs) -> Option<(f64, Stats, i32)> {
    let mut level = if target_cp > 500 {
        p.base_level_floor
    } else {
        0.5
    };
    let cp_of = |level| p.calculate_cp(cpm_by_level(level).expect("level"), ivs);
    let mut cp = 0;
    while level < p.level_cap && cp < target_cp {
        level += 0.5;
        cp = cp_of(level);
    }
    if cp > target_cp {
        level -= 0.5;
        cp = cp_of(level);
    }
    let (cpm, b) = (cpm_by_level(level)?, p.base_stats);
    let stats = Stats {
        atk: cpm * (b.atk + f64::from(ivs.atk)),
        def: cpm * (b.def + f64::from(ivs.def)),
        hp: (cpm * (b.hp + f64::from(ivs.hp))).floor() as i32,
    };
    (cp <= target_cp).then_some((level, stats, cp))
}

/// The combinations are PvPoke's: each spread at the level of its search, best first, and spreads with equal stats
/// in the order HP, defense, attack from 15 down.
#[test]
fn iv_combinations_match_the_reference_search() {
    use IvOrder::{Ascending, Descending};
    use IvStat::{Atk, Def, Level, Overall};
    check(0x1F5, 40, |d| {
        let (arena, p) = pokemon(d);
        let (sort, order) = (
            *d.pick(&[Overall, Atk, Def, Level]),
            *d.pick(&[Descending, Ascending]),
        );
        let (count, floor) = (*d.pick(&[4096, 1, 3]), d.below(16) as i32);
        let got = generate_iv_combinations(&p, &arena, sort, order, count, &[], floor);

        let floor = generate_iv_combinations(&p, &arena, sort, order, 4096, &[], floor)
            .iter()
            .flat_map(|c| [c.ivs.atk, c.ivs.def, c.ivs.hp])
            .min()
            .unwrap_or(15);
        let mut want = Vec::new();
        for hp in (floor..=15).rev() {
            for def in (floor..=15).rev() {
                for atk in (floor..=15).rev() {
                    let ivs = Ivs { atk, def, hp };
                    if let Some((level, s, cp)) = reference(&p, arena.cp, ivs) {
                        want.push(IvCombination {
                            level,
                            ivs,
                            atk: s.atk,
                            def: s.def,
                            hp: s.hp,
                            overall: f64::from(s.hp) * s.atk * s.def,
                            cp,
                        });
                    }
                }
            }
        }
        want.sort_by(|a, b| {
            let o = a.stat(sort).total_cmp(&b.stat(sort));
            if order == Descending { o.reverse() } else { o }
        });
        want.truncate(count);
        match got == want {
            true => Ok(()),
            false => Err(format!(
                "{} at {arena:?} by {sort:?} {order:?}, {count} from {floor}: {:?} is not {:?}",
                p.species_id,
                got.first(),
                want.first()
            )),
        }
    });
}

/// PvPoke ranks Medicham 5/15/15 before 5/15/14 at CP 1500: the stat products are equal.
#[test]
fn equal_stat_products_keep_the_spread_order() {
    let arena = Arena::new(1500, 50.0);
    let p = built("medicham", &arena);
    let (sort, order) = (IvStat::Overall, IvOrder::Descending);
    let best = generate_iv_combinations(&p, &arena, sort, order, 2, &[], 0);
    let spread = |hp| Ivs {
        atk: 5,
        def: 15,
        hp,
    };
    assert_eq!([best[0].ivs, best[1].ivs], [spread(15), spread(14)]);
    assert_eq!(best[0].overall, best[1].overall);
    let place = |ivs| iv_spreads(0).position(|s| s == ivs);
    assert!(place(spread(15)) < place(spread(14)));
    assert_eq!(iv_spreads(0).count(), 4096);
}

/// The formulas on base stats give the numbers of the built Pokemon, and one spread gets the level of the full
/// search. The CP is a floor without the minimum of 10; the HP has it.
#[test]
fn formulas_on_base_stats_match_the_pokemon() {
    check(0xC9, 150, |d| {
        let (arena, mut p) = pokemon(d);
        p.ivs = Ivs {
            atk: d.below(16) as i32,
            def: d.below(16) as i32,
            hp: d.below(16) as i32,
        };
        p.set_level(1.0 + d.below(103) as f64 / 2.0);
        p.is_custom = true;
        p.initialize(false, &arena).map_err(|e| e.to_string())?;
        let id = &p.species_id;
        let mut stats = stats_at(p.base_stats, p.ivs, p.cpm);
        if p.dex == 292 {
            stats.hp = 10;
        }
        if stats != p.stats || cp_at(p.base_stats, p.ivs, p.cpm).max(10) != p.cp {
            return Err(format!(
                "{id} at {}: {stats:?} is not {:?}",
                p.level, p.stats
            ));
        }
        let levels =
            level_index(p.base_level_floor).unwrap_or(0)..=level_index(p.level_cap).unwrap();
        let start = if arena.cp > 500 {
            levels.start() + 1
        } else {
            0
        };
        let got = highest_level(p.base_stats, p.ivs, start..=*levels.end(), arena.cp);
        let want = reference(&p, arena.cp, p.ivs).map(|(level, _, cp)| (level, cp));
        if got.map(|c| (c.level, c.cp)) != want {
            return Err(format!("{id} {:?}: {got:?} is not {want:?}", p.ivs));
        }
        Ok(())
    });
}

/// The search over all spreads gives each spread, in order, the result of its own search. The level caps and CP limits
/// include cases where only some spreads fit.
#[test]
fn all_spreads_get_the_level_of_their_own_search() {
    check(0x1EE7, 60, |d| {
        let base = d.pick(&GM.pokemon).base_stats;
        let floor = d.below(16) as i32;
        let first = d.below(20);
        let levels = first..=first + d.below(NUM_CPMS - first);
        let target_cp = *d.pick(&[10, 60, 500, 1500, 2500, 10000]);
        let mut found = Vec::new();
        for_each_highest_level(base, floor, levels.clone(), target_cp, |ivs, level| {
            found.push((ivs, level));
        });
        let own_search = |ivs| {
            let c = highest_level(base, ivs, levels.clone(), target_cp)?;
            Some((level_index(c.level).expect("a level"), c.cp))
        };
        let want: Vec<_> = iv_spreads(floor)
            .map(|ivs| (ivs, own_search(ivs)))
            .collect();
        match found.iter().zip(&want).find(|(got, want)| got != want) {
            _ if found.len() != want.len() => Err(format!("{} spreads", found.len())),
            Some(pair) => Err(format!(
                "{base:?} in {levels:?} at CP {target_cp}: {pair:?}"
            )),
            None => Ok(()),
        }
    });
}

/// A fraction gives the rounded down HP, at least 1, because a start HP of 0 is full HP. The team settings of PvPoke
/// keep the 0.
#[test]
fn a_start_hp_fraction_is_never_full_hp_by_accident() {
    check(0x57, 200, |d| {
        let (_, mut p) = pokemon(d);
        // The first trial is the smallest fraction.
        let fraction = f64::from(d.below(1000) as i32 + 1) / 1000.0;
        let floor = (f64::from(p.stats.hp) * fraction).floor() as i32;
        set_start_hp_fraction(&mut p, fraction);
        if p.start_hp != floor.max(1) {
            return Err(format!("{fraction} of {}: {}", p.stats.hp, p.start_hp));
        }
        let settings = Settings {
            start_hp: fraction,
            ..Settings::default()
        };
        apply_settings_to_pokemon(&settings, &mut p).map_err(|e| e.to_string())?;
        if p.start_hp != floor {
            return Err(format!("settings {fraction}: {}", p.start_hp));
        }
        Ok(())
    });
}
