//! Behavior tests of the Pokemon code.

mod forms;

use super::*;
use crate::test_data::game_master as data_gm;

fn great() -> Arena {
    Arena::new(1500, 50.0)
}

fn built(id: &str) -> Pokemon<'static> {
    let mut p = Pokemon::new(data_gm(), id, 0, &great()).expect("new");
    p.initialize(true, &great()).expect("initialize");
    p
}

fn id_of(p: &Pokemon<'static>, m: Option<MoveId>) -> Option<&'static str> {
    m.map(|m| p.mv(m).id())
}

#[test]
fn select_move_errors_and_rules() {
    let a = great();
    let mut p = built("beedrill_mega");
    let extra = p.mv(p.extra_charged_move_pool[0]).id();
    // The third slot, then "none" in slot 1 leaves an empty slot in the middle.
    select_move(&mut p, MoveSlot::ExtraCharged, extra, 2, false, &a).unwrap();
    select_move(&mut p, MoveSlot::Charged, "none", 1, false, &a).unwrap();
    let s = p.charged_moves;
    assert!(
        s.len() == 3 && s.get(1).is_none() && s.get(2).is_some(),
        "{s:?}"
    );
    // Selecting into slot 0 needs the move of the empty slot 1.
    let first = p.mv(p.charged_move_pool[0]).id();
    assert_eq!(
        select_move(&mut p, MoveSlot::Charged, first, 0, false, &a),
        Err(Error::NilChargedSlot)
    );

    let mut q = built("medicham");
    assert_eq!(
        select_move(&mut q, MoveSlot::Fast, "none", 0, true, &a),
        Err(Error::UnknownMove)
    );
    // Selecting the same charged move twice replaces the other slot with the first other pool move.
    let id = q.mv(q.charged_move_pool[1]).id();
    select_move(&mut q, MoveSlot::Charged, id, 0, false, &a).unwrap();
    select_move(&mut q, MoveSlot::Charged, id, 1, false, &a).unwrap();
    assert_eq!(id_of(&q, q.charged_moves.get(1)), Some(id));
    assert_eq!(q.charged_moves.get(0), Some(q.charged_move_pool[0]));
    // A move outside the pool is added as a custom move and selected.
    select_move(&mut q, MoveSlot::Charged, "HYDRO_PUMP", 1, false, &a).unwrap();
    let last = *q.charged_move_pool.last().unwrap();
    assert_eq!(q.charged_moves.get(1), Some(last));
    assert!(q.mv(last).is_custom);
}

#[test]
fn replace_move_with_an_empty_slot() {
    let a = great();
    let mut p = built("beedrill_mega");
    let (c0, c1, x0) = (
        p.charged_move_pool[0],
        p.charged_move_pool[1],
        p.extra_charged_move_pool[0],
    );
    p.charged_moves = ChargedSlots::of(&[c0, c1, x0]);
    p.charged_moves.set(1, None);
    let (x0_id, c0_id, c1_id) = (p.mv(x0).id(), p.mv(c0).id(), p.mv(c1).id());
    // An empty slot before the match changes nothing.
    assert_eq!(
        replace_move(&mut p, MoveSlot::Charged, x0_id, c1_id, &a),
        Err(Error::NilChargedSlot)
    );
    assert_eq!(p.charged_moves.as_slice(), &[Some(c0), None, Some(x0)]);
    // A match before the empty slot is selected before the duplicate check reaches the empty slot.
    assert_eq!(
        replace_move(&mut p, MoveSlot::Charged, c0_id, c1_id, &a),
        Err(Error::NilChargedSlot)
    );
    assert_eq!(p.charged_moves.as_slice(), &[Some(c1), None, Some(x0)]);
    // The fast slot: nothing for an id that is not selected, or without a fast move.
    let f0 = p.fast_move;
    replace_move(&mut p, MoveSlot::Fast, "NOPE", "SPLASH", &a).unwrap();
    assert_eq!(p.fast_move, f0);
    p.fast_move = None;
    let f0_id = p.mv(f0.unwrap()).id();
    replace_move(&mut p, MoveSlot::Fast, f0_id, "SPLASH", &a).unwrap();
    assert_eq!(p.fast_move, None);
}

#[test]
fn slots_need_energy() {
    use MoveSlot::*;
    for (species, id, slot, index, disallow, want) in [
        (
            "cramorant",
            "GULP_MISSILE_ARROKUDA",
            Charged,
            0,
            false,
            Error::NoEnergyCost,
        ),
        (
            "cramorant",
            "GULP_MISSILE_PIKACHU",
            Charged,
            1,
            true,
            Error::NoEnergyCost,
        ),
        (
            "cramorant",
            "WATER_GUN",
            Charged,
            0,
            false,
            Error::NoEnergyCost,
        ),
        (
            "ampharos_mega",
            "GULP_MISSILE_ARROKUDA",
            Charged,
            2,
            false,
            Error::NoEnergyCost,
        ),
        ("medicham", "TRANSFORM", Fast, 0, false, Error::NoEnergyGain),
        ("medicham", "TRANSFORM", Fast, 0, true, Error::NoEnergyGain),
        ("medicham", "ICE_PUNCH", Fast, 0, false, Error::NoEnergyGain),
    ] {
        let mut p = built(species);
        assert_eq!(
            select_move(&mut p, slot, id, index, disallow, &great()),
            Err(want),
            "{species} {id}"
        );
    }
}

#[test]
fn change_form_to_an_unknown_form() {
    let a = great();
    let mut p = built("cramorant");
    let (name, form) = (p.species_name.clone(), p.active_form_id);
    assert_eq!(p.change_form("variable", &a), Err(Error::UnknownForm));
    assert_eq!((p.species_name.clone(), p.active_form_id), (name, form));
    p.start_form_id = None;
    assert_eq!(p.reset(false, &a), Err(Error::UnknownForm));
}

#[test]
fn stat_buffs_clamp_and_rating() {
    let mut p = built("medicham");
    let multiplier = |p: &Pokemon, stat, start| {
        p.effective_stat(stat, start) / built("medicham").effective_stat(stat, start)
    };
    p.apply_stat_buffs([3, -3]);
    p.apply_stat_buffs([3, -3]);
    assert_eq!(p.stat_buffs, [4, -4]);
    assert_eq!(multiplier(&p, 0, false), 2.0);
    assert_eq!(multiplier(&p, 1, false), 0.5);
    assert_eq!(multiplier(&p, 0, true), 1.0);
    assert_eq!(p.battle_rating(None), 0);
    let mut o = built("azumarill");
    assert_eq!(p.battle_rating(Some(&o)), 500); // both at full HP
    o.hp = 0;
    assert_eq!(p.battle_rating(Some(&o)), 1000);
}

#[test]
fn damage_table_is_the_formula() {
    let mut a = built("medicham");
    let mut d = built("registeel");
    let arena = great().against(d.defender());
    a.reset_moves(&arena);
    let mut table = DamageTable::default();
    let moves: Vec<MoveId> = std::iter::once(a.fast_move)
        .chain(a.charged_moves.iter())
        .flatten()
        .collect();
    // Two passes: the second reads the stored entries.
    for _ in 0..2 {
        for &m in &moves {
            for s in -4..=4 {
                for t in -4..=4 {
                    a.stat_buffs[0] = s;
                    d.stat_buffs[1] = t;
                    let want = a.damage_to(m, &d.defender(), &arena);
                    assert_eq!(table.damage(0, &a, &d, m, &arena), want);
                }
            }
        }
    }
    // A change of the defender's damage inputs invalidates the half.
    a.stat_buffs = [0, 0];
    d.stat_buffs = [0, 0];
    let m = a.fast_move.unwrap();
    let before = table.damage(0, &a, &d, m, &arena);
    d.stats.def /= 2.0;
    stats_changed(&mut d);
    let after = table.damage(0, &a, &d, m, &arena);
    assert!(after > before, "{after} after {before}");
    assert_eq!(after, a.damage_to(m, &d.defender(), &arena));
}

#[test]
fn reset_moves_against_an_opponent() {
    let mut a = built("medicham");
    let d = built("registeel");
    let plain: Vec<i32> = a.moves.iter().map(|m| m.damage).collect();
    a.reset_moves(&great().against(d.defender()));
    let fast = a.fast_move.unwrap();
    assert_eq!(
        a.mv(fast).damage,
        a.damage_to(fast, &d.defender(), &great())
    );
    a.reset_moves(&great());
    let again: Vec<i32> = a.moves.iter().map(|m| m.damage).collect();
    assert_eq!(
        plain, again,
        "without an opponent the damage is floor(power * stab)"
    );
}

#[test]
fn usage_is_sorted_and_sums_to_100() {
    let mut p = built("swampert");
    let u = generate_move_usage(&mut p, 1.0, &great()).unwrap();
    for list in [&u.fast, &u.charged] {
        let v: Vec<f64> = list.iter().map(|m| m.uses.unwrap()).collect();
        assert!(v.windows(2).all(|w| w[0] >= w[1]), "{v:?}");
        let sum: f64 = v.iter().sum();
        assert!((sum - 100.0).abs() <= list.len() as f64, "{sum}");
    }
    let weighted = generate_move_usage(&mut p, 2.0, &great()).unwrap();
    assert_eq!(weighted.fast[0].uses, u.fast[0].uses.map(|v| v * 2.0));
}

#[test]
fn legacy_moves_name_the_moves_that_new_adds() {
    // Every RETURN and FRUSTRATION of a charged pool that the species data does not list is one that `new`
    // added, and `legacy_moves` names exactly those.
    for cp in [500, 1500, 2500, 10000] {
        let arena = Arena::new(cp, 50.0);
        for d in &data_gm().pokemon {
            let p = Pokemon::new(data_gm(), &d.species_id, 0, &arena).expect("new");
            let legacy = legacy_moves(d, cp);
            assert_eq!(&legacy[..d.legacy_moves.len()], d.legacy_moves.as_slice());
            for id in ["RETURN", "FRUSTRATION"] {
                let added = p
                    .charged_move_pool
                    .iter()
                    .filter(|&&m| p.mv(m).id() == id)
                    .count()
                    - d.charged_moves.iter().filter(|m| *m == id).count();
                let named = legacy[d.legacy_moves.len()..]
                    .iter()
                    .filter(|m| **m == id)
                    .count();
                assert_eq!(added, named, "{} at {cp}: {id}", d.species_id);
            }
        }
    }
}

/// With Mega level 4 at CP 10000, `initialize_at_cp` keeps the level cap 50, and `initialize(true)` gives the
/// level cap 52.
#[test]
fn mega_level_4_level_cap_by_initialize_argument() {
    let master = Arena::new(10000, 50.0);
    let mut p = Pokemon::new(data_gm(), "dragonite_mega", 0, &master).expect("new");
    assert_eq!(p.mega_level, 4, "supermega tag");
    p.initialize(true, &master).expect("initialize");
    p.initialize_at_cp(&master).expect("initialize at CP");
    assert_eq!((p.level, p.level_cap), (50.0, 50.0));
    p.initialize(true, &master).expect("initialize");
    assert_eq!((p.level, p.level_cap), (52.0, 52.0));
}

/// Aura Wheel of the other form is not in a pool: a reset in that form keeps the damage of the form change, also when
/// the stat stages are different, and the next change to the form calculates it again.
#[test]
fn a_reset_keeps_the_damage_of_a_form_move() {
    let against = great().against(built("medicham").defender());
    let mut p = built("morpeko_full_belly");
    let charged = ["AURA_WHEEL_ELECTRIC", "PSYCHIC_FANGS"];
    select_moveset(&mut p, None, Some(&charged), &against).unwrap();
    let damages = |p: &Pokemon| [0, 1].map(|i| p.mv(p.charged_moves.get(i).unwrap()).damage);

    p.change_form("morpeko_hangry", &against).unwrap();
    let base = damages(&p);
    p.change_form("morpeko_full_belly", &against).unwrap();
    p.stat_buffs = [4, 0];
    p.change_form("morpeko_hangry", &against).unwrap();
    let raised = damages(&p);
    assert!(raised[0] > base[0] && raised[1] > base[1]);

    p.start_form_id = Some("morpeko_hangry");
    p.reset(false, &against).unwrap();
    assert_eq!((p.stat_buffs, damages(&p)), ([0, 0], [raised[0], base[1]]));
    p.reset_for_battle(&against).unwrap();
    assert_eq!(damages(&p), [raised[0], base[1]]);

    // The battle calculates its damage: it does not read the old one.
    let medicham = built("medicham");
    let wheel = p.charged_moves.get(0).unwrap();
    let mut table = DamageTable::default();
    table.seed_base(0, &p, &medicham);
    assert_eq!(table.damage(0, &p, &medicham, wheel, &great()), base[0]);

    p.change_form("morpeko_full_belly", &against).unwrap();
    p.change_form("morpeko_hangry", &against).unwrap();
    assert_eq!(damages(&p), base);
}

/// A reset also keeps the damage of a `replace_move` that is not a form change, until the next `replace_move`.
#[test]
fn a_reset_keeps_the_damage_of_a_replaced_move() {
    let [medicham, skarmory] =
        ["medicham", "skarmory"].map(|id| great().against(built(id).defender()));
    let mut p = built("rhyhorn");
    let old = p.fast_move.unwrap();
    let old = p.mv(old).id().to_string();
    let damage = |p: &Pokemon| p.mv(p.fast_move.unwrap()).damage;
    replace_move(&mut p, MoveSlot::Fast, &old, "AIR_SLASH", &medicham).unwrap();
    let first = damage(&p);
    p.reset(false, &skarmory).unwrap();
    assert_eq!(damage(&p), first);
    p.reset_for_battle(&skarmory).unwrap();
    assert_eq!(damage(&p), first);

    replace_move(&mut p, MoveSlot::Fast, "AIR_SLASH", "AIR_SLASH", &skarmory).unwrap();
    assert!(damage(&p) < first);
}
