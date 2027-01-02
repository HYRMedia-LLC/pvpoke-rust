//! Behavior tests of the Training AI.

use super::*;
use crate::battle::{Battle, Player, RealTimeBattle, Venue, Weighted};
use crate::gamemaster::{GameMaster, PokemonData};
use crate::pokemon::{Arena, Pokemon, auto_select_moves};
use crate::test_data::game_master as gm;

/// The four levels of PvPoke's AI.
const ARCHETYPES: &[u8] = br#"[
    {"name": "Novice", "level": 0, "energyGuessRange": 15, "reactionTime": 12,
        "strategies": ["DEFAULT", "SHIELD"]},
    {"name": "Rival", "level": 1, "energyGuessRange": 10, "reactionTime": 8,
        "strategies": ["DEFAULT", "SHIELD", "SWITCH_BASIC"]},
    {"name": "Elite", "level": 2, "energyGuessRange": 5, "reactionTime": 4,
        "strategies": ["DEFAULT", "SHIELD", "SWITCH_BASIC", "FARM_ENERGY", "BAIT_SHIELDS"]},
    {"name": "Champion", "level": 3, "energyGuessRange": 0, "reactionTime": 0,
        "strategies": ["DEFAULT", "SHIELD", "SWITCH_BASIC", "SWITCH_FARM", "FARM_ENERGY", "OVERFARM",
            "BAIT_SHIELDS", "WAIT_CLOCK", "PRESERVE_SWITCH_ADVANTAGE", "ADVANCED_SHIELDING",
            "BAD_DECISION_PROTECTION"]}
]"#;

fn archetypes() -> &'static [Archetype] {
    static LEVELS: std::sync::LazyLock<Vec<Archetype>> =
        std::sync::LazyLock::new(|| parse_archetypes(ARCHETYPES).expect("archetypes"));
    &LEVELS
}

/// A new battle of Great League with the teams on it (list indexes of side 0, then of side 1).
fn sides(teams: [&[&str]; 2]) -> (RealTimeBattle, Vec<Pokemon<'static>>, [Vec<usize>; 2]) {
    let b = Battle::new();
    let arena = Arena::new(b.cp, b.level_cap);
    let (mut pk, mut idx) = (Vec::new(), [Vec::new(), Vec::new()]);
    for (side, ids) in teams.iter().enumerate() {
        for id in *ids {
            idx[side].push(pk.len());
            let mut p = Pokemon::new(gm(), id, side, &arena).expect("species");
            p.initialize_at_cp(&arena).expect("initialize");
            auto_select_moves(&mut p, 2, &arena).expect("moves");
            pk.push(p);
        }
    }
    (RealTimeBattle::new(b), pk, idx)
}

fn spec(teams: [Vec<usize>; 2], seed: u32) -> AiBattle {
    AiBattle {
        teams,
        levels: [3, 3],
        priority: 0,
        seed,
        max_time: DEFAULT_MAX_TIME,
    }
}

const TEAM_A: [&str; 3] = ["medicham", "registeel", "lanturn"];
const TEAM_B: [&str; 3] = ["azumarill", "skarmory", "swampert"];

#[test]
fn parse_archetype_file() {
    let a = archetypes();
    assert_eq!(a.len(), 4);
    assert_eq!(a[3].name, "Champion");
    assert!(a[3].has(Strategy::WaitClock) && a[3].has(Strategy::BadDecisionProtection));
    assert!(!a[0].has(Strategy::SwitchBasic) && a[1].has(Strategy::SwitchBasic));
    assert_eq!(parse_archetypes(b"[]"), Err(Error::NoArchetypes));
    assert!(matches!(
        parse_archetypes(br#"[{"name":"x","newField":1}]"#),
        Err(Error::Archetypes(_))
    ));
    assert!(matches!(
        parse_archetypes(b"[{}] []"),
        Err(Error::Archetypes(_))
    ));
    // A strategy name the AI does not know matches no rule.
    let a = parse_archetypes(br#"[{"strategies":["NEW_IDEA","WAIT_CLOCK"]}]"#).unwrap();
    assert_eq!(a[0].strategies, [Strategy::WaitClock]);
}

#[test]
fn rounding() {
    for (x, want) in [
        (2.5, 3.0),
        (-2.5, -2.0),
        (-0.5, 0.0),
        (1.4, 1.0),
        (-1.6, -2.0),
        (0.0, 0.0),
    ] {
        assert_eq!(round_half_up(x), want, "{x}");
    }
}

/// The switch weight of a bench Pokemon: a losing scenario scales down, a win favors the hard counter of a
/// switch-locked opponent, else the softer counter; at least 1.
#[test]
fn switch_weights() {
    assert_eq!(switch_weight(300.0, false), 4.0); // 3^4 / 20 = 4.05
    assert_eq!(switch_weight(700.0, true), 410.0); // 4.5^4 = 410.06
    assert_eq!(switch_weight(700.0, false), 81.0); // 3^4
    assert_eq!(switch_weight(50.0, false), 1.0);
}

/// BAD_DECISION_PROTECTION: the options sorted by weight (stable); the second is dropped when the first is more
/// than 4 times heavier.
#[test]
fn protect_switch() {
    let w = |name, weight| Weighted { name, weight };
    let mut o = vec![w(0, 2.0), w(1, 9.0), w(2, 1.0)];
    protect_switch_options(&mut o);
    assert_eq!(o, [w(1, 9.0), w(2, 1.0)]);
    let mut o = vec![w(0, 2.0), w(1, 8.0), w(2, 2.0)];
    protect_switch_options(&mut o);
    assert_eq!(o, [w(1, 8.0), w(0, 2.0), w(2, 2.0)]);
}

/// An AI battle runs to the end; the same seed gives the same battle; the winner has Pokemon left and the loser
/// none; the faints and the remaining Pokemon add up.
#[test]
fn ai_battle_to_the_end() {
    let run = |seed| {
        let (mut b, mut pk, idx) = sides([&TEAM_A, &TEAM_B]);
        run_ai_battle(&mut b, &mut pk, archetypes(), &spec(idx, seed)).expect("battle")
    };
    let r = run(9);
    assert_eq!(r, run(9));
    let w = r.winner.expect("a winner");
    assert!(r.remaining[w] > 0 && r.remaining[1 - w] == 0);
    assert_eq!(r.result == Some(crate::battle::BattleResult::Win), w == 0);
    for side in 0..2 {
        assert_eq!(r.faints[side].len() + r.remaining[side], 3);
        assert!(
            r.hp[side]
                .iter()
                .zip(&r.max_hp[side])
                .all(|(h, m)| *h <= *m)
        );
    }
    assert!(r.turns > 1 && r.draws > 0 && r.time > r.duration);
}

/// At the start of an AI battle, each lead is its own opponent in the arena of the last scenario battle. The battle
/// still gives the damage against the other lead.
#[test]
fn leads_use_the_damage_against_each_other() {
    let (mut b, mut pk, idx) = sides([&["rhyhorn"], &["slowbro"]]);
    let leads = [idx[0][0], idx[1][0]];
    AiBattleRun::start(
        &mut b,
        &mut pk,
        archetypes(),
        &spec(idx, 9),
        &mut NoAiObserver,
    )
    .expect("start");
    let arena = Arena::new(b.battle.cp, b.battle.level_cap);
    for [p, o] in [leads, [leads[1], leads[0]]] {
        let charged = pk[p].charged_moves;
        for m in pk[p].fast_move.into_iter().chain(charged.iter().flatten()) {
            let expected = pk[p].damage_to(m, &pk[o].defender(), &arena);
            assert_eq!(
                b.battle.damage(&pk, p, o, m),
                expected,
                "{}",
                pk[p].mv(m).id()
            );
        }
    }
}

#[test]
fn ai_battle_bad_input() {
    let (mut b, mut pk, idx) = sides([&TEAM_A, &TEAM_B]);
    let bad = |s: AiBattle, b: &mut RealTimeBattle, pk: &mut [Pokemon]| {
        matches!(
            run_ai_battle(b, pk, archetypes(), &s),
            Err(Error::BadAiBattle(_))
        )
    };
    let mut s = spec(idx.clone(), 1);
    s.priority = 2;
    assert!(bad(s, &mut b, &mut pk));
    assert!(bad(spec([idx[0].clone(), Vec::new()], 1), &mut b, &mut pk));
    assert!(bad(
        spec([idx[1].clone(), idx[0].clone()], 1),
        &mut b,
        &mut pk
    ));
    let mut s = spec(idx.clone(), 1);
    s.levels = [3, 4];
    assert_eq!(
        run_ai_battle(&mut b, &mut pk, archetypes(), &s),
        Err(Error::UnknownLevel(4))
    );
    run_ai_battle(&mut b, &mut pk, archetypes(), &spec(idx.clone(), 1)).expect("battle");
    assert!(bad(spec(idx, 1), &mut b, &mut pk), "a used battle");
}

#[test]
fn ai_battle_time_cap() {
    let (mut b, mut pk, idx) = sides([&TEAM_A, &TEAM_B]);
    let mut s = spec(idx, 1);
    s.max_time = 20000;
    assert_eq!(
        run_ai_battle(&mut b, &mut pk, archetypes(), &s),
        Err(Error::TimeCap)
    );
}

/// RunScenario on a live state: one rating per shield pair, the 4/4/1 weighted average, the fewest own shields
/// with a win, and the state of the call restored; more than 2 shields is an error.
#[test]
fn scenario_on_a_live_state() {
    let (mut b, mut pk, idx) = sides([&TEAM_A, &TEAM_B]);
    let mut obs = NoAiObserver;
    let mut run =
        AiBattleRun::start(&mut b, &mut pk, archetypes(), &spec(idx, 3), &mut obs).expect("start");
    for _ in 0..30 {
        run.step(&mut b, &mut pk).expect("step");
    }
    let (p, o) = (b.battle.slot(0), b.battle.slot(1));
    let before = [p, o].map(|i| (pk[i].hp, pk[i].energy, pk[i].cooldown, pk[i].shields));
    let s = run.ais()[0]
        .run_scenario(&mut b.battle, &mut pk, ScenarioKind::NoBait, p, o)
        .expect("scenario");
    let n = ((pk[p].shields + 1) * (pk[o].shields + 1)) as usize;
    assert_eq!(s.matchups.len(), n);
    let w = [4, 4, 1];
    let (mut sum, mut total, mut k) = (0, 0, 0);
    for i in 0..=pk[p].shields as usize {
        for j in 0..=pk[o].shields as usize {
            sum += s.matchups[k] * w[i] * w[j];
            total += w[i] * w[j];
            k += 1;
        }
    }
    assert_eq!(s.average, f64::from(sum) / f64::from(total));
    let after = [p, o].map(|i| (pk[i].hp, pk[i].energy, pk[i].cooldown, pk[i].shields));
    assert_eq!(before, after);
    assert_eq!((pk[p].index, pk[o].index), (0, 1));
    assert_eq!(b.battle.venues.get(p), Venue::Scenario(0));

    pk[o].shields = 3;
    let r = run.ais()[0].run_scenario(&mut b.battle, &mut pk, ScenarioKind::NoBait, p, o);
    assert_eq!(r, Err(Error::Shields));
}

/// CalculatePotentialDamage: with stack the damage counts floor(energy / cost) times, else once with enough
/// energy; the largest over the charged moves.
#[test]
fn potential_damage() {
    let (mut b, pk, idx) = sides([&["medicham"], &["azumarill"]]);
    let (a, d) = (idx[0][0], idx[1][0]);
    let moves: Vec<_> = pk[a].charged_moves.iter().flatten().collect();
    let each: Vec<(i32, i32)> = moves
        .iter()
        .map(|&m| (pk[a].mv(m).energy(), b.battle.damage(&pk, a, d, m)))
        .collect();
    let best = |f: &dyn Fn(i32, i32) -> i32| each.iter().map(|&(c, dmg)| f(c, dmg)).max().unwrap();
    for energy in [0, 35, 70, 100] {
        let stacked = calculate_potential_damage(&b.battle, &pk, a, d, energy, true).unwrap();
        assert_eq!(
            stacked,
            i64::from(best(&|c, dmg| energy.div_euclid(c) * dmg))
        );
        let once = calculate_potential_damage(&b.battle, &pk, a, d, energy, false).unwrap();
        assert_eq!(
            once,
            i64::from(best(&|c, dmg| if c <= energy { dmg } else { 0 }))
        );
    }
}

/// The damage against a second Pokemon of the other side, which the slots do not hold: the species can have the same
/// damage version as the first one.
#[test]
fn potential_damage_against_a_bench_pokemon() {
    let (b, pk, idx) = sides([&["rhyhorn"], &["venusaur", "skarmory"]]);
    let a = idx[0][0];
    let each = idx[1].iter().map(|&d| {
        let damage = |m| pk[a].damage_to(m, &pk[d].defender(), &Arena::new(1500, 50.0));
        let best = pk[a].charged_moves.iter().flatten().map(damage).max();
        let potential = calculate_potential_damage(&b.battle, &pk, a, d, 100, false).unwrap();
        assert_eq!(potential, i64::from(best.unwrap()), "{}", pk[d].species_id);
        potential
    });
    let [venusaur, skarmory] = <[i64; 2]>::try_from(each.collect::<Vec<_>>()).unwrap();
    assert_ne!(venusaur, skarmory);
}

/// Every Pokemon of a team has 2 shields at the start, and the AI plays the scenarios of the bench with them.
#[test]
fn the_bench_starts_with_two_shields() {
    let (mut b, mut pk, idx) = sides([&TEAM_A, &TEAM_B]);
    let mut obs = NoAiObserver;
    let bench = idx[1][1];
    let run = AiBattleRun::start(&mut b, &mut pk, archetypes(), &spec(idx, 9), &mut obs);
    assert!(pk.iter().all(|p| (p.shields, p.starting_shields) == (2, 2)));
    let lead = b.battle.slot(0);
    let scenario = run.expect("start").ais()[0]
        .run_scenario(&mut b.battle, &mut pk, ScenarioKind::NoBait, lead, bench)
        .expect("scenario");
    assert_eq!(scenario.matchups.len(), 9);
}

/// A large energy with a move that deals more damage than its energy: the result is above the i32 range.
#[test]
fn potential_damage_above_i32() {
    let (mut b, pk, idx) = sides([&["swampert"], &["registeel"]]);
    let (a, d) = (idx[0][0], idx[1][0]);
    let moves: Vec<_> = pk[a].charged_moves.iter().flatten().collect();
    let want = moves
        .iter()
        .map(|&m| {
            i64::from(i32::MAX / pk[a].mv(m).energy()) * i64::from(b.battle.damage(&pk, a, d, m))
        })
        .max()
        .unwrap();
    assert!(want > i64::from(i32::MAX), "{want}");
    let big = calculate_potential_damage(&b.battle, &pk, a, d, i32::MAX, true).unwrap();
    assert_eq!(big, want);
}

/// processStrategy sets the flags of the strategy on the AI's Pokemon in the live battle; DecideAction needs an
/// evaluation first.
#[test]
fn strategy_flags_and_order() {
    let (mut b, mut pk, idx) = sides([&TEAM_A, &TEAM_B]);
    let mut obs = NoAiObserver;
    let mut run =
        AiBattleRun::start(&mut b, &mut pk, archetypes(), &spec(idx, 5), &mut obs).expect("start");
    let p = b.battle.slot(0);
    let ai = &mut run.ais()[0];
    for (t, bait, farm) in [
        (Tactic::Farm, None, true),
        (Tactic::BaitShields, Some(1), false),
        (Tactic::Default, Some(0), false),
        (Tactic::SwitchFarm, None, true),
    ] {
        let before = pk[p].bait_shields;
        ai.process_strategy(&b.battle, &mut pk, t);
        assert_eq!(pk[p].bait_shields, bait.unwrap_or(before), "{t:?}");
        assert_eq!(pk[p].farm_energy, farm, "{t:?}");
        assert_eq!(ai.current_strategy(), Some(t));
    }
    assert_eq!(ai.previous_strategy(), Some(Tactic::Default));
    let mut fresh = Ai::new(0, 3, archetypes()).expect("ai");
    assert_eq!(
        fresh.decide_action(&mut b.battle, &mut pk, 1),
        Err(Error::NoStrategy)
    );
}

/// The game master with other native stat stages for Mimikyu's Busted Form.
fn with_busted_stages(stages: [i32; 2]) -> GameMaster {
    let mut gm = gm().clone();
    let busted = |p: &&mut PokemonData| p.species_id == "mimikyu_busted";
    gm.pokemon
        .iter_mut()
        .find(busted)
        .unwrap()
        .native_stat_buffs = stages;
    gm
}

/// A new live battle of a busted Mimikyu (list Pokemon 0) with the given stat stages against Swampert, with the AI
/// of side 0.
fn busted_mimikyu(gm: &GameMaster, stages: [i32; 2]) -> (Battle, Vec<Pokemon<'_>>, Ai<'static>) {
    let mut b = Battle::new();
    let arena = Arena::new(b.cp, b.level_cap);
    let mut pk: Vec<_> = ["mimikyu", "swampert"]
        .into_iter()
        .enumerate()
        .map(|(side, id)| {
            let mut p = Pokemon::new(gm, id, side, &arena).expect("species");
            p.initialize_at_cp(&arena).expect("initialize");
            auto_select_moves(&mut p, 2, &arena).expect("moves");
            p.set_shields(1);
            p
        })
        .collect();
    b.set_up_simulated_players([Player::new(0), Player::new(1)], pk.len())
        .expect("players");
    b.set_new_pokemon(&mut pk, 0, 0).expect("slot 0");
    b.set_new_pokemon(&mut pk, 1, 1).expect("slot 1");
    pk[0].change_form("mimikyu_busted", &arena).expect("form");
    pk[0].stat_buffs = stages;
    (b, pk, Ai::new(0, 3, archetypes()).expect("ai"))
}

/// The native stages of the active form are a part of the live stages. A scenario plays them one time and gives the
/// live stages back, also at the stage caps and after more scenarios.
#[test]
fn scenarios_count_the_native_stages_once() {
    let plain = with_busted_stages([0, 0]);
    let kinds = [
        ScenarioKind::BothBait,
        ScenarioKind::NeitherBait,
        ScenarioKind::NoBait,
        ScenarioKind::Farm,
    ];
    for stages in [[0, -1], [2, -4], [-4, 4], [1, 0]] {
        let (mut b, mut pk, mut ai) = busted_mimikyu(gm(), stages);
        let (mut plain_b, mut plain_pk, mut plain_ai) = busted_mimikyu(&plain, stages);
        for kind in kinds {
            let s = ai.run_scenario(&mut b, &mut pk, kind, 0, 1).expect("run");
            assert_eq!(pk[0].stat_buffs, stages, "{kind:?}");
            assert_eq!(pk[0].active_form_id, "mimikyu_busted");
            let want = plain_ai
                .run_scenario(&mut plain_b, &mut plain_pk, kind, 0, 1)
                .expect("run without native stages");
            assert_eq!(s, want, "{stages:?} {kind:?}");
        }
        // A later battle starts from the original form with stages inside the caps.
        let arena = Arena::new(b.cp, b.level_cap);
        pk[0].reset(false, &arena).expect("reset");
        assert_eq!(pk[0].active_form_id, "mimikyu");
        let capped = pk[0].stat_buffs.iter().all(|s| s.abs() <= 4);
        assert!(capped, "{:?}", pk[0].stat_buffs);
    }
}
