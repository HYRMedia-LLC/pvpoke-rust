use serde::Deserialize;

/// A Pokemon type. The 18 types follow PvPoke's alphabetical order (`Pokemon.getAllTypes`), the index of an
/// effectiveness table. `None` is the second type of a single-type Pokemon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum Type {
    Bug,
    Dark,
    Dragon,
    Electric,
    Fairy,
    Fighting,
    Fire,
    Flying,
    Ghost,
    Grass,
    Ground,
    Ice,
    Normal,
    Poison,
    Psychic,
    Rock,
    Steel,
    Water,
    None,
}

/// The number of real types (the size of an effectiveness table).
pub const NUM_TYPES: usize = 18;

const NAMES: [&str; NUM_TYPES + 1] = [
    "bug", "dark", "dragon", "electric", "fairy", "fighting", "fire", "flying", "ghost", "grass",
    "ground", "ice", "normal", "poison", "psychic", "rock", "steel", "water", "none",
];

/// The names of the 18 types in index order, without the "none" of `Type::None`.
pub const TYPE_NAMES: [&str; NUM_TYPES] = *NAMES.first_chunk().expect("18 names and \"none\"");

impl Type {
    /// Every type in index order, `None` last.
    pub const ALL: [Type; NUM_TYPES + 1] = [
        Type::Bug,
        Type::Dark,
        Type::Dragon,
        Type::Electric,
        Type::Fairy,
        Type::Fighting,
        Type::Fire,
        Type::Flying,
        Type::Ghost,
        Type::Grass,
        Type::Ground,
        Type::Ice,
        Type::Normal,
        Type::Poison,
        Type::Psychic,
        Type::Rock,
        Type::Steel,
        Type::Water,
        Type::None,
    ];

    /// The lowercase type name ("none" for `None`).
    pub fn as_str(self) -> &'static str {
        NAMES[self as usize]
    }

    /// The index of a real type in an effectiveness table; `None` for `Type::None`.
    pub fn index(self) -> Option<usize> {
        (self != Type::None).then_some(self as usize)
    }

    /// Parse a type name without regard to case. Return `None` for an unknown name.
    pub fn parse(s: &str) -> Option<Type> {
        let s = s.to_lowercase();
        NAMES.iter().position(|n| *n == s).map(|i| Type::ALL[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_names() {
        for t in Type::ALL {
            assert_eq!(Type::parse(t.as_str()), Some(t));
            assert_eq!(Type::parse(&t.as_str().to_uppercase()), Some(t));
        }
        assert_eq!(Type::parse(""), None);
        assert_eq!(Type::parse("shadow"), None);
    }
}
