//! `selectFromPlan`: the first move of the plan of the plan search, changed by the bait,
//! efficiency, stacking and Aegislash rules.

use super::wouldshield::would_shield;
use super::{Battle, ENERGY_CAP, fast_of};
use crate::pokemon::{MoveId, Pokemon};

const ENERGY_CAP_F: f64 = 100.0;
const BAIT_DPE_RATIO: f64 = 1.5;
const HALF: f64 = 0.5;
const KO_FRACTION: f64 = 0.8;
const DEBUFF_ENERGY: i32 = 50;
const ENERGY_MARGIN_10: i32 = 10;
const ENERGY_MARGIN_5: i32 = 5;
const CLOSE_DPE_RATIO: f64 = 0.7;
const STACK_COOLDOWN_MARGIN: i32 = 500;

/// The values of a move that the rules read, taken at one point (the shield checks write the damage of the
/// moves they examine, so a value is taken again after one).
#[derive(Clone, Copy)]
struct Val {
    energy: i32,
    damage: i32,
    dpe: f64,
    self_debuffing: bool,
    self_buffing: bool,
}

fn val(p: &Pokemon, m: MoveId) -> Val {
    let m = p.mv(m);
    Val {
        energy: m.energy(),
        damage: m.damage,
        dpe: m.dpe,
        self_debuffing: m.self_debuffing,
        self_buffing: m.self_buffing,
    }
}

/// `selectFromPlan`: the move that list Pokemon p uses against o, from the plan (the move list of the
/// first finished state of the search, which this function changes), or `None` for the fast move.
pub(super) fn select_from_plan(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
    plan: &mut Vec<MoveId>,
) -> Option<MoveId> {
    let bait = pk[p].bait_shields != 0;
    let many = pk[p].active_charged_moves.len() > 1;

    // A plan without a charged move: use the boost move, if any.
    if plan.is_empty() {
        plan.push(pk[p].boost_move()?);
    }

    let debuffing_move = plan.iter().any(|&m| pk[p].mv(m).self_debuffing);
    if bait && pk[o].shields > 0 && many {
        if saves_energy_to_bait(&pk[p], plan[0]) {
            return None;
        }
        skip_useless_bait(b, pk, p, o, plan);
    }
    if !bait || pk[o].shields == 0 && !debuffing_move {
        sort_by_damage(b, pk, p, o, plan);
    }
    if many {
        plan[0] = prefer_first_move(&pk[p], &pk[o], plan[0]);
        plan[0] = avoid_debuffing_move(&pk[p], &pk[o], plan[0]);
    }

    if defers_debuffing_move(b, pk, p, o, plan[0]) {
        return None;
    }
    if pk[p].mv(plan[0]).self_debuffing || pk[o].special.is_cramorant_gulp() {
        plan[0] = stack_debuffing_move(b, pk, p, o, plan[0])?;
    }

    // Not enough energy.
    if pk[p].energy < pk[p].mv(plan[0]).energy() {
        return None;
    }

    // Aegislash builds energy in Shield Form: in a real-time battle always, in a simulated battle while its best
    // charged move does not knock out.
    let q = &pk[p];
    if q.special.is_aegislash_shield()
        && f64::from(q.energy) < ENERGY_CAP_F - f64::from(q.mv(fast_of(q)).energy_gain()) / 2.0
    {
        let best = q.best_charged_move.expect("active moves have a best move");
        if b.real_time || q.mv(best).damage < pk[o].hp {
            return None;
        }
    }
    Some(plan[0])
}

/// Whether p builds up energy to bait with a move that is better than the first move of the plan.
fn saves_energy_to_bait(p: &Pokemon, first: MoveId) -> bool {
    let ac = &p.active_charged_moves;
    let (a0, p0) = (val(p, ac.get(0)), val(p, first));
    ac.iter().skip(1).any(|m| {
        let ai = val(p, m);
        p.energy < ai.energy
            && ai.dpe > p0.dpe
            && !(ai.dpe / a0.dpe <= BAIT_DPE_RATIO && a0.self_buffing)
    })
}

/// Do not bait if the opponent would not shield.
fn skip_useless_bait(b: &mut Battle, pk: &mut [Pokemon], p: usize, o: usize, plan: &mut [MoveId]) {
    let ac = pk[p].active_charged_moves;
    for m in ac.iter().skip(1) {
        let (ai, p0) = (val(&pk[p], m), val(&pk[p], plan[0]));
        let dpe_ratio = (f64::from(ai.damage) / f64::from(ai.energy))
            / (f64::from(p0.damage) / f64::from(p0.energy));
        if pk[p].energy >= ai.energy
            && dpe_ratio > BAIT_DPE_RATIO
            && !would_shield(b, pk, p, o, m).value
        {
            plan[0] = m;
        }
    }
}

/// Orders the plan by live damage, most first (stable; the damage of a move does not change in the sort).
fn sort_by_damage(b: &mut Battle, pk: &[Pokemon], p: usize, o: usize, plan: &mut [MoveId]) {
    for i in 1..plan.len() {
        let mut j = i;
        while j > 0 && b.damage(pk, p, o, plan[j]) > b.damage(pk, p, o, plan[j - 1]) {
            plan.swap(j, j - 1);
            j -= 1;
        }
    }
}

/// The first active move of p when one of the efficiency rules prefers it to the first move of the plan. Each
/// rule reads the result of the rule before it.
fn prefer_first_move(p: &Pokemon, o: &Pokemon, first: MoveId) -> MoveId {
    let active = p.active_charged_moves.get(0);
    let a0 = val(p, active);
    let mut first = first;

    let p0 = val(p, first);
    if o.shields > 0 && a0.energy <= p0.energy && a0.dpe > p0.dpe && !a0.self_debuffing {
        first = active;
    }
    let p0 = val(p, first);
    if o.shields == 0
        && p0.self_debuffing
        && p0.energy > DEBUFF_ENERGY
        && f64::from(p.hp) / f64::from(p.stats.hp) > HALF
        && o.hp > 0
        && f64::from(p0.damage) / f64::from(o.hp) < KO_FRACTION
    {
        first = active;
    }
    let p0 = val(p, first);
    if a0.energy == p0.energy && a0.dpe > p0.dpe && !a0.self_debuffing {
        first = active;
    }
    let p0 = val(p, first);
    if a0.energy - ENERGY_MARGIN_10 <= p0.energy
        && a0.dpe > p0.dpe
        && p0.self_debuffing
        && !a0.self_debuffing
    {
        first = active;
    }
    let p0 = val(p, first);
    if a0.energy - p0.energy <= ENERGY_MARGIN_5 && a0.dpe > p0.dpe && a0.self_buffing {
        first = active;
    }
    first
}

/// A later active move of p that is not self-debuffing, when one of the rules prefers it to the first move of the
/// plan.
fn avoid_debuffing_move(p: &Pokemon, o: &Pokemon, first: MoveId) -> MoveId {
    let ac = &p.active_charged_moves;
    let bait = p.bait_shields != 0;
    let mut first = first;
    if bait && o.shields > 0 {
        for m in ac.iter().skip(1) {
            let (ai, p0) = (val(p, m), val(p, first));
            if p.energy >= ai.energy && ai.dpe > p0.dpe && p0.self_debuffing && !ai.self_debuffing {
                first = m;
            }
        }
    }
    if o.shields == 0 && p.mv(first).self_debuffing {
        for m in ac.iter().skip(1) {
            let ai = val(p, m);
            if ai.dpe > p.mv(first).dpe && !ai.self_debuffing {
                first = m;
            }
        }
    }
    if o.shields > 0 {
        let a0 = val(p, ac.get(0));
        for m in ac.iter().skip(1) {
            let ai = val(p, m);
            if a0.self_debuffing
                && !ai.self_debuffing
                && (bait || o.hp - a0.damage > ENERGY_MARGIN_10)
                && ai.energy - a0.energy <= ENERGY_MARGIN_10
                && ai.dpe / a0.dpe > CLOSE_DPE_RATIO
            {
                first = m;
            }
        }
    }
    first
}

/// Whether p without shields defers a self-debuffing move, because o has its best charged move ready.
fn defers_debuffing_move(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
    first: MoveId,
) -> bool {
    let Some(ob) = pk[o].best_charged_move else {
        return false;
    };
    pk[p].mv(first).self_debuffing
        && pk[p].shields == 0
        && pk[p].energy < ENERGY_CAP
        && pk[o].energy >= pk[o].mv(ob).energy()
        && !would_shield(b, pk, o, p, ob).value
        && !pk[p].mv(pk[p].active_charged_moves.get(0)).self_buffing
}

/// Stacks self-debuffing moves: `None` to build the energy for the stack, else the move to use, which is the bait
/// move when o would shield.
fn stack_debuffing_move(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
    first: MoveId,
) -> Option<MoveId> {
    let energy = pk[p].mv(first).energy();
    let e0 = f64::from(energy);
    let target_energy = (ENERGY_CAP_F / e0).floor() * e0;
    if f64::from(pk[p].energy) < target_energy {
        let move_damage = b.damage(pk, p, o, first);
        let (pf, of) = (pk[p].mv(fast_of(&pk[p])), pk[o].mv(fast_of(&pk[o])));
        if (pk[o].hp > move_damage || pk[o].shields != 0)
            && (pk[p].hp > of.damage * 2 || of.cooldown() - pf.cooldown() > STACK_COOLDOWN_MARGIN)
        {
            return None;
        }
        return Some(first);
    }
    let active = pk[p].active_charged_moves.get(0);
    let a0 = val(&pk[p], active);
    if pk[p].bait_shields != 0
        && pk[o].shields > 0
        && a0.energy - energy <= ENERGY_MARGIN_10
        && !a0.self_debuffing
        && (a0.self_buffing || would_shield(b, pk, p, o, first).value)
    {
        return Some(active);
    }
    Some(first)
}
