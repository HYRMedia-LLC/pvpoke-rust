//! Damage multipliers. Most are `f32` values, exact in `f64`.

/// The damage bonus (`f32` 1.3).
pub const BONUS: f64 = 1.3_f32 as f64;
/// The super effective multiplier (`f32` 1.6).
pub const SUPER_EFFECTIVE: f64 = 1.6_f32 as f64;
/// The resisted multiplier.
pub const RESISTED: f64 = 0.625;
/// The multiplier of an immunity.
pub const DOUBLE_RESISTED: f64 = 0.390625;
/// The same-type attack bonus (`f32` 1.2). It differs from `SHADOW_ATK`.
pub const STAB: f64 = 1.2_f32 as f64;
/// The shadow attack multiplier, a plain `f64` 1.2.
pub const SHADOW_ATK: f64 = 1.2;
/// The shadow defense multiplier, the `f64` nearest to 0.83333331 (not 5/6).
pub const SHADOW_DEF: f64 = 0.83333331;
/// The mega move bonus, indexed by mega level - 1 (levels 1 to 4).
pub const MEGA_BONUS: [f64; 4] = [1.0, 1.1_f32 as f64, 1.2_f32 as f64, 1.3_f32 as f64];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_constants_are_not_lookalikes() {
        assert_ne!(SHADOW_ATK.to_bits(), STAB.to_bits());
        assert_ne!(SHADOW_DEF.to_bits(), (5.0f64 / 6.0).to_bits());
    }

    #[test]
    fn float32_constants_are_exact() {
        for v in [
            BONUS,
            SUPER_EFFECTIVE,
            STAB,
            MEGA_BONUS[1],
            MEGA_BONUS[2],
            MEGA_BONUS[3],
        ] {
            assert_eq!(f64::from(v as f32).to_bits(), v.to_bits());
        }
    }
}
