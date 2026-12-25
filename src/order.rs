//! The order of scores and stats.

use std::cmp::Ordering;

/// The order of two numbers: NaN below every number, the zeros equal. Use it in place of `partial_cmp`, which has no
/// order for NaN.
pub fn cmp_f64(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b)
        .unwrap_or_else(|| b.is_nan().cmp(&a.is_nan()))
}
