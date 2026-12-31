//! The default battle logic: the survival check, the lethal moves, the move timing of `timing.rs`, the many-cycles
//! rule, then the plan search of `dp.rs` and the move selection of `plan.rs`; `would_shield` is in
//! `wouldshield.rs`. The move damage values are read and written at the points where the result depends on them.

use super::plan::select_from_plan;
use super::timing::optimize_timing;
use super::wouldshield::would_shield;
use super::{Battle, ENERGY_CAP, TURN_MS, fast_of, league_of};
use crate::gamemaster::FormChangeEffect;
use crate::pokemon::{Arena, MoveId, Pokemon};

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

impl SurvivalState {
    /// The state after a charged move of the opponent.
    fn after_charged(self, damage: i32, energy: i32) -> SurvivalState {
        SurvivalState {
            hp: self.hp - damage,
            op_energy: self.op_energy - energy,
            turn: self.turn + 1,
            shields: self.shields,
        }
    }
}

impl TurnsToLive {
    fn live_for(&mut self, turns: f64) {
        if !self.limited || turns < self.turns {
            self.turns = turns;
            self.limited = true;
        }
    }
}

/// `decideAction`: the charged move that list Pokemon p uses against o this turn, or `None` for the fast
/// move. It writes the damage of the active charged moves of both (move timing), of the moves that
/// `would_shield` examines, and p's `turns_to_ko` (plan search).
pub(crate) fn decide_action(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
) -> Option<MoveId> {
    // No charged move ready, or farming energy.
    if pk[p].active_charged_moves.is_empty() {
        return None;
    }
    let fastest = pk[p]
        .fastest_charged_move
        .expect("active moves have a fastest move");
    if pk[p].energy < pk[p].mv(fastest).energy() || pk[p].farm_energy {
        return None;
    }

    let ttl = turns_to_live(b, pk, p, o);
    if about_to_faint(&pk[p], &pk[o], ttl) {
        return ready_play_move(b, pk, p, o).or_else(|| most_damaging_move(b, pk, p, o));
    }
    if let Some(m) = lethal_move(b, pk, p, o) {
        return Some(m);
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
    if pk[p].optimize_move_timing && optimize_timing(b, pk, p, o, ttl) {
        return None;
    }

    if pk[p].play.is_some() {
        return ready_play_move(b, pk, p, o);
    }

    if let Some(m) = gulp_move(&pk[p], &pk[o]) {
        return Some(m);
    }
    match many_cycles_move(b, pk, p, o, fastest) {
        ManyCycles::Decided(decision) => decision,
        ManyCycles::Few => planned_move(b, pk, p, o),
    }
}

/// The turns that list Pokemon p has left against o: the survival search, less a turn when a fast move of o is
/// about to land.
fn turns_to_live(b: &mut Battle, pk: &[Pokemon], p: usize, o: usize) -> TurnsToLive {
    let opp_fast_damage = b.damage(pk, o, p, fast_of(&pk[o]));
    let mut ttl = survival(b, pk, p, o, opp_fast_damage);

    let (pf, of) = (pk[p].mv(fast_of(&pk[p])), pk[o].mv(fast_of(&pk[o])));
    let (hp, opp_cooldown, opp_hp) = (pk[p].hp, pk[o].cooldown, pk[o].hp);
    if hp <= of.damage * 2 && of.cooldown() == TURN_MS {
        ttl.turns -= 1.0;
    }
    if hp <= of.damage && opp_cooldown > 0 && of.cooldown() > TURN_MS {
        ttl = TurnsToLive {
            turns: f64::from(opp_cooldown) / TURN,
            limited: true,
        };
        if opp_hp > pf.damage {
            ttl.turns -= 1.0;
        }
    }
    if hp <= of.damage
        && opp_cooldown == 0
        && of.cooldown() <= pf.cooldown() + TURN_MS
        && opp_hp > pf.damage
    {
        ttl.turns -= 1.0;
    }
    ttl
}

/// Whether p faints before its next fast move ends.
fn about_to_faint(p: &Pokemon, o: &Pokemon, ttl: TurnsToLive) -> bool {
    let wins_cmp = p.stats.atk >= o.stats.atk;
    let cooldown = f64::from(p.mv(fast_of(p)).cooldown());
    let ttl_ms = ttl.turns * TURN;
    ttl.limited
        && (ttl_ms < cooldown
            || ttl_ms == cooldown && !wins_cmp
            || ttl_ms == cooldown && p.hp <= o.mv(fast_of(o)).damage)
}

/// The charged move that is ready and deals the most damage before p faints. A move counts twice when p has the
/// energy for two and attacks first.
fn most_damaging_move(b: &mut Battle, pk: &[Pokemon], p: usize, o: usize) -> Option<MoveId> {
    let mut max_damage_move = None;
    let mut prev_move_damage = -1;
    for m in pk[p].active_charged_moves.iter().rev() {
        let energy = pk[p].mv(m).energy();
        if pk[p].energy >= energy {
            let move_damage = b.damage(pk, p, o, m);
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
    max_damage_move
}

/// A ready charged move that knocks out o, when o has no shields and p's fast move does not knock it out.
fn lethal_move(b: &mut Battle, pk: &[Pokemon], p: usize, o: usize) -> Option<MoveId> {
    if pk[p].farm_energy || pk[o].shields != 0 {
        return None;
    }
    let fast_damage = pk[p].mv(fast_of(&pk[p])).damage;
    for (n, m) in pk[p].active_charged_moves.iter().enumerate() {
        if pk[p].energy >= pk[p].mv(m).energy()
            && pk[o].hp <= b.damage(pk, p, o, m)
            && !pk[p].mv(m).self_debuffing
            && (n == 0 || n == 1 && pk[p].bait_shields == 0)
            && pk[o].hp > fast_damage
        {
            return Some(m);
        }
    }
    None
}

/// The charged move of the play of p that is ready: one that knocks out o, else the one for the shields of o.
fn ready_play_move(b: &mut Battle, pk: &[Pokemon], p: usize, o: usize) -> Option<MoveId> {
    let (poke, opponent) = (&pk[p], &pk[o]);
    let play = poke.play?;
    let ready = |&m: &MoveId| poke.energy >= poke.mv(m).energy();
    if opponent.shields > 0 {
        return poke.charged_moves.get(play.shielded).filter(ready);
    }
    let mut moves = poke.active_charged_moves.iter().filter(ready);
    moves
        .find(|&m| b.damage(pk, p, o, m) >= opponent.hp)
        .or_else(|| poke.charged_moves.get(play.open).filter(ready))
}

/// Cramorant: use Dive or Surf to gulp.
fn gulp_move(p: &Pokemon, o: &Pokemon) -> Option<MoveId> {
    if !p.special.is_cramorant_active() {
        return None;
    }
    let ac = &p.active_charged_moves;
    let gulp = ac
        .iter()
        .find(|&m| matches!(p.mv(m).id(), "DIVE" | "SURF"))?;
    let non_gulp = ac.iter().find(|&m| p.mv(m).id() != "DIVE")?;
    let (g, n) = (p.mv(gulp), p.mv(non_gulp));
    let use_gulp = p.energy >= g.energy()
        && f64::from(o.hp) > f64::from(n.damage) * GULP_HP_FACTOR
        && n.dpe / g.dpe < GULP_DPE_RATIO;
    use_gulp.then_some(gulp)
}

/// The result of the many-cycles rule.
enum ManyCycles {
    /// The rule decides: a charged move, or `None` for the fast move.
    Decided(Option<MoveId>),
    /// Few cycles are left: the plan search decides.
    Few,
}

/// Many cycles left: use the best charged move (or a non-debuffing or bait move).
fn many_cycles_move(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
    fastest: MoveId,
) -> ManyCycles {
    let pfm = fast_of(&pk[p]);
    let fast_damage = b.damage(pk, p, o, pfm);
    let best = pk[p]
        .best_charged_move
        .expect("active moves have a best move");
    let best_damage = b.damage(pk, p, o, best);
    let (bm, fm) = (pk[p].mv(best), pk[p].mv(fastest));
    let gain = pk[p].mv(pfm).energy_gain();
    let best_cycle_damage = f64::from(best_damage)
        + f64::from(fast_damage) * (f64::from(bm.energy()) / f64::from(gain)).ceil();

    // More than one best charged move to KO: use a ready self-buffing move first when it is close in DPE and
    // energy.
    let opp_hp = f64::from(pk[o].hp);
    if opp_hp / f64::from(best_damage) > 1.0
        && opp_hp / best_cycle_damage > SELF_BUFF_CYCLE_RATIO
        && let Some(m) = close_self_buff(&pk[p], best)
    {
        return ManyCycles::Decided(Some(m));
    }

    let mut threshold = CYCLE_THRESHOLD;
    if bm.self_debuffing && bm.energy() > fm.energy() && bm.dpe / fm.dpe < DEBUFF_DPE_RATIO {
        threshold = CYCLE_THRESHOLD_DEBUFF;
    }
    if opp_hp / best_cycle_damage > threshold {
        let selected = select_cycle_move(b, pk, p, o, best);
        ManyCycles::Decided(ready_cycle_move(&pk[p], selected))
    } else {
        ManyCycles::Few
    }
}

/// The first ready self-buffing move, when the best move is not self-buffing and the two are close in DPE and
/// energy.
fn close_self_buff(p: &Pokemon, best: MoveId) -> Option<MoveId> {
    let (ac, bm) = (&p.active_charged_moves, p.mv(best));
    if ac.len() <= 1 || bm.self_buffing {
        return None;
    }
    let buff = ac
        .iter()
        .find(|&m| m != best && p.mv(m).self_buffing && p.mv(m).energy() <= p.energy)?;
    let m = p.mv(buff);
    (m.dpe / bm.dpe > SELF_BUFF_DPE_RATIO && m.energy() - bm.energy() <= SELF_BUFF_ENERGY_MARGIN)
        .then_some(buff)
}

/// The move that p spams: the best move, a non-debuffing move with a close DPE, or the bait move while o would
/// shield.
fn select_cycle_move(
    b: &mut Battle,
    pk: &mut [Pokemon],
    p: usize,
    o: usize,
    best: MoveId,
) -> MoveId {
    let ac = pk[p].active_charged_moves;
    let mut selected = best;
    if ac.len() <= 1 {
        return selected;
    }
    for ai in ac.iter() {
        let q = &pk[p];
        if q.mv(best).self_debuffing
            && !q.mv(ai).self_debuffing
            && q.mv(selected).dpe / q.mv(ai).dpe < DEBUFF_DPE_RATIO
        {
            selected = ai;
        }
        if pk[p].bait_shields != 0
            && pk[o].shields > 0
            && !pk[p].mv(ac.get(0)).self_debuffing
            && would_shield(b, pk, p, o, ai).value
        {
            selected = ac.get(0);
        }
    }
    selected
}

/// The selected move when p uses it now. A self-debuffing move waits until the fast moves cannot add more energy.
fn ready_cycle_move(p: &Pokemon, selected: MoveId) -> Option<MoveId> {
    if p.energy < p.mv(selected).energy() {
        return None;
    }
    if p.mv(selected).self_debuffing {
        let gain = f64::from(p.mv(fast_of(p)).energy_gain());
        let energy = f64::from(p.energy);
        let energy_to_reach = energy + ((ENERGY_CAP_F - energy) / gain).floor() * gain;
        if energy < energy_to_reach {
            return None;
        }
    }
    Some(selected)
}

/// Searches for the best move plan and selects its move.
fn planned_move(b: &mut Battle, pk: &mut [Pokemon], p: usize, o: usize) -> Option<MoveId> {
    let league = Arena::new(b.cp, b.level_cap);
    if !b.dp.run(&mut b.table, &league, pk, p, o, b.turns) {
        return None;
    }
    let mut plan = std::mem::take(&mut b.dp.plan);
    let decision = select_from_plan(b, pk, p, o, &mut plan);
    b.dp.plan = plan;
    decision
}

/// The survival search of `decideAction`: a depth-first search over the opponent's moves for the turns that
/// list Pokemon p has left against o.
fn survival(
    b: &mut Battle,
    pk: &[Pokemon],
    p: usize,
    o: usize,
    opp_fast_damage: i32,
) -> TurnsToLive {
    let mut ttl = TurnsToLive {
        turns: 0.0,
        limited: false,
    };
    let (poke, opp) = (&pk[p], &pk[o]);
    let (pfm, ofm) = (poke.mv(fast_of(poke)), opp.mv(fast_of(opp)));
    let (of_gain, of_turns) = (ofm.energy_gain(), ofm.turns());
    let wins_cmp = poke.stats.atk >= opp.stats.atk;
    let max_turn = if wins_cmp {
        pfm.turns()
    } else {
        pfm.turns() + 1
    };
    let start = survival_start(poke, opp, opp_fast_damage);
    if outlasts(opp, start, max_turn, opp_fast_damage) {
        return ttl;
    }

    // A state that the opponent's fast move cannot end soon is not searched further.
    let open = |s: &SurvivalState| s.hp <= opp_fast_damage || s.turn <= max_turn;
    let opp_ac = opp.active_charged_moves;
    let opp_fastest_energy = opp.fastest_charged_move.map(|m| opp.mv(m).energy());
    let mut opp_cm_dmg = [-1i32; 3];
    let league_o = league_of(b, o);
    let stack = &mut b.survival;
    stack.clear();
    stack.push(start);

    while let Some(cur) = stack.pop() {
        if cur.shields != 0 {
            let energy = opp_fastest_energy.expect("the opponent has a fastest charged move");
            if cur.op_energy >= energy {
                let mut next = cur.after_charged(1, energy);
                next.shields -= 1;
                if open(&next) {
                    stack.push(next);
                }
            }
        } else {
            for (ci, om) in opp_ac.iter().enumerate() {
                let energy = opp.mv(om).energy();
                if cur.op_energy < energy {
                    continue;
                }
                if opp_cm_dmg[ci] < 0 {
                    opp_cm_dmg[ci] = b.table.damage(opp.index, opp, poke, om, &league_o);
                }
                let move_damage = opp_cm_dmg[ci];
                if move_damage >= cur.hp {
                    ttl.live_for(f64::from(cur.turn));
                    // One turn more for the faster attacker when the fast moves line up.
                    if poke.stats.atk > opp.stats.atk && ofm.cooldown() % pfm.cooldown() == 0 {
                        ttl.turns += 1.0;
                    }
                    break;
                }
                let next = cur.after_charged(move_damage, energy);
                if open(&next) {
                    stack.push(next);
                }
            }
        }

        let next = SurvivalState {
            hp: cur.hp - opp_fast_damage,
            op_energy: cur.op_energy + of_gain,
            turn: cur.turn + of_turns,
            shields: cur.shields,
        };
        if next.hp <= 0 {
            ttl.live_for(f64::from(next.turn));
            break;
        }
        if open(&next) {
            stack.push(next);
        }
    }
    ttl
}

/// The first state of the survival search: now, or after the fast move that the opponent is using.
fn survival_start(poke: &Pokemon, opp: &Pokemon, opp_fast_damage: i32) -> SurvivalState {
    let mut start = SurvivalState {
        hp: poke.hp,
        op_energy: opp.energy,
        turn: 0,
        shields: poke.shields,
    };
    if opp.cooldown != 0 {
        start.hp -= opp_fast_damage;
        start.op_energy += opp.mv(fast_of(opp)).energy_gain();
        start.turn = opp.cooldown / TURN_MS;
    }
    start
}

/// Whether no state of the survival search can KO: the opponent cannot reach any charged move within `max_turn`,
/// and after the fast moves until then `hp > opp_fast_damage` (so the `turn > max_turn` state is pruned).
fn outlasts(opp: &Pokemon, start: SurvivalState, max_turn: i32, opp_fast_damage: i32) -> bool {
    if start.hp > opp_fast_damage && start.turn > max_turn {
        return true;
    }
    let fast = opp.mv(fast_of(opp));
    if fast.turns() <= 0 {
        return false;
    }
    let steps = ((max_turn - start.turn).max(0) / fast.turns()) + 1;
    let min_hp = start.hp - opp_fast_damage * steps;
    let max_energy = start.op_energy + fast.energy_gain() * (steps - 1);
    let fastest_energy = opp.fastest_charged_move.map(|m| opp.mv(m).energy());
    min_hp > opp_fast_damage
        && (fastest_energy.is_none_or(|e| max_energy < e)
            || (start.shields == 0 && opp.active_charged_moves.is_empty()))
}

/// `holdForMinior`: whether p keeps its energy with a fast move while p or its opponent is Minior in Meteor
/// Form: a charged move waits for the Core Form (higher attack for p, lower defense for the opponent), as long
/// as the next fast move does not waste energy and p lives longer than its next fast move.
fn hold_for_minior(p: &Pokemon, o: &Pokemon, ttl: TurnsToLive) -> bool {
    if !p.special.is_minior_meteor() && !o.special.is_minior_meteor() {
        return false;
    }
    let fm = p.mv(fast_of(p));
    ENERGY_CAP - p.energy >= fm.energy_gain() && (!ttl.limited || ttl.turns > f64::from(fm.turns()))
}
