//! Optimized Move Timing of the default battle logic, PvPoke's ActionLogic.js.

use super::logic::TurnsToLive;
use super::{ActionKind, Battle, ENERGY_CAP, fast_of};
use crate::pokemon::Pokemon;

const TURN: f64 = 500.0;
const TARGET_COOLDOWN_LONG: i32 = 1000;
const TARGET_COOLDOWN_DEFAULT: i32 = 500;
const SLOW_FAST_MOVE: i32 = 2000;
const MID_FAST_MOVE: i32 = 1500;
const OPP_SLOW_FAST_MOVE: i32 = 2500;

impl Battle {
    /// `optimizeTiming`: whether list Pokemon p waits with its fast move so that its charged move lands right
    /// after the opponent's fast move.
    pub(super) fn optimize_timing(
        &mut self,
        pk: &mut [Pokemon],
        p: usize,
        o: usize,
        ttl: TurnsToLive,
    ) -> bool {
        let (pfm, ofm) = (fast_of(&pk[p]), fast_of(&pk[o]));
        let (pf, of) = (pk[p].mv(pfm), pk[o].mv(ofm));
        let (pf_cd, of_cd) = (pf.cooldown(), of.cooldown());
        let (pf_gain, pf_turns) = (pf.energy_gain(), pf.turns());
        let (of_gain, of_turns, of_damage) = (of.energy_gain(), of.turns(), of.damage);
        let ac = pk[p].active_charged_moves;

        // Sequential rules: later ones override earlier ones.
        let mut target_cooldown = TARGET_COOLDOWN_DEFAULT;
        if pf_cd >= SLOW_FAST_MOVE {
            target_cooldown = TARGET_COOLDOWN_LONG;
        }
        if pf_cd >= MID_FAST_MOVE && of_cd == OPP_SLOW_FAST_MOVE {
            target_cooldown = TARGET_COOLDOWN_LONG;
        }
        if pf_cd == TARGET_COOLDOWN_LONG && of_cd == SLOW_FAST_MOVE {
            target_cooldown = TARGET_COOLDOWN_LONG;
        }
        if pf_cd == of_cd {
            target_cooldown = 0;
        }
        if pf_cd % of_cd == 0 && pf_cd > of_cd {
            target_cooldown = 0;
        }

        let opp_cooldown = pk[o].cooldown;
        if !((opp_cooldown == 0 || opp_cooldown > target_cooldown) && target_cooldown > 0) {
            return false;
        }

        let mut optimize = true;
        if pk[p].hp <= of_damage {
            optimize = false;
        }

        let actor = pk[p].index;
        let queued_fast_moves = 1 + self
            .queued
            .iter()
            .filter(|&&ai| {
                let a = &self.actions[ai];
                a.actor == actor && a.kind == ActionKind::Fast
            })
            .count() as i32;
        if pk[p].energy + pf_gain * queued_fast_moves > ENERGY_CAP {
            optimize = false;
        }

        let mut turns_planned = f64::from(pf_turns)
            + (f64::from(pk[p].energy) / f64::from(pk[p].mv(ac.get(0)).energy())).floor();
        if pk[p].stats.atk < pk[o].stats.atk {
            turns_planned += 1.0;
        }
        if ttl.limited && turns_planned > ttl.turns {
            optimize = false;
        }

        if pk[o].shields == 0 {
            for m in ac.iter() {
                let damage = self.damage(pk, p, o, m);
                pk[p].mv_mut(m).damage = damage;
                if pk[p].energy >= pk[p].mv(m).energy() && damage >= pk[o].hp {
                    optimize = false;
                    break;
                }
            }
        }

        let (hp, opp_fast_damage) = (f64::from(pk[p].hp), f64::from(of_damage));
        let opp_moves = pk[o].active_charged_moves;
        let fast_moves_in_fast_move = (f64::from(pf_cd) / f64::from(of_cd)).floor();
        for om in opp_moves.iter() {
            let fast_moves_from_charged =
                (f64::from(pk[o].mv(om).energy() - pk[o].energy) / f64::from(of_gain)).ceil();
            let turns_from_move = fast_moves_from_charged * f64::from(of_turns) + 1.0;
            let damage = self.damage(pk, o, p, om);
            pk[o].mv_mut(om).damage = damage;
            let mut move_damage = f64::from(damage) + opp_fast_damage * fast_moves_in_fast_move;
            if pk[p].shields > 0 {
                move_damage = 1.0 + opp_fast_damage * fast_moves_in_fast_move;
            }
            if turns_from_move <= f64::from(pf_turns) && move_damage >= hp {
                optimize = false;
                break;
            }
        }

        let fast_moves_in_fast_move = ((f64::from(pf_cd) + TURN) / f64::from(of_cd)).floor();
        if hp <= opp_fast_damage * fast_moves_in_fast_move {
            optimize = false;
        }
        optimize
    }
}
