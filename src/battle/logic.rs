//! The default battle logic: the survival check, the lethal
//! moves, the move timing of `timing.rs`, the many-cycles rule, then the plan search of `dp.rs` and the move
//! selection of `plan.rs`; `would_shield` is in `wouldshield.rs`. The move damage values are read and written at the points where the
//! result depends on them.

use super::{Battle, ENERGY_CAP, TURN_MS, fast_of};
use crate::gamemaster::FormChangeEffect;
use crate::pokemon::{MoveId, Pokemon};

// Constants of decide_action. Times are in ms.
const TURN: f64 = 500.0;
const ENERGY_CAP_F: f64 = 100.0;
const GULP_HP_FACTOR: f64 = 1.3;
const GULP_DPE_RATIO: f64 = 1.5;
const CYCLE_THRESHOLD: f64 = 2.0;
const CYCLE_THRESHOLD_DEBUFF: f64 = 1.1;
const DEBUFF_DPE_RATIO: f64 = 2.0;
const SELF_BUFF_CYCLE_RATIO: f64 = 0.8;
const SELF_BUFF_DPE_RATIO: f64 = 0.6;
const SELF_BUFF_ENERGY_MARGIN: i32 = 10;

/// One state of the survival search.
#[derive(Clone, Copy, Debug)]
pub(super) struct SurvivalState {
    hp: i32,
    op_energy: i32,
    turn: i32,
    shields: i32,
}

/// The turns a Pokemon has left: `None` when no sequence of the opponent knocks it out (no limit).
#[derive(Clone, Copy, Debug)]
pub(super) struct TurnsToLive {
    pub turns: f64,
    pub limited: bool,
}

impl TurnsToLive {
    fn live_for(&mut self, turns: f64) {
        if !self.limited || turns < self.turns {
            self.turns = turns;
            self.limited = true;
        }
    }
}

impl Battle {
    /// `decideAction`: the charged move that list Pokemon p uses against o this turn, or `None` for the fast
    /// move. It writes the damage of the active charged moves of both (move timing), of the moves that
    /// `would_shield` examines, and p's `turns_to_ko` (plan search).
    pub(crate) fn decide_action(
        &mut self,
        pk: &mut [Pokemon],
        p: usize,
        o: usize,
    ) -> Option<MoveId> {
        let ac = pk[p].active_charged_moves;

        // No charged move ready, or farming energy.
        if ac.is_empty() {
            return None;
        }
        let fastest = pk[p]
            .fastest_charged_move
            .expect("active moves have a fastest move");
        if pk[p].energy < pk[p].mv(fastest).energy() || pk[p].farm_energy {
            return None;
        }

        let wins_cmp = pk[p].stats.atk >= pk[o].stats.atk;
        let (pfm, ofm) = (fast_of(&pk[p]), fast_of(&pk[o]));
        let fast_damage = self.damage(pk, p, o, pfm);
        let opp_fast_damage = self.damage(pk, o, p, ofm);

        let mut ttl = self.survival(pk, p, o, opp_fast_damage);

        // About to faint: use the most damaging charged move that is ready.
        let (pf, of) = (pk[p].mv(pfm), pk[o].mv(ofm));
        let (pf_damage, pf_cooldown, of_damage, of_cooldown) =
            (pf.damage, pf.cooldown(), of.damage, of.cooldown());
        let (hp, opp_cooldown, opp_hp) = (pk[p].hp, pk[o].cooldown, pk[o].hp);
        if hp <= of_damage * 2 && of_cooldown == TURN_MS {
            ttl.turns -= 1.0;
        }
        if hp <= of_damage && opp_cooldown > 0 && of_cooldown > TURN_MS {
            ttl = TurnsToLive {
                turns: f64::from(opp_cooldown) / TURN,
                limited: true,
            };
            if opp_hp > pf_damage {
                ttl.turns -= 1.0;
            }
        }
        if hp <= of_damage
            && opp_cooldown == 0
            && of_cooldown <= pf_cooldown + TURN_MS
            && opp_hp > pf_damage
        {
            ttl.turns -= 1.0;
        }

        let (ttl_ms, cooldown) = (ttl.turns * TURN, f64::from(pf_cooldown));
        if ttl.limited
            && (ttl_ms < cooldown
                || ttl_ms == cooldown && !wins_cmp
                || ttl_ms == cooldown && hp <= of_damage)
        {
            let mut max_damage_move = None;
            let mut prev_move_damage = -1;
            for m in ac.iter().rev() {
                let energy = pk[p].mv(m).energy();
                if pk[p].energy >= energy {
                    let move_damage = self.damage(pk, p, o, m);
                    if move_damage > prev_move_damage {
                        max_damage_move = Some(m);
                        prev_move_damage = move_damage;
                    }
                    if pk[p].energy >= energy * 2
                        && pk[p].stats.atk > pk[o].stats.atk
                        && move_damage * 2 > prev_move_damage
                    {
                        max_damage_move = Some(m);
                        prev_move_damage = move_damage * 2;
                    }
                }
            }
            return max_damage_move;
        }

        // A lethal charged move.
        if !pk[p].farm_energy && pk[o].shields == 0 {
            for (n, m) in ac.iter().enumerate() {
                if pk[p].energy >= pk[p].mv(m).energy() {
                    let move_damage = self.damage(pk, p, o, m);
                    if pk[o].hp <= move_damage
                        && !pk[p].mv(m).self_debuffing
                        && (n == 0 || n == 1 && pk[p].bait_shields == 0)
                        && pk[o].hp > pf_damage
                    {
                        return Some(m);
                    }
                }
            }
        }

        // A disguised opponent (Mimikyu): break the disguise with the fastest charged move.
        if let Some(fc) = pk[o].form_change
            && fc.effect == Some(FormChangeEffect::Protect)
            && pk[o].shields == 0
            && pk[p].energy >= pk[p].mv(fastest).energy()
            && !pk[p].mv(fastest).self_debuffing
        {
            return Some(fastest);
        }

        // Minior in Meteor Form (either side): keep the energy for the Core Form.
        if hold_for_minior(&pk[p], &pk[o], ttl) {
            return None;
        }

        // Optimize the move timing.
        if pk[p].optimize_move_timing && self.optimize_timing(pk, p, o, ttl) {
            return None;
        }

        // Cramorant: use Dive or Surf to gulp.
        if pk[p].is_cramorant_active() {
            let q = &pk[p];
            let gulp = ac.iter().find(|&m| matches!(q.mv(m).id(), "DIVE" | "SURF"));
            let non_gulp = ac.iter().find(|&m| q.mv(m).id() != "DIVE");
            if let (Some(g), Some(n)) = (gulp, non_gulp) {
                let (g, n) = (q.mv(g), q.mv(n));
                if q.energy >= g.energy()
                    && f64::from(pk[o].hp) > f64::from(n.damage) * GULP_HP_FACTOR
                    && n.dpe / g.dpe < GULP_DPE_RATIO
                {
                    return gulp;
                }
            }
        }

        // Many cycles left: use the best charged move (or a non-debuffing or bait move).
        let best = pk[p]
            .best_charged_move
            .expect("active moves have a best move");
        let best_damage = self.damage(pk, p, o, best);
        let (b, f) = (pk[p].mv(best), pk[p].mv(fastest));
        let gain = pk[p].mv(pfm).energy_gain();
        let best_cycle_damage = f64::from(best_damage)
            + f64::from(fast_damage) * (f64::from(b.energy()) / f64::from(gain)).ceil();

        // More than one best charged move to KO: use a ready self-buffing move first when it is close in DPE and
        // energy.
        let opp_hp = f64::from(pk[o].hp);
        if ac.len() > 1
            && !b.self_buffing
            && opp_hp / f64::from(best_damage) > 1.0
            && opp_hp / best_cycle_damage > SELF_BUFF_CYCLE_RATIO
        {
            let q = &pk[p];
            let buff = ac
                .iter()
                .find(|&m| m != best && q.mv(m).self_buffing && q.mv(m).energy() <= q.energy);
            if let Some(m) = buff
                && q.mv(m).dpe / b.dpe > SELF_BUFF_DPE_RATIO
                && q.mv(m).energy() - b.energy() <= SELF_BUFF_ENERGY_MARGIN
            {
                return buff;
            }
        }

        let mut threshold = CYCLE_THRESHOLD;
        if b.self_debuffing && b.energy() > f.energy() && b.dpe / f.dpe < DEBUFF_DPE_RATIO {
            threshold = CYCLE_THRESHOLD_DEBUFF;
        }
        if f64::from(pk[o].hp) / best_cycle_damage > threshold {
            let mut selected = best;
            if ac.len() > 1 {
                for i in 0..ac.len() {
                    let (q, ai) = (&pk[p], ac.get(i));
                    if q.mv(best).self_debuffing
                        && !q.mv(ai).self_debuffing
                        && q.mv(selected).dpe / q.mv(ai).dpe < DEBUFF_DPE_RATIO
                    {
                        selected = ai;
                    }
                    if pk[p].bait_shields != 0
                        && pk[o].shields > 0
                        && !pk[p].mv(ac.get(0)).self_debuffing
                        && self.would_shield(pk, p, o, ai).value
                    {
                        selected = ac.get(0);
                    }
                }
            }
            let q = &pk[p];
            if q.energy < q.mv(selected).energy() {
                return None;
            }
            if q.mv(selected).self_debuffing {
                // Wait until the fast moves cannot add more energy.
                let (energy, gain) = (f64::from(q.energy), f64::from(gain));
                let energy_to_reach = energy + ((ENERGY_CAP_F - energy) / gain).floor() * gain;
                if energy < energy_to_reach {
                    return None;
                }
            }
            return Some(selected);
        }

        // Search for the best move plan.
        let turns = self.turns;
        let league = self.league();
        let found = self.dp.run(&league, pk, p, o, turns);
        if !found {
            return None;
        }
        let mut plan = std::mem::take(&mut self.dp.plan);
        let decision = self.select_from_plan(pk, p, o, &mut plan);
        self.dp.plan = plan;
        decision
    }

    /// The survival search of `decideAction`: a depth-first search over the opponent's moves for the turns that
    /// list Pokemon p has left against o.
    fn survival(
        &mut self,
        pk: &[Pokemon],
        p: usize,
        o: usize,
        opp_fast_damage: i32,
    ) -> TurnsToLive {
        let mut ttl = TurnsToLive {
            turns: 0.0,
            limited: false,
        };
        let wins_cmp = pk[p].stats.atk >= pk[o].stats.atk;
        let (pfm, ofm) = (pk[p].mv(fast_of(&pk[p])), pk[o].mv(fast_of(&pk[o])));
        let (pf_turns, pf_cooldown) = (pfm.turns(), pfm.cooldown());
        let (of_gain, of_turns, of_cooldown) = (ofm.energy_gain(), ofm.turns(), ofm.cooldown());

        let max_turn = if wins_cmp { pf_turns } else { pf_turns + 1 };
        let opp_ac = pk[o].active_charged_moves;
        let opp_fastest_energy = pk[o].fastest_charged_move.map(|m| pk[o].mv(m).energy());
        let (opp, poke) = (&pk[o], &pk[p]);
        let (init_hp, init_energy, init_turn) = if opp.cooldown != 0 {
            (
                poke.hp - opp_fast_damage,
                opp.energy + of_gain,
                opp.cooldown / TURN_MS,
            )
        } else {
            (poke.hp, opp.energy, 0)
        };
        if init_hp > opp_fast_damage && init_turn > max_turn {
            return ttl;
        }
        // Fast path: if the opponent cannot reach any charged move within `max_turn` and even after `steps`
        // fast moves `hp > opp_fast_damage` (so the `turn > max_turn` state is pruned), no DFS state can KO.
        if of_turns > 0 {
            let steps = ((max_turn - init_turn).max(0) / of_turns) + 1;
            let min_hp = init_hp - opp_fast_damage * steps;
            let max_energy = init_energy + of_gain * (steps - 1);
            if min_hp > opp_fast_damage
                && (opp_fastest_energy.is_none_or(|e| max_energy < e)
                    || (poke.shields == 0 && opp_ac.is_empty()))
            {
                return ttl;
            }
        }

        let mut opp_cm_dmg = [-1i32; 3];
        let league_o = self.league_of(o);
        let stack = &mut self.survival;
        stack.clear();
        stack.push(SurvivalState {
            hp: init_hp,
            op_energy: init_energy,
            turn: init_turn,
            shields: poke.shields,
        });

        while let Some(cur) = stack.pop() {
            if cur.shields != 0 {
                let energy = opp_fastest_energy.expect("the opponent has a fastest charged move");
                if cur.op_energy >= energy {
                    let next_hp = cur.hp - 1;
                    let next_turn = cur.turn + 1;
                    if next_hp <= opp_fast_damage || next_turn <= max_turn {
                        stack.push(SurvivalState {
                            hp: next_hp,
                            op_energy: cur.op_energy - energy,
                            turn: next_turn,
                            shields: cur.shields - 1,
                        });
                    }
                }
            } else {
                for (ci, om) in opp_ac.iter().enumerate() {
                    let energy = pk[o].mv(om).energy();
                    if cur.op_energy >= energy {
                        let move_damage = if opp_cm_dmg[ci] >= 0 {
                            opp_cm_dmg[ci]
                        } else {
                            let d = pk[o].damage_to(om, &pk[p].defender(), &league_o);
                            opp_cm_dmg[ci] = d;
                            d
                        };
                        if move_damage >= cur.hp {
                            ttl.live_for(f64::from(cur.turn));
                            // One turn more for the faster attacker when the fast moves line up.
                            if pk[p].stats.atk > pk[o].stats.atk && of_cooldown % pf_cooldown == 0 {
                                ttl.turns += 1.0;
                            }
                            break;
                        }
                        let next_hp = cur.hp - move_damage;
                        let next_turn = cur.turn + 1;
                        if next_hp <= opp_fast_damage || next_turn <= max_turn {
                            stack.push(SurvivalState {
                                hp: next_hp,
                                op_energy: cur.op_energy - energy,
                                turn: next_turn,
                                shields: cur.shields,
                            });
                        }
                    }
                }
            }

            let next_hp = cur.hp - opp_fast_damage;
            if next_hp <= 0 {
                ttl.live_for(f64::from(cur.turn + of_turns));
                break;
            }
            let next_turn = cur.turn + of_turns;
            if next_hp <= opp_fast_damage || next_turn <= max_turn {
                stack.push(SurvivalState {
                    hp: next_hp,
                    op_energy: cur.op_energy + of_gain,
                    turn: next_turn,
                    shields: cur.shields,
                });
            }
        }
        ttl
    }
}

/// `holdForMinior`: whether p keeps its energy with a fast move while p or its opponent is Minior in Meteor
/// Form: a charged move waits for the Core Form (higher attack for p, lower defense for the opponent), as long
/// as the next fast move does not waste energy and p lives longer than its next fast move.
fn hold_for_minior(p: &Pokemon, o: &Pokemon, ttl: TurnsToLive) -> bool {
    if !p.is_minior_meteor() && !o.is_minior_meteor() {
        return false;
    }
    let fm = p.mv(fast_of(p));
    ENERGY_CAP - p.energy >= fm.energy_gain() && (!ttl.limited || ttl.turns > f64::from(fm.turns()))
}
