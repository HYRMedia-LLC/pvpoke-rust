//! The battle forms that scale their stats of the PvPRank rules, checked against player data.

use std::sync::LazyLock;

use crate::gamemaster::{GameMaster, Rules};
use crate::pokemon::*;
use crate::test_data;

static GM: LazyLock<GameMaster> = LazyLock::new(|| {
    let mut gm = test_data::game_master().clone();
    gm.rules = Rules::PvPRank;
    gm
});

/// The CP that a battle form shows: the form's base stats and the IVs at the CP multiplier of its Attack.
fn form_cp(p: &Pokemon, form_id: &str, arena: &Arena) -> (i32, f64) {
    let fs = p.form_stats(form_id, arena).expect("battle form stats");
    let b = GM.pokemon_by_id(form_id).expect("form").base_stats;
    let cpm = fs.atk / (b.atk + f64::from(p.ivs.atk));
    (stats::cp_formula(b.atk, b.def, b.hp, p.ivs, cpm), fs.level)
}

fn at_level(id: &str, ivs: Ivs, level: f64, arena: &Arena) -> Pokemon<'static> {
    let mut p = Pokemon::new(&GM, id, 0, arena).expect("new");
    p.ivs = ivs;
    p.set_level(level);
    stats::set_stats_from_cpm(&mut p);
    p.cp = p.calculate_cp(p.cpm, p.ivs);
    p
}

/// A 15/15/15 Aegislash with 882 CP and 101 HP in Shield Form shows 812 CP in Blade Form in a Great League battle
/// against a team leader, and 742 CP in an Ultra League one. PvPoke's level
/// formulas give 777 and 1,060. The level does not change.
#[test]
fn aegislash_blade_form_cp_matches_player_data() {
    let ivs = Ivs {
        atk: 15,
        def: 15,
        hp: 15,
    };
    for (cap, want) in [(1500, 812), (2500, 742)] {
        let arena = Arena::new(cap, 50.0);
        let p = at_level("aegislash_shield", ivs, 20.0, &arena);
        assert_eq!((p.cp, p.stats.hp), (882, 101), "Shield Form at cap {cap}");
        assert_eq!(
            form_cp(&p, "aegislash_blade", &arena),
            (want, 20.0),
            "Blade Form at cap {cap}"
        );
    }
}

/// Level 40 of Blade Form is level 82 of Shield Form, which is not a level.
#[test]
fn shield_form_without_a_level() {
    let a = Arena::new(1500, 50.0);
    let ivs = Ivs {
        atk: 4,
        def: 14,
        hp: 15,
    };
    let mut b = at_level("aegislash_blade", ivs, 40.0, &a);
    let (stats, fast) = (b.stats, b.fast_move);
    assert_eq!(
        b.change_form("aegislash_shield", &a),
        Err(Error::NoFormStats)
    );
    assert_eq!(b.active_form_id, "aegislash_shield");
    assert_eq!(b.base_stats.atk, 97.0);
    assert_eq!((b.stats, b.fast_move), (stats, fast));
}
