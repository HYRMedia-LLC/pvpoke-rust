//! The rule cases of the team ranker.

use super::*;
use crate::test_data::game_master as data_gm;

fn member(id: &str) -> Pokemon<'static> {
    let arena = Arena::new(1500, 50.0);
    let mut p = Pokemon::new(data_gm(), id, 0, &arena).expect("species");
    p.initialize_at_cp(&arena).expect("initialize");
    pokemon::auto_select_moves(&mut p, 2, &arena).expect("moves");
    p
}

fn great(cup: &Cup) -> League<'_> {
    League {
        cp: 1500,
        level_cap: None,
        cup,
    }
}

/// A rank call with an empty team or an unknown cup has no result.
#[test]
fn rank_errors() {
    let gm = data_gm();
    let all = gm.cup_by_name("all").unwrap();
    let mut pk = vec![member("azumarill")];
    let mut r = Ranker::new(gm, None);
    let empty = r.rank(&mut pk, &[], &great(all), &[], Context::Matrix);
    assert_eq!(empty.unwrap_err(), Error::EmptyTeam);
    let unknown = Cup {
        name: "no-such-cup".to_string(),
        ..Cup::default()
    };
    let res = r.rank(&mut pk, &[0], &great(&unknown), &[], Context::Matrix);
    assert!(matches!(res, Err(Error::UnknownCup(_))));
}

/// The start energy is the energy of the whole fast moves that fit in the start turns, at most 100; the start
/// HP is the floor of the HP fraction; the default bait, cooldown, timing and buffs keep the Pokemon not custom.
#[test]
fn apply_settings() {
    let mut p = member("medicham");
    let fm = p.mv(p.fast_move.unwrap()).clone();
    for turns in 0..40 {
        let s = Settings {
            start_energy: turns,
            start_hp: 0.5,
            ..Settings::default()
        };
        apply_settings_to_pokemon(&s, &mut p).unwrap();
        let mut moves = 0;
        while (moves + 1) * fm.cooldown() <= turns * 500 {
            moves += 1;
        }
        assert_eq!(
            p.start_energy,
            (moves * fm.energy_gain()).min(100),
            "{turns} turns"
        );
        assert_eq!(p.start_hp, p.stats.hp / 2);
    }
    assert!(!p.is_custom);
}

/// With `keep_timeline`, each matchup keeps the timeline of its battle, which ends with the faint of a side when
/// a side has no HP; the ratings are the ratings without a timeline.
#[test]
fn matrix_timeline() {
    let gm = data_gm();
    let all = gm.cup_by_name("all").unwrap();
    let rank = |keep: bool| {
        let mut pk = vec![member("medicham"), member("azumarill")];
        let mut r = Ranker::new(gm, None);
        r.targets = vec![0];
        r.keep_timeline = keep;
        r.rank(&mut pk, &[1], &great(all), &[], Context::Matrix)
            .unwrap()
    };
    let (with, without) = (rank(true), rank(false));
    let (m, plain) = (
        &with.rankings[0].matchups[0],
        &without.rankings[0].matchups[0],
    );
    assert_eq!((m.rating, m.time), (plain.rating, plain.time));
    assert!(plain.timeline.is_empty());
    let last = m.timeline.last().expect("a timeline");
    assert_eq!(last.kind, crate::battle::EventKind::Faint);
    assert!(
        m.timeline
            .iter()
            .any(|e| matches!(e.kind, crate::battle::EventKind::Fast(..)))
    );
}

/// The order is total: a NaN is below every number, so numbers that differ never both equal a third value.
#[test]
fn cmp_f64_is_a_total_order() {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let values = [f64::NAN, f64::NEG_INFINITY, -1.0, -0.0, 0.0, 500.0];
    for a in values {
        for b in values {
            assert_eq!(cmp_f64(a, b), cmp_f64(b, a).reverse(), "{a} and {b}");
            for c in values {
                if cmp_f64(a, b) == Equal && cmp_f64(b, c) == Equal {
                    assert_eq!(cmp_f64(a, c), Equal, "{a}, {b} and {c}");
                }
            }
        }
    }
    assert_eq!(
        (cmp_f64(f64::NAN, -1.0), cmp_f64(1.0, 0.0)),
        (Less, Greater)
    );
}

/// The numbers are from PvPoke: each battle starts with the damage that Aura Wheel has from the last form change, also
/// against the next team member.
#[test]
fn a_form_move_keeps_its_damage_between_matchups() {
    let gm = data_gm();
    let arena = Arena::new(10000, 50.0);
    let mut pk = Vec::from(
        [
            ["inkay_shadow", "TACKLE", "FRUSTRATION", "none"],
            ["phanpy", "ROCK_SMASH", "BODY_SLAM", "none"],
            ["calyrex_ice_rider", "CONFUSION", "AVALANCHE", "PSYCHIC"],
            [
                "morpeko_hangry",
                "THUNDER_SHOCK",
                "AURA_WHEEL_DARK",
                "SEED_BOMB",
            ],
        ]
        .map(|[id, fast, first, second]| {
            let mut p = Pokemon::new(gm, id, 0, &arena).unwrap();
            p.initialize_at_cp(&arena).unwrap();
            pokemon::select_moveset(&mut p, Some(fast), Some(&[first, second]), &arena).unwrap();
            p
        }),
    );
    let mut r = Ranker::new(gm, None);
    r.targets = vec![2, 3];
    r.shield_mode = ShieldMode::Average;
    let league = League {
        cp: 10000,
        level_cap: None,
        cup: gm.cup_by_name("all").unwrap(),
    };
    let result = r
        .rank(&mut pk, &[0, 1], &league, &[], Context::Matrix)
        .unwrap();
    let rows = result.rankings.iter().map(|c| {
        let m = [0, 1].map(|i| (c.matchups[i].rating, c.matchups[i].time));
        (c.rating, m)
    });
    assert_eq!(
        rows.collect::<Vec<_>>(),
        [
            (903, [(862, 44500), (945, 21000)]),
            (769, [(867, 30500), (671, 56000)])
        ]
    );
}
