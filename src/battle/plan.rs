//! `selectFromPlan`: the first move of the plan of the plan search, changed by the bait,
//! efficiency, stacking and Aegislash rules.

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

impl Battle {
    /// `selectFromPlan`: the move that list Pokemon p uses against o, from the plan (the move list of the
    /// first finished state of the search, which this function changes), or `None` for the fast move.
    pub(super) fn select_from_plan(
        &mut self,
        pk: &mut [Pokemon],
        p: usize,
        o: usize,
        plan: &mut Vec<MoveId>,
    ) -> Option<MoveId> {
        let ac = pk[p].active_charged_moves;
        let (pfm, ofm) = (fast_of(&pk[p]), fast_of(&pk[o]));
        let bait = pk[p].bait_shields != 0;
        let many = ac.len() > 1;

        // A plan without a charged move: use the boost move, if any.
        if plan.is_empty() {
            plan.push(pk[p].boost_move()?);
        }

        let debuffing_move = plan.iter().any(|&m| pk[p].mv(m).self_debuffing);

        // Build up energy to bait.
        if bait && pk[o].shields > 0 && many {
            for i in 1..ac.len() {
                let (a0, ai, p0) = (
                    val(&pk[p], ac.get(0)),
                    val(&pk[p], ac.get(i)),
                    val(&pk[p], plan[0]),
                );
                if pk[p].energy < ai.energy
                    && ai.dpe > p0.dpe
                    && !(ai.dpe / a0.dpe <= BAIT_DPE_RATIO && a0.self_buffing)
                {
                    return None;
                }
            }
        }

        // Do not bait if the opponent would not shield.
        if bait && pk[o].shields > 0 && many {
            for i in 1..ac.len() {
                let (ai, p0) = (val(&pk[p], ac.get(i)), val(&pk[p], plan[0]));
                let dpe_ratio = (f64::from(ai.damage) / f64::from(ai.energy))
                    / (f64::from(p0.damage) / f64::from(p0.energy));
                if pk[p].energy >= ai.energy
                    && dpe_ratio > BAIT_DPE_RATIO
                    && !self.would_shield(pk, p, o, ac.get(i)).value
                {
                    plan[0] = ac.get(i);
                }
            }
        }

        // Order the plan by live damage, most first (stable; the damage of a move does not change in the sort).
        if !bait || pk[o].shields == 0 && !debuffing_move {
            for i in 1..plan.len() {
                let mut j = i;
                while j > 0 && self.damage(pk, p, o, plan[j]) > self.damage(pk, p, o, plan[j - 1]) {
                    plan.swap(j, j - 1);
                    j -= 1;
                }
            }
        }

        let opp_shields = pk[o].shields;
        let (a0, p0) = (val(&pk[p], ac.get(0)), val(&pk[p], plan[0]));
        if opp_shields > 0
            && many
            && a0.energy <= p0.energy
            && a0.dpe > p0.dpe
            && !a0.self_debuffing
        {
            plan[0] = ac.get(0);
        }
        let p0 = val(&pk[p], plan[0]);
        if opp_shields == 0
            && many
            && p0.self_debuffing
            && p0.energy > DEBUFF_ENERGY
            && f64::from(pk[p].hp) / f64::from(pk[p].stats.hp) > HALF
            && pk[o].hp > 0
            && f64::from(p0.damage) / f64::from(pk[o].hp) < KO_FRACTION
        {
            plan[0] = ac.get(0);
        }
        let p0 = val(&pk[p], plan[0]);
        if many && a0.energy == p0.energy && a0.dpe > p0.dpe && !a0.self_debuffing {
            plan[0] = ac.get(0);
        }
        let p0 = val(&pk[p], plan[0]);
        if many
            && a0.energy - ENERGY_MARGIN_10 <= p0.energy
            && a0.dpe > p0.dpe
            && p0.self_debuffing
            && !a0.self_debuffing
        {
            plan[0] = ac.get(0);
        }
        let p0 = val(&pk[p], plan[0]);
        if many && a0.energy - p0.energy <= ENERGY_MARGIN_5 && a0.dpe > p0.dpe && a0.self_buffing {
            plan[0] = ac.get(0);
        }
        if bait && opp_shields > 0 && many {
            for i in 1..ac.len() {
                let (ai, p0) = (val(&pk[p], ac.get(i)), val(&pk[p], plan[0]));
                if pk[p].energy >= ai.energy
                    && ai.dpe > p0.dpe
                    && p0.self_debuffing
                    && !ai.self_debuffing
                {
                    plan[0] = ac.get(i);
                }
            }
        }
        if opp_shields == 0 && many && pk[p].mv(plan[0]).self_debuffing {
            for i in 1..ac.len() {
                let ai = val(&pk[p], ac.get(i));
                if ai.dpe > pk[p].mv(plan[0]).dpe && !ai.self_debuffing {
                    plan[0] = ac.get(i);
                }
            }
        }
        if opp_shields > 0 && many {
            let a0 = val(&pk[p], ac.get(0));
            for i in 1..ac.len() {
                let ai = val(&pk[p], ac.get(i));
                if a0.self_debuffing
                    && !ai.self_debuffing
                    && (bait || pk[o].hp - a0.damage > ENERGY_MARGIN_10)
                    && ai.energy - a0.energy <= ENERGY_MARGIN_10
                    && ai.dpe / a0.dpe > CLOSE_DPE_RATIO
                {
                    plan[0] = ac.get(i);
                }
            }
        }

        // Defer self-debuffing moves.
        if pk[p].mv(plan[0]).self_debuffing
            && pk[p].shields == 0
            && pk[p].energy < ENERGY_CAP
            && let Some(ob) = pk[o].best_charged_move
            && pk[o].energy >= pk[o].mv(ob).energy()
            && !self.would_shield(pk, o, p, ob).value
            && !pk[p].mv(ac.get(0)).self_buffing
        {
            return None;
        }

        // Stack self-debuffing moves.
        if pk[p].mv(plan[0]).self_debuffing || pk[o].is_cramorant_gulp() {
            let e0 = f64::from(pk[p].mv(plan[0]).energy());
            let target_energy = (ENERGY_CAP_F / e0).floor() * e0;
            if f64::from(pk[p].energy) < target_energy {
                let move_damage = self.damage(pk, p, o, plan[0]);
                let (pf, of) = (pk[p].mv(pfm), pk[o].mv(ofm));
                if (pk[o].hp > move_damage || pk[o].shields != 0)
                    && (pk[p].hp > of.damage * 2
                        || of.cooldown() - pf.cooldown() > STACK_COOLDOWN_MARGIN)
                {
                    return None;
                }
            } else {
                let a0 = val(&pk[p], ac.get(0));
                if bait
                    && pk[o].shields > 0
                    && a0.energy - pk[p].mv(plan[0]).energy() <= ENERGY_MARGIN_10
                    && !a0.self_debuffing
                    && (a0.self_buffing || self.would_shield(pk, p, o, plan[0]).value)
                {
                    plan[0] = ac.get(0);
                }
            }
        }

        // Not enough energy.
        if pk[p].energy < pk[p].mv(plan[0]).energy() {
            return None;
        }

        // Aegislash builds energy in Shield Form while its
        // best charged move does not knock out.
        let q = &pk[p];
        if q.is_aegislash_shield()
            && f64::from(q.energy) < ENERGY_CAP_F - f64::from(q.mv(pfm).energy_gain()) / 2.0
        {
            let best = q.best_charged_move.expect("active moves have a best move");
            if q.mv(best).damage < pk[o].hp {
                return None;
            }
        }
        Some(plan[0])
    }
}
