use super::constants::{DOUBLE_RESISTED, RESISTED, SUPER_EFFECTIVE};
use super::types::{NUM_TYPES, Type};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Relation {
    Neutral,
    Weak,
    Resist,
    Immune,
}

/// The attacking types a defending type is weak to, resists and is immune to.
struct Traits {
    weaknesses: &'static [Type],
    resistances: &'static [Type],
    immunities: &'static [Type],
}

use Type::*;

/// PvPoke's type chart, indexed by the defending type (it is not the game chart: do not "fix" it).
const TRAITS: [Traits; NUM_TYPES] = [
    // Bug
    Traits {
        weaknesses: &[Flying, Rock, Fire],
        resistances: &[Fighting, Ground, Grass],
        immunities: &[],
    },
    // Dark
    Traits {
        weaknesses: &[Fighting, Fairy, Bug],
        resistances: &[Ghost, Dark],
        immunities: &[Psychic],
    },
    // Dragon
    Traits {
        weaknesses: &[Dragon, Ice, Fairy],
        resistances: &[Fire, Water, Grass, Electric],
        immunities: &[],
    },
    // Electric
    Traits {
        weaknesses: &[Ground],
        resistances: &[Flying, Steel, Electric],
        immunities: &[],
    },
    // Fairy
    Traits {
        weaknesses: &[Poison, Steel],
        resistances: &[Fighting, Bug, Dark],
        immunities: &[Dragon],
    },
    // Fighting
    Traits {
        weaknesses: &[Flying, Psychic, Fairy],
        resistances: &[Rock, Bug, Dark],
        immunities: &[],
    },
    // Fire
    Traits {
        weaknesses: &[Ground, Rock, Water],
        resistances: &[Bug, Steel, Fire, Grass, Ice, Fairy],
        immunities: &[],
    },
    // Flying
    Traits {
        weaknesses: &[Rock, Electric, Ice],
        resistances: &[Fighting, Bug, Grass],
        immunities: &[Ground],
    },
    // Ghost
    Traits {
        weaknesses: &[Ghost, Dark],
        resistances: &[Poison, Bug],
        immunities: &[Normal, Fighting],
    },
    // Grass
    Traits {
        weaknesses: &[Flying, Poison, Bug, Fire, Ice],
        resistances: &[Ground, Water, Grass, Electric],
        immunities: &[],
    },
    // Ground
    Traits {
        weaknesses: &[Water, Grass, Ice],
        resistances: &[Poison, Rock],
        immunities: &[Electric],
    },
    // Ice
    Traits {
        weaknesses: &[Fighting, Fire, Steel, Rock],
        resistances: &[Ice],
        immunities: &[],
    },
    // Normal
    Traits {
        weaknesses: &[Fighting],
        resistances: &[],
        immunities: &[Ghost],
    },
    // Poison
    Traits {
        weaknesses: &[Ground, Psychic],
        resistances: &[Fighting, Poison, Bug, Fairy, Grass],
        immunities: &[],
    },
    // Psychic
    Traits {
        weaknesses: &[Bug, Ghost, Dark],
        resistances: &[Fighting, Psychic],
        immunities: &[],
    },
    // Rock
    Traits {
        weaknesses: &[Fighting, Ground, Steel, Water, Grass],
        resistances: &[Normal, Flying, Poison, Fire],
        immunities: &[],
    },
    // Steel
    Traits {
        weaknesses: &[Fighting, Ground, Fire],
        resistances: &[
            Normal, Flying, Rock, Bug, Steel, Grass, Psychic, Ice, Dragon, Fairy,
        ],
        immunities: &[Poison],
    },
    // Water
    Traits {
        weaknesses: &[Grass, Electric],
        resistances: &[Steel, Fire, Water, Ice],
        immunities: &[],
    },
];

/// `CHART[defender][attacker]`: weaknesses, then resistances, then immunities, the later list wins.
const CHART: [[Relation; NUM_TYPES]; NUM_TYPES] = build_chart();

const fn build_chart() -> [[Relation; NUM_TYPES]; NUM_TYPES] {
    let mut c = [[Relation::Neutral; NUM_TYPES]; NUM_TYPES];
    let mut d = 0;
    while d < NUM_TYPES {
        let lists = [
            (TRAITS[d].weaknesses, Relation::Weak),
            (TRAITS[d].resistances, Relation::Resist),
            (TRAITS[d].immunities, Relation::Immune),
        ];
        let mut l = 0;
        while l < lists.len() {
            let (types, rel) = lists[l];
            let mut i = 0;
            while i < types.len() {
                c[d][types[i] as usize] = rel;
                i += 1;
            }
            l += 1;
        }
        d += 1;
    }
    c
}

/// The type effectiveness of an attack: the product of the multipliers of the defender's types, in defender
/// order, starting from 1. The multipliers are `f32` values, so mixed results are not clean numbers (weak x
/// resist is 1.0000000149011612, not 1). Never round or snap them. `Type::None` gives 1, as an attack type
/// and as a defender slot.
pub fn effectiveness(attack: Type, defender: [Type; 2]) -> f64 {
    defender.iter().fold(1.0, |e, &d| apply_type(e, attack, d))
}

fn apply_type(effectiveness: f64, attack: Type, defending: Type) -> f64 {
    let (Some(a), Some(d)) = (attack.index(), defending.index()) else {
        return effectiveness;
    };
    match CHART[d][a] {
        Relation::Neutral => effectiveness,
        Relation::Weak => effectiveness * SUPER_EFFECTIVE,
        Relation::Resist => effectiveness * RESISTED,
        Relation::Immune => effectiveness * DOUBLE_RESISTED,
    }
}

/// The effectiveness of each of the 18 attack types (index order, see `Type`) against the defender's types.
pub fn effectiveness_table(defender: [Type; 2]) -> [f64; NUM_TYPES] {
    std::array::from_fn(|a| effectiveness(Type::ALL[a], defender))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_results_are_not_snapped() {
        assert_eq!(
            effectiveness(Fire, [Grass, Water]),
            SUPER_EFFECTIVE * RESISTED
        );
        assert_ne!(effectiveness(Fire, [Grass, Water]), 1.0);
        assert_eq!(effectiveness(Ghost, [Normal, None]), DOUBLE_RESISTED);
        assert_eq!(effectiveness(None, [Normal, Ghost]), 1.0);
    }
}
