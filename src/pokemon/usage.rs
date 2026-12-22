//! The move usage and the move selection by usage.

use std::cmp::Ordering;

use serde::Serialize;

use super::moves::RawUsage;
use super::{Arena, BuffTarget, Error, Move, MoveId, Pokemon};
use crate::gamemaster::MoveTemplate;

/// One move with its usage: a rounded percentage times the weight modifier. `None` when the formula has no
/// value (a move with stat changes but no buff chance, an undefined quotient); the ranking files write null.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveUse<'gm> {
    pub move_id: &'gm str,
    pub uses: Option<f64>,
}

/// The move usage of a Pokemon: the fast, charged and extra charged moves with their usage, each list sorted by
/// uses, high to low.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoveUsage<'gm> {
    pub fast: Vec<MoveUse<'gm>>,
    pub charged: Vec<MoveUse<'gm>>,
    pub extra: Vec<MoveUse<'gm>>,
}

impl MoveUsage<'_> {
    /// Whether the extra list is not empty.
    pub fn has_extra(&self) -> bool {
        !self.extra.is_empty()
    }
}

// The constants of the move usage formulas.
const BUFF_DIVISOR: f64 = 4.0; // stat stage divisor of the stat change factor
const HALVE_DPE_RATIO: f64 = 1.3; // a move this close in DPE to a cheaper move of its type gets half the usage
const HALVE_FACTOR: f64 = 0.5;
const PERCENT: f64 = 100.0;
const MIN_FAST_USES: f64 = 0.1; // floor of the fast move cycle DPT gain
const ROOT: f64 = 1.0 / 5.0;
const MIN_EXPONENT: f64 = 1.0;
const CYCLE_ENERGY: f64 = 150.0; // energy of the cycles of calculate_cycle_dpt
const TURN_MS: f64 = 500.0; // milliseconds per turn
const YAWN_BASELINE_DAMAGE: f64 = 1.0; // the fast move baseline

/// A stable insertion sort with a comparison that may not be a strict weak order (an absent usage compares
/// equal to every usage): each element moves before the elements that compare greater, in the order of a
/// stable insertion sort.
fn insertion_sort<T>(s: &mut [T], mut less: impl FnMut(&T, &T) -> bool) {
    for i in 1..s.len() {
        let mut j = i;
        while j > 0 && less(&s[j], &s[j - 1]) {
            s.swap(j, j - 1);
            j -= 1;
        }
    }
}

/// The order of two floats: NaN below every number, the zeros equal.
fn compare(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b)
        .unwrap_or_else(|| b.is_nan().cmp(&a.is_nan()))
}

/// The larger of two floats; NaN when `a` is NaN.
fn max_of(a: f64, b: f64) -> f64 {
    if a.is_nan() || a > b { a } else { b }
}

/// Sorts move usage entries by uses, high to low (stable). An entry without a value keeps its place.
pub fn sort_move_uses(s: &mut [MoveUse]) {
    insertion_sort(
        s,
        |a, b| matches!((a.uses, b.uses), (Some(x), Some(y)) if x > y),
    );
}

/// Whether raw usage a goes before b: free first, then by value, high to low. A usage without a value
/// compares equal to every usage.
fn raw_before(a: RawUsage, b: RawUsage) -> bool {
    match (a, b) {
        (RawUsage::None, _) | (_, RawUsage::None) => false,
        (RawUsage::Free, RawUsage::Free) => false,
        (RawUsage::Free, _) => true,
        (_, RawUsage::Free) => false,
        (RawUsage::Value(x), RawUsage::Value(y)) => x > y,
    }
}

/// The sum of the raw usages of a list: `None` when one has no value; the count of the free moves.
#[derive(Clone, Copy)]
struct Total {
    sum: f64,
    free: usize,
}

fn total_of(moves: &[MoveId], p: &Pokemon) -> Option<Total> {
    let mut t = Total { sum: 0.0, free: 0 };
    for &m in moves {
        match p.mv(m).usage {
            RawUsage::None => return None,
            RawUsage::Free => t.free += 1,
            RawUsage::Value(v) => t.sum += v,
        }
    }
    Some(t)
}

/// A move's usage as a rounded percentage of the total. No value when the total has none, for a free move,
/// and when the total is 0. When the list has a free move, every other move gets 0.
fn share(t: Option<Total>, u: RawUsage) -> Option<f64> {
    let t = t?;
    let v = match u {
        RawUsage::Free => return None,
        RawUsage::None => 0.0,
        RawUsage::Value(v) => v,
    };
    if t.free > 0 {
        return Some(0.0);
    }
    if t.sum == 0.0 {
        return None;
    }
    Some(((v / t.sum) * PERCENT).round())
}

/// The powers of the move usage that read only the move's template: pow(energy, 4) of a charged move and
/// pow(ept, 4) of a fast move, with its energy gain per turn. `Move::new` computes them once.
pub(super) fn template_powers(t: &MoveTemplate) -> (f64, f64) {
    let turns = f64::from(t.cooldown) / TURN_MS;
    let ept = f64::from(t.energy_gain) / turns;
    (libm::pow(f64::from(t.energy), 4.0), libm::pow(ept, 4.0))
}

/// What one usage entry adds to the total of a pool move: nothing (no entry with that id), no value (an entry
/// without a value, which makes the total have none), or its uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AlignedUse {
    Nothing,
    NoValue,
    Uses(f64),
}

/// The speed and energy term of the fast move usage: pow(pow(dpt * pow(ept, 4), 1/5), exponent), with the
/// damage and energy gain per turn of the move.
fn fast_usage_power(m: &Move, exponent: f64) -> f64 {
    let turns = f64::from(m.cooldown()) / TURN_MS;
    let dpt = f64::from(m.damage) / turns;
    let root = libm::pow(dpt * m.gain_pow4, ROOT);
    if exponent == 1.0 {
        root
    } else {
        libm::pow(root, exponent)
    }
}

/// The damage per turn of 150 energy worth of fast moves (a fractional count) plus the charged moves that
/// energy buys, minus one charged move (a shield), plus one.
fn cycle_dpt(fast_gain: i32, fast_cooldown: i32, fast_damage: f64, charged: &Move) -> f64 {
    let cycle_fast_moves = CYCLE_ENERGY / f64::from(fast_gain);
    let cycle_time = cycle_fast_moves * (f64::from(fast_cooldown) / TURN_MS) + 1.0;
    let cycle_damage = cycle_fast_moves * fast_damage
        + f64::from(charged.damage) * ((CYCLE_ENERGY / f64::from(charged.energy())) - 1.0)
        + 1.0; // one charged move is shielded
    cycle_damage / cycle_time
}

/// `CalculateCycleDPT` of a fast move and a charged move.
pub fn calculate_cycle_dpt(p: &Pokemon, fast: MoveId, charged: MoveId) -> f64 {
    let f = p.mv(fast);
    cycle_dpt(
        f.energy_gain(),
        f.cooldown(),
        f64::from(f.damage),
        p.mv(charged),
    )
}

/// `GenerateMoveUsage`: the move usage of the Pokemon against the arena's opponent (`reset_moves` runs
/// first), each value multiplied by `weight_modifier`.
///
/// Charged moves are ranked by damage^2 / energy^4, scaled by their stat changes; a move this close in DPE
/// to a cheaper move of the same type gets half. Fast moves are ranked by the cycle damage per turn they
/// give with the top charged move, above a YAWN baseline, scaled by their speed and energy gain.
pub fn generate_move_usage<'gm>(
    p: &mut Pokemon<'gm>,
    weight_modifier: f64,
    arena: &Arena,
) -> Result<MoveUsage<'gm>, Error> {
    let mut u = MoveUsage::default();
    generate_move_usage_into(p, weight_modifier, arena, &mut u)?;
    Ok(u)
}

/// `generate_move_usage` into `dst`, whose lists are emptied and reused.
pub fn generate_move_usage_into<'gm>(
    p: &mut Pokemon<'gm>,
    weight_modifier: f64,
    arena: &Arena,
    dst: &mut MoveUsage<'gm>,
) -> Result<(), Error> {
    dst.fast.clear();
    dst.charged.clear();
    dst.extra.clear();
    with_pools(p, arena, |p, fast, charged| {
        usage_of(p, fast, charged, weight_modifier, dst)
    })
}

/// The move usage in the order of `fast_move_pool`, `charged_move_pool` and `extra_charged_move_pool`, without the
/// sorted `MoveUse` lists. The move ids of the pools must be unique (`has_unique_pool_ids`).
pub(crate) fn generate_aligned_usage(
    p: &mut Pokemon,
    weight_modifier: f64,
    arena: &Arena,
    out: &mut Vec<AlignedUse>,
) -> Result<(), Error> {
    let (charged_total, fast_total) = with_pools(p, arena, compute_raw_usage)?;
    out.clear();
    let mut push = |pool: &[MoveId], total: Option<Total>| {
        out.extend(pool.iter().map(|&m| match share(total, p.mv(m).usage) {
            Some(v) => AlignedUse::Uses(v * weight_modifier),
            None => AlignedUse::NoValue,
        }));
    };
    push(&p.fast_move_pool, fast_total);
    push(&p.charged_move_pool, charged_total);
    push(&p.extra_charged_move_pool, charged_total);
    Ok(())
}

/// Whether the move ids are distinct in the fast pool, and in the charged and extra charged pools together.
pub(crate) fn has_unique_pool_ids(p: &Pokemon) -> bool {
    let distinct = |a: &[MoveId], b: &[MoveId]| {
        let id = |k: usize| p.mv(*a.get(k).unwrap_or_else(|| &b[k - a.len()])).id();
        let n = a.len() + b.len();
        (0..n).all(|i| (i + 1..n).all(|j| id(i) != id(j)))
    };
    distinct(&p.fast_move_pool, &[]) && distinct(&p.charged_move_pool, &p.extra_charged_move_pool)
}

/// Calls f with the fast moves and with the charged and extra charged moves of p, after `reset_moves`. The two lists
/// are the work lists of p, which keep their memory.
fn with_pools<'gm, T>(
    p: &mut Pokemon<'gm>,
    arena: &Arena,
    f: impl FnOnce(&mut Pokemon<'gm>, &mut [MoveId], &mut [MoveId]) -> T,
) -> T {
    p.reset_moves(arena);
    let mut fast = std::mem::take(&mut p.scratch_fast);
    let mut charged = std::mem::take(&mut p.scratch_charged);
    fast.clear();
    fast.extend_from_slice(&p.fast_move_pool);
    charged.clear();
    charged.extend_from_slice(&p.charged_move_pool);
    charged.extend_from_slice(&p.extra_charged_move_pool);
    let r = f(p, &mut fast, &mut charged);
    p.scratch_fast = fast;
    p.scratch_charged = charged;
    r
}

/// Computes `m.usage` for all charged/extra and fast moves in place, returning `(charged_total, fast_total)`.
fn compute_raw_usage(
    p: &mut Pokemon,
    fast_moves: &mut [MoveId],
    charged_moves: &mut [MoveId],
) -> Result<(Option<Total>, Option<Total>), Error> {
    if charged_moves.is_empty() {
        return Err(Error::NoChargedMoves);
    }

    // Sort the charged moves by DPE. The selected moves have the plain damage/energy DPE of reset_moves,
    // the others the buff-adjusted DPE of initialize_move.
    insertion_sort(charged_moves, |&a, &b| {
        compare(p.mv(b).dpe, p.mv(a).dpe) == Ordering::Less
    });
    let highest_dpe = p.mv(charged_moves[0]).dpe;

    for &id in charged_moves.iter() {
        let m = p.mv_mut(id);
        let mut stat_change_factor = 1.0;

        // The magnitude of the stat changes, with the stages and the buff chance.
        if m.has_buffs() {
            for (n, &b) in m.buffs.iter().enumerate() {
                // Self defense drops do not count for the move usage.
                if m.self_debuffing && n == 1 {
                    continue;
                }
                let b = f64::from(b);
                let up = (BUFF_DIVISOR + b) / BUFF_DIVISOR;
                let down = BUFF_DIVISOR / (BUFF_DIVISOR - b);
                stat_change_factor = match m.buff_target {
                    Some(BuffTarget::User) if b > 0.0 => stat_change_factor * up,
                    Some(BuffTarget::Opponent) if b > 0.0 => stat_change_factor * (1.0 / up),
                    Some(BuffTarget::User) if b < 0.0 => stat_change_factor * down,
                    Some(BuffTarget::Opponent) if b < 0.0 => stat_change_factor * (1.0 / down),
                    _ => stat_change_factor,
                };
            }
            let Some(chance) = m.buff_apply_chance else {
                m.usage = RawUsage::None; // stat changes without a chance: no value
                continue;
            };
            stat_change_factor = 1.0 + (stat_change_factor - 1.0) * chance;
        }

        // The usage from raw damage, efficiency and speed. A move without energy has no ratio: with damage
        // it outweighs every other move, without damage it has no value.
        if m.energy() == 0 {
            m.usage = if m.damage > 0 {
                RawUsage::Free
            } else {
                RawUsage::None
            };
            continue;
        }
        let damage = f64::from(m.damage);
        m.usage = RawUsage::Value(
            (damage * damage / m.energy_pow4) * (stat_change_factor * stat_change_factor),
        );
    }

    insertion_sort(charged_moves, |&a, &b| {
        raw_before(p.mv(a).usage, p.mv(b).usage)
    });

    // A move that has a strictly better preference gets a sharply lower usage.
    for i in 1..charged_moves.len() {
        for n in 0..i {
            let (mi, mn) = (p.mv(charged_moves[i]), p.mv(charged_moves[n]));
            if mi.move_type() == mn.move_type()
                && mi.energy() >= mn.energy()
                && mn.dpe > 0.0
                && mi.dpe / mn.dpe < HALVE_DPE_RATIO
            {
                let m = p.mv_mut(charged_moves[i]);
                if let RawUsage::Value(v) = m.usage {
                    m.usage = RawUsage::Value(v * HALVE_FACTOR);
                }
                break;
            }
        }
    }

    let charged_total = total_of(charged_moves, p);

    // The cycle damage of each fast move; YAWN is the baseline (only its damage counts).
    let yawn = p.yawn.ok_or(Error::NoYawn)?;

    // The cycle of a fast move needs a cost for the top charged move (Gulp Missile has none); without one
    // the fast move usage has no value.
    let top = p.mv(charged_moves[0]);
    let cycles = top.energy() > 0;
    let baseline = if cycles {
        cycle_dpt(yawn.energy_gain, yawn.cooldown, YAWN_BASELINE_DAMAGE, top)
    } else {
        0.0
    };
    let exponent = max_of(highest_dpe - 1.0, MIN_EXPONENT);
    let top = charged_moves[0];

    if fast_moves.len() == 1 {
        let id = fast_moves[0];
        let m = p.mv(id);
        let usage = if !cycles || m.energy_gain() == 0 {
            RawUsage::None
        } else if exponent.is_finite() && m.damage > 0 && m.cooldown() > 0 {
            // Single fast move with positive finite usage always has share 100%; skip libm::pow.
            RawUsage::Value(1.0)
        } else {
            let uses = max_of(calculate_cycle_dpt(p, id, top) - baseline, MIN_FAST_USES);
            RawUsage::Value(uses * fast_usage_power(m, exponent))
        };
        p.mv_mut(id).usage = usage;
    } else {
        for &id in fast_moves.iter() {
            let usage = if !cycles || p.mv(id).energy_gain() == 0 {
                // A fast move without energy gain never completes a cycle.
                RawUsage::None
            } else {
                let uses = max_of(calculate_cycle_dpt(p, id, top) - baseline, MIN_FAST_USES);
                // Emphasize fast charging moves with access to powerful charged moves.
                RawUsage::Value(uses * fast_usage_power(p.mv(id), exponent))
            };
            p.mv_mut(id).usage = usage;
        }
    }

    let fast_total = total_of(fast_moves, p);
    Ok((charged_total, fast_total))
}

fn usage_of<'gm>(
    p: &mut Pokemon<'gm>,
    fast_moves: &mut [MoveId],
    charged_moves: &mut [MoveId],
    weight_modifier: f64,
    dst: &mut MoveUsage<'gm>,
) -> Result<(), Error> {
    let (charged_total, fast_total) = compute_raw_usage(p, fast_moves, charged_moves)?;
    for &id in charged_moves.iter() {
        let m = p.mv(id);
        let uses = share(charged_total, m.usage).map(|v| v * weight_modifier);
        let entry = MoveUse {
            move_id: m.id(),
            uses,
        };
        if p.charged_move_pool.contains(&id) || p.find_in(&p.charged_move_pool, m.id()).is_some() {
            dst.charged.push(entry);
        } else if p.find_in(&p.extra_charged_move_pool, m.id()).is_some() {
            dst.extra.push(entry);
        }
    }
    sort_move_uses(&mut dst.charged);
    sort_move_uses(&mut dst.extra);

    for &id in fast_moves.iter() {
        let m = p.mv(id);
        dst.fast.push(MoveUse {
            move_id: m.id(),
            uses: share(fast_total, m.usage).map(|v| v * weight_modifier),
        });
    }
    sort_move_uses(&mut dst.fast);
    Ok(())
}
