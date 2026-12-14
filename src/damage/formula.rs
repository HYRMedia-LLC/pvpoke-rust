//! The damage formulas. The factors are multiplied left to right as written; do not regroup a product.

use super::constants::{BONUS, MEGA_BONUS};

/// The damage of a move:
///
/// `floor(power * stab * (attack / defense) * effectiveness * charge * mega * 0.5 * BONUS) + 1`
///
/// `charge` is the charged-move charge amount (1 outside real-time battles); `mega` comes from
/// `mega_multiplier`.
pub fn default(
    power: i32,
    stab: f64,
    attack: f64,
    defense: f64,
    eff: f64,
    charge: f64,
    mega: f64,
) -> i32 {
    (f64::from(power) * stab * (attack / defense) * eff * charge * mega * 0.5 * BONUS).floor()
        as i32
        + 1
}

/// The damage of a move that deals a percentage of the defender's maximum HP:
/// `floor((power / 100) * max_hp) + 1`. No STAB, effectiveness, buffs or mega apply.
pub fn percent_max_hp(power: i32, defender_max_hp: i32) -> i32 {
    ((f64::from(power) / 100.0) * f64::from(defender_max_hp)).floor() as i32 + 1
}

/// The damage of a move for explicit attack and defense stats:
///
/// `floor(power * stab * (attack / defense) * mega * effectiveness * 0.5 * BONUS) + 1`
///
/// Mega comes before effectiveness and there is no charge term.
pub fn by_stats(power: i32, stab: f64, attack: f64, defense: f64, mega: f64, eff: f64) -> i32 {
    (f64::from(power) * stab * (attack / defense) * mega * eff * 0.5 * BONUS).floor() as i32 + 1
}

/// The mega bonus: `MEGA_BONUS[mega_level - 1]` for a mega move used by a mega Pokemon, else 1. `mega_level`
/// is 1 to 4.
pub fn mega_multiplier(is_mega_move: bool, mega_level: usize) -> f64 {
    if !is_mega_move {
        return 1.0;
    }
    MEGA_BONUS
        .get(mega_level.wrapping_sub(1))
        .copied()
        .unwrap_or(1.0)
}

/// The charge amount of a move in a real-time battle: fast moves and AI players always use full charge, and a
/// charge of 0 counts as 1.
pub fn charge_multiplier(charge: f64, is_fast_move: bool, player_is_ai: bool) -> f64 {
    if is_fast_move || player_is_ai || charge == 0.0 {
        return 1.0;
    }
    charge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mega_multiplier_levels() {
        assert_eq!(mega_multiplier(false, 99), 1.0);
        for lvl in 1..=4 {
            assert_eq!(
                mega_multiplier(true, lvl).to_bits(),
                MEGA_BONUS[lvl - 1].to_bits()
            );
        }
    }

    #[test]
    fn formulas_floor_and_add_one() {
        assert_eq!(default(0, 1.0, 100.0, 100.0, 1.0, 1.0, 1.0), 1);
        assert_eq!(percent_max_hp(50, 101), 51);
        assert_eq!(by_stats(100, 1.0, 100.0, 100.0, 1.0, 1.0), 65);
    }
}
