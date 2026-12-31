//! The alternate results of a matchup: each number is the one of the same battle alone.

use std::collections::HashSet;

use pvpoke_rust::alternates::{Alternates, Moveset, Outcome, movesets, run};
use pvpoke_rust::battle::{Battle, Mulberry32, Policy, ShieldPolicy};
use pvpoke_rust::pokemon::*;
use pvpoke_rust::teamranker;

use crate::draws::{Draws, check};
use crate::{GM, built};

/// The start values of a side.
#[derive(Clone, Copy, Debug)]
struct Start {
    shields: i32,
    /// Turns of the fast move.
    energy: i32,
    hp: f64,
    buffs: [i32; 2],
}

/// A matchup: the species, the selected movesets and baits, and the parts that do not change.
#[derive(Debug)]
struct Case {
    species: [&'static str; 2],
    selected: [Moveset<'static>; 2],
    baits: [i32; 2],
    start: [Start; 2],
    battle: Battle,
}

const LEAGUE: Arena = Arena {
    cp: 1500,
    level_cap: 50.0,
    opponent: None,
};

fn start_energy(p: &mut Pokemon, turns: i32) {
    let fast = p.mv(p.fast_move.expect("fast move"));
    p.start_energy = (turns * 500 / fast.cooldown() * fast.energy_gain()).min(100);
}

impl Case {
    fn draw(d: &mut Draws) -> Case {
        // Species whose moves or form change in a battle, and any others with few movesets.
        const SPECIAL: [&str; 6] = [
            "registeel",
            "aegislash_shield",
            "morpeko_full_belly",
            "mimikyu",
            "cramorant",
            "minior_meteor",
        ];
        let mut side = || {
            let id = if d.flag() {
                *d.pick(&SPECIAL)
            } else {
                d.pick(&GM.pokemon).species_id.as_str()
            };
            let all: Vec<_> = movesets(&built(id, &LEAGUE)).take(41).collect();
            let (id, all) = if all.is_empty() || all.len() > 40 {
                (
                    "azumarill",
                    movesets(&built("azumarill", &LEAGUE)).collect(),
                )
            } else {
                (id, all)
            };
            let mut selected = d.pick(&all).clone();
            match d.below(4) {
                0 => selected.charged.reverse(),
                1 => selected.charged.truncate(1),
                _ => {}
            }
            let start = Start {
                shields: d.below(3) as i32,
                energy: d.below(4) as i32 * 3,
                hp: [1.0, 0.5][d.below(2)],
                buffs: [0, 1].map(|_| d.below(3) as i32 - 1),
            };
            (id, selected, d.below(3) as i32, start)
        };
        let [a, b] = [side(), side()];
        let mut battle = Battle::new();
        if d.flag() {
            battle.policy = Some(Policy {
                shield_mode: *d.pick(&[ShieldPolicy::Always, ShieldPolicy::Ko]),
                overrides: Vec::new(),
            });
            battle.rng = Some(Mulberry32::new(7));
        }
        Case {
            species: [a.0, b.0],
            selected: [a.1, b.1],
            baits: [a.2, b.2],
            start: [a.3, b.3],
            battle,
        }
    }

    fn pokemon(&self, k: usize, m: &Moveset, bait: i32) -> Pokemon<'static> {
        let mut p = built(self.species[k], &LEAGUE);
        select_moveset(&mut p, Some(m.fast), Some(&m.charged), &LEAGUE).expect("moveset");
        let start = self.start[k];
        p.set_shields(start.shields);
        set_start_hp_fraction(&mut p, start.hp);
        p.start_stat_buffs = start.buffs;
        p.bait_shields = bait;
        p
    }

    /// The result of a battle that no other battle came before.
    fn alone(&self, movesets: [&Moveset; 2], baits: [i32; 2]) -> Outcome {
        let mut pk = [0, 1].map(|k| self.pokemon(k, movesets[k], baits[k]));
        let mut b = self.battle.clone();
        for slot in 0..2 {
            b.set_new_pokemon(&mut pk, slot, slot).expect("slot");
            start_energy(&mut pk[slot], self.start[slot].energy);
        }
        b.simulate(&mut pk).expect("battle");
        Outcome {
            rating: b.battle_ratings()[0],
            winner: b.winner().slot,
        }
    }

    fn run(&self, limit: usize) -> Alternates<'static> {
        let pair = [0, 1].map(|k| self.pokemon(k, &self.selected[k], self.baits[k]));
        run(&self.battle, &pair, limit, battle_rating, |k, p| {
            start_energy(p, self.start[k].energy);
            Ok(())
        })
        .expect("run")
    }
}

fn equal<T: PartialEq + std::fmt::Debug>(what: &str, got: T, want: T) -> Result<(), String> {
    if got == want {
        return Ok(());
    }
    Err(format!("{what}: {got:?} is not {want:?}"))
}

fn battle_rating(p: &Pokemon, opponent: &Pokemon) -> i32 {
    p.battle_rating(Some(opponent))
}

const ALL_BAITS: [[i32; 2]; 9] = [
    [0, 0],
    [0, 1],
    [0, 2],
    [1, 0],
    [1, 1],
    [1, 2],
    [2, 0],
    [2, 1],
    [2, 2],
];

/// Each rating of a row, and the baits of the selected movesets, against battles alone.
fn check_rows(case: &Case, a: &Alternates) -> Result<(), String> {
    let baits = ALL_BAITS.map(|b| case.alone(case.selected.each_ref(), b));
    equal("baits", a.baits.as_flattened(), &baits[..])?;
    for (k, side) in a.sides.iter().enumerate() {
        let own: Vec<_> = side.rows.iter().filter(|r| r.selected).collect();
        equal("selected rows", own.len(), 1)?;
        equal("selected", &own[0].moveset, &case.selected[k])?;
        for row in &side.rows {
            let mut pair = case.selected.each_ref();
            pair[k] = &row.moveset;
            let what = format!("side {k} {:?}", row.moveset);
            equal(&what, row.outcome, case.alone(pair, case.baits))?;
            let all = ALL_BAITS.map(|b| case.alone(pair, b).rating);
            let range = (all.iter().min(), all.iter().max());
            equal(&what, (Some(&row.lowest), Some(&row.highest)), range)?;
        }
    }
    Ok(())
}

#[test]
fn an_alternate_result_is_the_battle_alone() {
    check(0xA17, 60, |d| {
        let case = Case::draw(d);
        let result = check_rows(&case, &case.run(100_000));
        result.map_err(|e| format!("{case:?}: {e}"))
    });
}

#[test]
fn a_crossed_run_counts_each_pair_of_movesets() {
    check(0xA18, 12, |d| {
        let case = Case::draw(d);
        let a = case.run(1_000_000);
        let [x, y] = a.sides.each_ref().map(|s| &s.rows);
        for (k, rows, others) in [(0, x, y), (1, y, x)] {
            for row in rows {
                let mut beats = 0;
                for other in others {
                    let mut pair = [&other.moveset; 2];
                    pair[k] = &row.moveset;
                    beats += usize::from(case.alone(pair, case.baits).winner == Some(k));
                }
                equal("beats", row.beats, Some(beats))?;
            }
        }
        equal("battles", a.battles, x.len() * y.len() * 9)
    });
}

/// `species` with its best moves, at 1 shield each.
fn matchup(species: [&str; 2]) -> [Pokemon<'static>; 2] {
    species.map(|id| {
        let mut p = built(id, &LEAGUE);
        auto_select_moves(&mut p, 2, &LEAGUE).expect("moves");
        p.set_shields(1);
        p
    })
}

#[test]
fn a_run_stays_in_its_limit() {
    let b = Battle::new();
    // Whether the rows of each side that are not selected have `beats`.
    for (species, limit, counted) in [
        (["azumarill", "medicham"], 648, [true, true]),
        (["azumarill", "medicham"], 647, [false, false]),
        (["smeargle", "medicham"], 10_000, [true, false]),
        (["mew", "mew"], 100_000, [false, false]),
        (["azumarill", "medicham"], 0, [false, false]),
        (["medicham", "beldum"], 0, [false, false]),
    ] {
        let pair = matchup(species);
        let a = run(&b, &pair, limit, battle_rating, |_, _| Ok(())).expect("run");
        let what = format!("{species:?} {limit}: {} battles", a.battles);
        assert!(a.battles <= limit.max(9), "{what}");
        for (k, side) in a.sides.iter().enumerate() {
            assert!(side.movesets >= movesets(&pair[k]).count(), "{what}");
            let kept = side.rows.len() == 1 && side.rows[0].selected;
            assert!(kept || side.rows.len() == side.movesets, "{what}");
            // The selected moveset meets each moveset of the other side that the run plays.
            let other = &a.sides[1 - k];
            let all = other.rows.len() == other.movesets;
            for r in &side.rows {
                let want = if r.selected { all } else { counted[k] };
                assert_eq!(r.beats.is_some(), want, "{what} {k} {r:?}");
            }
        }
    }
}

#[test]
fn a_selected_moveset_with_one_charged_move_counts_in_the_limit() {
    let pair = matchup(["clefable", "clefable"]).map(|mut p| {
        select_moveset(&mut p, None, Some(&["MOONBLAST"]), &LEAGUE).expect("moves");
        p
    });
    let a = run(&Battle::new(), &pair, 100_000, battle_rating, |_, _| Ok(())).expect("run");
    assert!(a.battles <= 100_000, "{} battles", a.battles);
    for (side, p) in a.sides.iter().zip(&pair) {
        assert_eq!(side.movesets, movesets(p).count() + 1);
        assert_eq!(side.rows.len(), side.movesets);
    }
}

#[test]
fn a_selected_moveset_outside_the_pools_counts_in_the_limit() {
    let twice = |p: &mut Pokemon| p.charged_moves.set(1, p.charged_moves.get(0));
    let empty = |p: &mut Pokemon| p.charged_move_pool.clear();
    for change in [&twice as &dyn Fn(&mut Pokemon), &empty] {
        let mut pair = matchup(["azumarill", "medicham"]);
        change(&mut pair[0]);
        let a = run(&Battle::new(), &pair, 648, battle_rating, |_, _| Ok(())).expect("run");
        assert!(a.battles <= 648, "{} battles", a.battles);
        assert_eq!(a.sides[0].movesets, movesets(&pair[0]).count() + 1);
    }
}

#[test]
fn a_mega_with_an_empty_slot_keeps_its_extra_move() {
    let mut pair = matchup(["clefable_mega", "medicham"]);
    let p = &mut pair[0];
    select_moveset(p, None, Some(&["MOONBLAST"]), &LEAGUE).expect("moves");
    let extra = p.extra_charged_move_pool[0];
    p.charged_moves.set(1, None);
    p.charged_moves.set(2, Some(extra));
    let a = run(&Battle::new(), &pair, 100_000, battle_rating, |_, _| Ok(())).expect("run");
    assert_eq!(a.sides[0].rows.len(), movesets(&pair[0]).count() + 1);

    // A row is the battle alone, with the extra move.
    let row = a.sides[0].rows.iter().find(|r| !r.selected).expect("row");
    let (fast, charged) = (row.moveset.fast, &row.moveset.charged);
    pair[0].charged_moves = ChargedSlots::default();
    select_moveset(&mut pair[0], Some(fast), Some(charged), &LEAGUE).expect("moves");
    pair[0].charged_moves.set(2, Some(extra));
    let mut b = Battle::new();
    for slot in 0..2 {
        b.set_new_pokemon(&mut pair, slot, slot).expect("slot");
    }
    b.simulate(&mut pair).expect("battle");
    assert_eq!(row.outcome.rating, b.battle_ratings()[0]);
}

#[test]
fn a_tie_below_500_is_not_a_win() {
    let mut pair = matchup(["chansey", "chansey"]);
    for (p, fast) in pair.iter_mut().zip(["POUND", "ZEN_HEADBUTT"]) {
        let charged = ["PSYBEAM", "PSYCHIC"];
        select_moveset(p, Some(fast), Some(&charged), &LEAGUE).expect("moves");
        p.set_shields(2);
    }
    let a = run(&Battle::new(), &pair, 100_000, battle_rating, |_, _| Ok(())).expect("run");
    let own = a.sides[1].rows.iter().find(|r| r.selected).expect("row");
    let tie = Outcome {
        rating: 499,
        winner: None,
    };
    assert_eq!(own.outcome, tie);
}

#[test]
fn a_run_rates_as_the_caller_does() {
    let pair = matchup(["sableye", "annihilape"]).map(|mut p| {
        p.set_shields(1);
        p
    });
    let rating = |rate| {
        let a = run(&Battle::new(), &pair, 0, rate, |_, _| Ok(())).expect("run");
        a.sides[0].rows[0].outcome.rating
    };
    assert_eq!(rating(battle_rating), rating(teamranker::rating) + 1);
}

#[test]
fn a_moveset_has_only_moves_that_a_battle_can_use() {
    let none = movesets(&built("ditto", &LEAGUE)).count();
    assert_eq!(none, 0, "Transform gains no energy");
    for species in GM.pokemon.iter().filter(|p| p.species_id != "smeargle") {
        let p = built(&species.species_id, &LEAGUE);
        let mut ids = HashSet::new();
        for m in movesets(&p) {
            let mv = |id: &str| GM.new_move(id).expect("move");
            assert!(mv(m.fast).energy_gain > 0, "{} {m:?}", p.species_id);
            assert!(m.charged.iter().all(|id| mv(id).energy > 0), "{m:?}");
            assert!(ids.insert(format!("{m:?}")), "{} {m:?}", p.species_id);
        }
    }
}

#[test]
fn rows_that_change_the_winner_come_first() {
    let a = run(
        &Battle::new(),
        &matchup(["charizard", "dewgong"]),
        100_000,
        battle_rating,
        |_, _| Ok(()),
    )
    .expect("run");
    for (k, side) in a.sides.iter().enumerate() {
        let selected = side.rows.iter().find(|r| r.selected).expect("selected");
        let keys: Vec<_> = (side.rows.iter())
            .map(|r| {
                (
                    r.outcome.winner == selected.outcome.winner,
                    if k == 0 {
                        -r.outcome.rating
                    } else {
                        r.outcome.rating
                    },
                )
            })
            .collect();
        assert!(keys.is_sorted(), "side {k}: {keys:?}");
        let distinct: HashSet<_> = side
            .rows
            .iter()
            .map(|r| format!("{:?}", r.moveset))
            .collect();
        assert_eq!(distinct.len(), side.rows.len());
    }
}
