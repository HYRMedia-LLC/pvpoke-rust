//! The cases of each rule, and random point budgets.

use super::*;

fn sp<'a>(id: &'a str, dex: i32, types: &'a str, tags: &'a [String]) -> Species<'a> {
    Species {
        id,
        group: group_key(dex, "", "", id),
        dex,
        types: types.split('/').collect(),
        tags,
    }
}

fn rules(name: &str, cup: &str) -> Rules {
    parse_json(name, cup.as_bytes()).expect("rules")
}

/// Checks each Pokemon in order: the reason type of each ("" when it joins the team).
fn add(r: &Rules, size: usize, list: &[Species]) -> Vec<&'static str> {
    let mut team = Vec::new();
    list.iter()
        .map(|s| {
            let e = r.entry(s);
            match r.check(&team, &e, size) {
                Some(why) => why.kind(),
                None => {
                    team.push(e);
                    ""
                }
            }
        })
        .collect()
}

fn tags(t: &[&str]) -> Vec<String> {
    t.iter().map(|s| s.to_string()).collect()
}

struct Fixtures {
    mega: Vec<String>,
    legendary: Vec<String>,
    primal: Vec<String>,
}

impl Fixtures {
    fn new() -> Fixtures {
        Fixtures {
            mega: tags(&["mega"]),
            legendary: tags(&["legendary"]),
            primal: tags(&["primal"]),
        }
    }
    fn gengar(&self) -> Species<'_> {
        sp("gengar", 94, "ghost/poison", &[])
    }
    fn gengar_mega(&self) -> Species<'_> {
        sp("gengar_mega", 94, "ghost/poison", &self.mega)
    }
    fn abomasnow(&self) -> Species<'_> {
        sp("abomasnow_mega", 460, "grass/ice", &self.mega)
    }
    fn togekiss(&self) -> Species<'_> {
        sp("togekiss", 468, "fairy/flying", &[])
    }
    fn yveltal(&self) -> Species<'_> {
        sp("yveltal", 717, "dark/flying", &self.legendary)
    }
    fn zacian(&self) -> Species<'_> {
        sp("zacian_crowned_sword", 888, "fairy/steel", &self.legendary)
    }
    fn charizard(&self) -> Species<'_> {
        sp("charizard", 6, "fire/flying", &[])
    }
    fn dialga(&self) -> Species<'_> {
        sp("dialga", 483, "steel/dragon", &self.legendary)
    }
    fn kyogre_primal(&self) -> Species<'_> {
        sp("kyogre_primal", 382, "water/none", &self.primal)
    }
}

/// Without team rules, a team has one member of each species group and at most one Mega or Primal Pokemon.
#[test]
fn defaults() {
    let f = Fixtures::new();
    let r = rules("all", "");
    let list = [
        f.gengar(),
        f.gengar_mega(),
        f.abomasnow(),
        f.kyogre_primal(),
        f.togekiss(),
    ];
    assert_eq!(
        add(&r, 0, &list),
        ["", "duplicateSpeciesGroup", "", "secondMega", ""]
    );
}

/// Every member fits one faction; a Pokemon that fits two can join either.
#[test]
fn factions() {
    let f = Fixtures::new();
    let r = rules(
        "whimsighoul",
        r#"{"teamRules":{"factions":[
        {"name":"Whimsical","pool":[{"filterType":"type","values":["ice","flying","fairy"]}]},
        {"name":"Ghoul","pool":[{"filterType":"type","values":["poison","dark","bug","ghost","fire"]}]}]}}"#,
    );
    assert!(!r.fits(&r.entry(&f.dialga())), "Dialga fits no faction");
    let list = [
        f.yveltal(),
        f.charizard(),
        f.togekiss(),
        f.gengar(),
        f.abomasnow(),
    ];
    assert_eq!(add(&r, 0, &list), ["", "", "", "factionMismatch", ""]);
    let list = [f.gengar(), f.yveltal(), f.togekiss(), f.zacian()];
    assert_eq!(
        add(&r, 0, &list),
        ["", "", "factionMismatch", "factionMismatch"]
    );
}

/// A limit counts the members of its pool: at most max, and the empty slots keep room for min.
#[test]
fn limits() {
    let f = Fixtures::new();
    let r = rules(
        "x",
        r#"{"teamRules":{"maxMegas":0,"limits":[
        {"name":"Legendary","pool":[{"filterType":"tag","values":["legendary"]}],"max":1},
        {"name":"Fairy","pool":[{"filterType":"type","values":["fairy"]}],"min":1}]}}"#,
    );
    let list = [
        f.gengar_mega(),
        f.yveltal(),
        f.dialga(),
        f.gengar(),
        f.charizard(),
        f.togekiss(),
    ];
    let want = ["limitReached", "", "limitReached", "", "limitMinimum", ""];
    assert_eq!(add(&r, 3, &list), want);
}

/// Each slot that stays empty after a pick keeps the floor points.
#[test]
fn points_keep_floor() {
    let f = Fixtures::new();
    let r = rules(
        "x",
        r#"{"tierRules":{"max":11,"floor":1,"tiers":[{"points":6,"pokemon":["dialga"]},{"points":3,"pokemon":["yveltal"]}]}}"#,
    );
    let team = vec![r.entry(&sp("dialga_shadow", 483, "steel/dragon", &[]))];
    let why = r.check(&team, &r.entry(&f.yveltal()), 6);
    assert_eq!(
        why,
        Some(Reason::PointLimitExceeded {
            cost: 3.0,
            remaining: 1.0
        })
    );
    assert_eq!(r.check(&team, &r.entry(&f.gengar()), 6), None);
}

/// The slots of the team that stay empty keep the floor, also for a pick that costs less than the floor. A
/// selection larger than a team keeps nothing for the slots past the team size.
#[test]
fn the_floor_is_kept_for_the_slots_of_a_team_only() {
    let cheap = [0.0, 2.0, 2.0, 2.0, 0.0, 0.0];
    assert_eq!(first_over_budget(6.0, 2.0, &cheap, 6), Some(0));
    assert_eq!(first_over_budget(6.0, 1.0, &[1.0; 7], 12), Some(6));
}

/// SplitMix64: the random cases of `points_are_decimal`.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Checks a team of `size` picks with the costs `list` against a budget: the index of the first pick that the
/// points block.
fn first_over_budget(budget: f64, floor: f64, list: &[f64], size: usize) -> Option<usize> {
    let r = Rules {
        points: Some(Points {
            budget,
            floor,
            costs: Vec::new(),
        }),
        ..Rules::default()
    };
    let mut team = Vec::new();
    for (i, &cost) in list.iter().enumerate() {
        let e = Entry {
            cost,
            ..Entry::default()
        };
        match r.check(&team, &e, size) {
            Some(why) => {
                assert_eq!(why.kind(), "pointLimitExceeded");
                return Some(i);
            }
            None => team.push(e),
        }
    }
    None
}

/// Costs are decimal numbers: a team that spends exactly the budget is legal, although the binary sum of the
/// costs has a rounding error.
#[test]
fn points_are_decimal() {
    let cases: [(f64, f64, &[f64], usize); 3] = [
        (0.6, 0.0, &[0.1, 0.1, 0.4], 3),
        (1.2, 0.0, &[0.1, 0.1, 1.0], 3),
        (0.6, 0.1, &[0.1; 6], 6),
    ];
    let got = cases.map(|(budget, floor, list, size)| first_over_budget(budget, floor, list, size));
    assert_eq!(got, [None; 3]);
    // The same check in whole hundredths is exact.
    let mut state = 0x00b0_d9e7;
    for case in 0..20_000 {
        let size = 1 + (next(&mut state) % 6) as usize;
        let scale = [1, 10, 100][(next(&mut state) % 3) as usize];
        let floor = next(&mut state) % 50;
        let list: Vec<u64> = (0..size).map(|_| floor + next(&mut state) % 500).collect();
        let sum: u64 = list.iter().sum();
        let budget = (sum + next(&mut state) % 3).saturating_sub(1);
        let mut spent = 0;
        let want = list.iter().enumerate().position(|(i, c)| {
            spent += c;
            spent + (size - i - 1) as u64 * floor > budget
        });
        let decimal = |n: u64| n as f64 / f64::from(scale);
        let costs: Vec<f64> = list.iter().map(|&n| decimal(n)).collect();
        let got = first_over_budget(decimal(budget), decimal(floor), &costs, size);
        assert_eq!(
            got, want,
            "case {case}: {costs:?}, budget {budget}/{scale}, floor {floor}/{scale}"
        );
    }
}

/// The older restrictedPokemon and restrictedPicks fields, with the Shadow form.
#[test]
fn restricted() {
    let f = Fixtures::new();
    let r = rules(
        "x",
        r#"{"restrictedPokemon":["Dialga","yveltal"],"restrictedPicks":1}"#,
    );
    let list = [
        sp("dialga_shadow", 483, "steel/dragon", &[]),
        f.yveltal(),
        f.gengar(),
    ];
    assert_eq!(add(&r, 0, &list), ["", "restrictedPickLimitReached", ""]);
}

/// A restricted id also names the Shadow form and the XS form of the species, in any case, and no other form.
#[test]
fn a_restricted_id_names_the_shadow_and_xs_forms() {
    let r = rules(
        "x",
        r#"{"restrictedPokemon":["Gourgeist"],"restrictedPicks":1}"#,
    );
    // The Pokemon joins a team that has the one restricted pick already.
    let restricted = |id: &str| {
        let team = [sp("gourgeist", 0, "", &[]), sp(id, 711, "", &[])];
        add(&r, 0, &team) == ["", "restrictedPickLimitReached"]
    };
    for id in [
        "gourgeist",
        "GOURGEIST_Shadow",
        "gourgeist_xs",
        "gourgeist_xs_shadow",
    ] {
        assert!(restricted(id), "{id}");
    }
    for id in [
        "gourgeist_small",
        "gourgeist_xs_xs",
        "gourgeist_shadow_shadow",
    ] {
        assert!(!restricted(id), "{id}");
    }
}

/// Each member fills its own slot; a Pokemon of two slots moves to the free one.
#[test]
fn slots() {
    let f = Fixtures::new();
    let r = rules(
        "x",
        r#"{"slots":[{"pokemon":["gengar","yveltal"]},{"pokemon":["gengar"]},{"pokemon":["togekiss"]}]}"#,
    );
    assert_eq!(
        add(&r, 0, &[f.yveltal(), f.gengar(), f.togekiss()]),
        ["", "", ""]
    );
    let r2 = rules(
        "x",
        r#"{"slots":[{"pokemon":["gengar","yveltal"]},{"pokemon":["togekiss"]}]}"#,
    );
    assert_eq!(add(&r2, 0, &[f.gengar(), f.yveltal()]), ["", "slotTaken"]);
    assert!(
        !r2.fits(&r2.entry(&f.charizard())),
        "Charizard is in no slot"
    );
}

/// The Labyrinth Cup (by name) and the teamRules flag: no two members share a type.
#[test]
fn unique_types() {
    let f = Fixtures::new();
    for r in [
        rules("labyrinth", ""),
        rules("x", r#"{"teamRules":{"uniqueTypes":true}}"#),
    ] {
        let list = [f.gengar(), f.yveltal(), f.togekiss(), f.kyogre_primal()];
        assert_eq!(add(&r, 0, &list), ["", "", "sharedType", ""]);
    }
}

/// A team has at most the size that the caller gives.
#[test]
fn team_full() {
    let f = Fixtures::new();
    let r = rules("x", "");
    assert_eq!(
        add(&r, 2, &[f.gengar(), f.yveltal(), f.togekiss()]),
        ["", "", "teamFull"]
    );
}

/// A malformed teamRules object is an error; malformed older fields count as absent.
#[test]
fn parse_errors() {
    for cup in [
        r#"{"teamRules":{"factions":[{"name":"x","pool":[{"filterType":"move","values":["X"]}]}]}}"#,
        r#"{"teamRules":{"factions":[{"name":"x","pool":[]}]}}"#,
        r#"{"teamRules":{"unknown":1}}"#,
        r#"{"teamRules":{"limits":[{"name":"mega","pool":[{"filterType":"tag","values":["x"]}],"max":1}]}}"#,
        r#"{"teamRules":{"limits":[{"name":"x","pool":[{"filterType":"tag","values":["x"]}],"min":2,"max":1}]}}"#,
        r#"{"teamRules":{"points":{"budget":10}},"tierRules":{"max":10}}"#,
        r#"{"teamRules":{"limits":[{"name":"x","pool":[{"filterType":"dex","values":[1]}]}]}}"#,
        r#"{"teamRules":{"size":2}}"#,
        r#"{"teamRules":{"uniqueSpecies":false}}"#,
    ] {
        assert!(parse_json("x", cup.as_bytes()).is_err(), "{cup}: no error");
    }
    let f = Fixtures::new();
    let r = rules(
        "x",
        r#"{"tierRules":false,"restrictedPokemon":["dialga"],"restrictedPicks":1}"#,
    );
    assert!(r.points.is_none(), "a malformed tierRules counts as absent");
    let l = r.limit(LIMIT_RESTRICTED).expect("the restricted limit");
    assert_eq!(l.max, Some(1));
    assert!(r.in_limit(&r.entry(&f.dialga()), LIMIT_RESTRICTED));
    let ok = r#"{"tierRules":false,"teamRules":{"points":{"budget":10}}}"#;
    assert!(parse_json("x", ok.as_bytes()).is_ok());
}
