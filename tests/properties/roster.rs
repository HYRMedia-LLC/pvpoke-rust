//! The Pokemon list of a cup and the reasons that leave a form out.

use pvpoke_rust::gamemaster::*;
use pvpoke_rust::pokemon::{Arena, Pokemon};
use pvpoke_rust::roster::{Exclusion, ListOptions, exclusions, filtered_list, override_moveset};

use crate::GM;
use crate::draws::{Draws, check};

fn filter(d: &mut Draws) -> Filter {
    use FilterType::*;
    let filter_type = *d.pick(&[Type, Id, Tag, Dex, Move, MoveType, Evolution, Cost, Other]);
    let mut value = || match filter_type {
        Type | MoveType => d.pick(&pvpoke_rust::damage::TYPE_NAMES).to_string(),
        Tag => (*d.pick(&["shadow", "mega", "legendary", "starter"])).to_string(),
        Move => (*d.pick(&["RETURN", "COUNTER", "ICE_BEAM", "FRUSTRATION"])).to_string(),
        _ => d.pick(&GM.pokemon).species_id.clone(),
    };
    let values = vec![value(), value(), value()];
    let numbers = match filter_type {
        Dex => vec![1.0, d.below(1000) as f64],
        Cost => vec![*d.pick(&[10000.0, 50000.0, 75000.0, 100000.0])],
        _ => vec![d.below(4) as f64],
    };
    let leagues = if d.flag() { vec![1500] } else { Vec::new() };
    let include_shadows = d.flag();
    Filter {
        filter_type,
        values,
        numbers,
        leagues,
        include_shadows,
    }
}

/// A form is in the list exactly when no rule leaves it out.
#[test]
fn the_list_has_the_forms_without_an_exclusion() {
    let mut pvprank = GM.clone();
    pvprank.rules = Rules::PvPRank;
    check(0xE11, 60, |d| {
        let gm = if d.flag() { &pvprank } else { &*GM };
        let mut cup = d.pick(&gm.cups).clone();
        let arena = Arena::new(*d.pick(&LEAGUES), f64::from(*d.pick(&LEVEL_CAPS)));
        if d.flag() {
            cup.include = (0..d.below(3)).map(|_| filter(d)).collect();
            cup.exclude = (0..d.below(3)).map(|_| filter(d)).collect();
            cup.include_low_stat_product = d.flag();
        }
        let o = ListOptions {
            include: &cup.include,
            exclude: &cup.exclude,
            exclude_by_stat_product: !d.flag(),
            ..ListOptions::default()
        };
        let list = filtered_list(gm, &arena, Some(&cup), &o).map_err(|e| e.to_string())?;
        let mut kept = list.iter().map(|p| p.species_id.as_str()).peekable();
        for data in &gm.pokemon {
            let id = data.species_id.as_str();
            let reasons = exclusions(gm, &arena, Some(&cup), &o, id).map_err(|e| e.to_string())?;
            let listed = kept.next_if_eq(&id).is_some();
            if listed != reasons.is_empty() {
                return Err(format!(
                    "{id} in {} at {arena:?}: listed {listed}, {reasons:?}, {o:?}",
                    cup.name
                ));
            }
        }
        Ok(())
    });
}

#[test]
fn each_rule_has_its_reason() {
    use Exclusion::*;
    let shadows = [Filter {
        filter_type: FilterType::Tag,
        values: vec!["shadow".to_string()],
        numbers: Vec::new(),
        leagues: Vec::new(),
        include_shadows: false,
    }];
    let reasons = |id: &str, cp: i32, exclude: &[Filter]| {
        let o = ListOptions {
            exclude,
            ..ListOptions::default()
        };
        exclusions(&GM, &Arena::new(cp, 50.0), None, &o, id).unwrap()
    };
    assert_eq!(reasons("medicham", 1500, &[]), []);
    assert_eq!(reasons("caterpie", 1500, &[]), [StatProduct]);
    assert_eq!(reasons("swampert_shadow", 1500, &shadows), [Filters]);
    let has = |id: &str, cp: i32, rule| reasons(id, cp, &[]).contains(&rule);
    let first = |f: &dyn Fn(&PokemonData) -> bool| {
        let found = GM.pokemon.iter().find(|p| f(p));
        found.expect("a form").species_id.clone()
    };
    assert!(has(&first(&|p| !p.released), 1500, Unreleased));
    assert!(has(&GM.great_league_ineligible[0], 1500, LeagueBan));
    assert!(!has(&GM.great_league_ineligible[0], 2500, LeagueBan));
    let duplicate = first(&|p| p.has_tag("duplicateeuic"));
    assert!(has(&duplicate, 1500, Duplicate));
    let low = |p: &PokemonData| p.has_tag("shadow") && has(&p.species_id, 500, ShadowLevel);
    first(&low);
}

/// The list gives each form the first override entry of its species in the first set of the league and cup.
#[test]
fn the_list_applies_the_first_override_of_a_species() {
    let arena = Arena::new(1500, 50.0);
    let state = |p: &Pokemon| {
        let ids: Vec<_> = (p
            .fast_move
            .into_iter()
            .chain(p.charged_moves.iter().flatten()))
        .map(|m| p.mv(m).id())
        .collect();
        format!("{} {ids:?} {}", p.species_id, p.weight_modifier)
    };
    check(0x0F, 40, |d| {
        let some: Vec<_> = (0..6).map(|_| d.pick(&GM.pokemon)).collect();
        let entry = |d: &mut Draws| {
            let data = *d.pick(&some);
            let charged = (0..d.below(3)).map(|_| d.pick(&data.charged_moves).clone());
            let charged: Vec<_> = charged.collect();
            OverrideEntry {
                species_id: data.species_id.clone(),
                fast_move: d.flag().then(|| d.pick(&data.fast_moves).clone()),
                fast_move_array: false,
                charged_moves: d.flag().then_some(charged),
                extra_charged_moves: Vec::new(),
                weight: Some(d.below(5) as f64),
                editor_score: None,
                editor_notes: None,
            }
        };
        let sets: Vec<_> = (0..3)
            .map(|_| OverrideSet {
                league: *d.pick(&[1500, 2500]),
                cup: (*d.pick(&["all", "custom"])).to_string(),
                pokemon: (0..8).map(|_| entry(d)).collect(),
            })
            .collect();
        let list = |overrides| {
            let o = ListOptions {
                overrides,
                exclude_by_stat_product: false,
                ..ListOptions::default()
            };
            filtered_list(&GM, &arena, None, &o).map_err(|e| e.to_string())
        };
        for (mut plain, got) in list(None)?.into_iter().zip(list(Some(sets.as_slice()))?) {
            override_moveset(&mut plain, 1500, "all", &sets, &arena).map_err(|e| e.to_string())?;
            if state(&plain) != state(&got) {
                return Err(format!("{} is not {}", state(&got), state(&plain)));
            }
        }
        Ok(())
    });
}
