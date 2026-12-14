//! The plan search of `decideAction`, PvPoke's DPQueue of ActionLogic.js: a breadth-first search,
//! ordered by turn, over the charged moves the Pokemon can use, until the first state in which the opponent
//! faints. A state's move list is a node of a persistent list (move and parent), so child states share their
//! prefix.

use super::dp_queue::{NONE, Queue, State};
use super::fast_of;
use crate::pokemon::{Arena, BuffTarget, Move, MoveId, Pokemon};

/// The search stops without a plan after this many states.
const MAX_STATES: usize = 500;
/// The attack stage cap of the search (not the gamemaster setting).
const BUFF_CAP: i32 = 4;
const ENERGY_LIMIT: i32 = 100;

#[derive(Clone, Copy, Debug)]
struct Node {
    m: MoveId,
    parent: u32,
}

/// The buffers of the plan search, owned by the battle and reused.
#[derive(Clone, Debug, Default)]
pub(super) struct Search {
    queue: Queue,
    nodes: Vec<Node>,
    /// The plan of the last search that found one: the moves of its first finished state.
    pub plan: Vec<MoveId>,
}

/// Whether the stat changes of m certainly raise the user's stages.
fn certain_self_buff(m: &Move) -> bool {
    m.certain_buffs() && m.buff_target == Some(BuffTarget::User) && m.buffs[0] + m.buffs[1] > 0
}

impl Search {
    fn push(&mut self, parent: u32, m: MoveId) -> u32 {
        let idx = u32::try_from(self.nodes.len()).expect("node count");
        self.nodes.push(Node { m, parent });
        idx
    }

    /// The self-debuffing moves of a move list, minus its certain self-buffing moves.
    fn debuff_count(nodes: &[Node], p: &Pokemon, mut node: u32) -> i32 {
        let mut c = 0;
        while node != NONE {
            let Node { m, parent } = nodes[node as usize];
            let m = p.mv(m);
            if m.self_debuffing {
                c += 1;
            }
            if certain_self_buff(m) {
                c -= 1;
            }
            node = parent;
        }
        c
    }

    /// `search`: the plan search of list Pokemon p against o. It is false when the search hits the state cap or
    /// finds no plan. When it finds one, it writes p's `turns_to_ko` and the plan.
    #[inline(never)]
    pub(super) fn run(
        &mut self,
        league: &Arena,
        pk: &mut [Pokemon],
        p: usize,
        o: usize,
        turns: i32,
    ) -> bool {
        let ac = pk[p].active_charged_moves;
        let ac_len = ac.len();
        let pfm = fast_of(&pk[p]);
        let (fast_energy, fast_turns) = {
            let f = pk[p].mv(pfm);
            (f64::from(f.energy_gain()), f64::from(f.turns()))
        };
        // Melmetal against Cresselia: skip self-debuffing moves while the opponent's current HP is high.
        let melmetal = pk[p].is_melmetal()
            && pk[o].is_cresselia()
            && ac.iter().any(|m| !pk[p].mv(m).self_debuffing);

        #[derive(Clone, Copy)]
        struct MoveInfo {
            id: MoveId,
            energy: f64,
            attack_delta: i32,
            stackable: bool,
            self_debuffing: bool,
            self_buff: bool,
            melmetal_factor: f64,
        }
        let dummy = MoveInfo {
            id: pfm,
            energy: 0.0,
            attack_delta: 0,
            stackable: false,
            self_debuffing: false,
            self_buff: false,
            melmetal_factor: 0.0,
        };
        let mut info = [dummy; 3];

        // Pre-read base (cur.buffs == 0) move damages once and lazily cache any other attack stage [-4..4].
        let mut fast_dmg_by_buff = [0.0f64; 9];
        let mut move_dmg_by_buff = [[0.0f64; 3]; 9];
        let mut buff_cached: u16 = 1u16 << 4;
        fast_dmg_by_buff[4] = f64::from(pk[p].damage_to(pfm, &pk[o].defender(), league));
        for (n, m) in ac.iter().enumerate() {
            move_dmg_by_buff[4][n] = f64::from(pk[p].damage_to(m, &pk[o].defender(), league));
            let mv = pk[p].mv(m);
            let mut attack_delta = 0;
            if mv.certain_buffs() && mv.buff_target == Some(BuffTarget::User) {
                attack_delta += mv.buffs[0];
            }
            if mv.certain_buffs() && mv.buff_target == Some(BuffTarget::Opponent) {
                attack_delta -= mv.buffs[1];
            }
            let melmetal_factor =
                if melmetal && mv.self_debuffing && mv.buffs[1] < 1 && mv.buffs[0] < BUFF_CAP {
                    1.0 + 4.0 / (4.0 - f64::from(mv.buffs[0]))
                } else {
                    0.0
                };
            info[n] = MoveInfo {
                id: m,
                energy: f64::from(mv.energy()),
                attack_delta,
                stackable: mv.self_debuffing && mv.buffs[0] < 0 && mv.energy() * 2 <= ENERGY_LIMIT,
                self_debuffing: mv.self_debuffing,
                self_buff: certain_self_buff(mv),
                melmetal_factor,
            };
        }
        let opp_hp_start = f64::from(pk[o].hp);

        self.queue.reset();
        self.nodes.clear();
        self.plan.clear();
        self.queue.insert(
            State {
                energy: f64::from(pk[p].energy),
                opp_health: opp_hp_start,
                turn: 0.0,
                opp_shields: pk[o].shields,
                buffs: 0,
                moves: NONE,
                next: NONE,
            },
            false,
        );

        let mut best_finish_turn = f64::INFINITY;
        let mut state_count = 0;
        let mut finished = None;
        while let Some(mut cur) = self.queue.pop_front() {
            if state_count >= MAX_STATES {
                return false;
            }
            state_count += 1;
            cur.buffs = cur.buffs.clamp(-BUFF_CAP, BUFF_CAP);
            if cur.opp_health <= 0.0 {
                finished = Some(cur);
                break;
            }

            let bi = (cur.buffs + BUFF_CAP) as usize;
            if (buff_cached & (1u16 << bi)) == 0 {
                let current = pk[p].stat_buffs;
                pk[p].apply_stat_buffs([cur.buffs, 0]);
                fast_dmg_by_buff[bi] = f64::from(pk[p].damage_to(pfm, &pk[o].defender(), league));
                for (n, mi) in info.iter().take(ac_len).enumerate() {
                    move_dmg_by_buff[bi][n] =
                        f64::from(pk[p].damage_to(mi.id, &pk[o].defender(), league));
                }
                pk[p].stat_buffs = current;
                buff_cached |= 1u16 << bi;
            }
            let fast_damage = fast_dmg_by_buff[bi];
            let mut farmed = false;

            for (n, &mi) in info.iter().take(ac_len).enumerate() {
                let move_damage = move_dmg_by_buff[bi][n];
                let m = mi.id;
                let energy = mi.energy;
                if mi.melmetal_factor > 0.0 && opp_hp_start > move_damage * mi.melmetal_factor {
                    continue;
                }

                // Farm the opponent down with fast moves: identical across moves of `ac`, so insert at most once
                // per popped state (and skip if strictly later than an already-queued finished state).
                if !farmed {
                    farmed = true;
                    let moves_to_farm_down = (cur.opp_health / fast_damage).ceil();
                    let farm_turn = cur.turn + moves_to_farm_down * fast_turns;
                    if self.queue.is_slow_only()
                        || farm_turn <= best_finish_turn
                        || farm_turn.is_nan()
                    {
                        if farm_turn < best_finish_turn {
                            best_finish_turn = farm_turn;
                        }
                        self.queue.insert(
                            State {
                                energy: cur.energy + fast_energy * moves_to_farm_down,
                                opp_health: 0.0,
                                turn: farm_turn,
                                opp_shields: 0,
                                buffs: cur.buffs,
                                moves: cur.moves,
                                next: NONE,
                            },
                            false,
                        );
                    }
                }

                let attack_mult = cur.buffs + mi.attack_delta;
                let stackable = mi.stackable;
                let (self_debuffing, self_buff) = (mi.self_debuffing, mi.self_buff);

                let new_shields = (cur.opp_shields - 1).max(0);
                let next = |energy: f64, opp_health: f64, turn: f64, moves| State {
                    energy,
                    opp_health,
                    turn,
                    opp_shields: new_shields,
                    buffs: attack_mult,
                    moves,
                    next: NONE,
                };
                // Stack two attack-debuffing moves: the state after the fast moves to the second one.
                let stacked = || {
                    let q = ((energy * 2.0 - cur.energy) / fast_energy).ceil();
                    let dt = q * fast_turns;
                    let new_energy = q * fast_energy + cur.energy - energy;
                    let mut opp_health = cur.opp_health - fast_damage * q;
                    if cur.opp_shields > 0 {
                        opp_health -= 1.0;
                    } else {
                        opp_health -= move_damage;
                    }
                    let skip = dt == 0.0;
                    (new_energy, opp_health, dt + cur.turn + 1.0, skip)
                };

                if cur.energy >= energy {
                    let next_turn = cur.turn + 1.0;
                    if self.queue.is_slow_only()
                        || next_turn <= best_finish_turn
                        || next_turn.is_nan()
                    {
                        let mut new_opp_health = cur.opp_health - move_damage;
                        if cur.opp_shields > 0 {
                            new_opp_health = cur.opp_health - 1.0;
                        }
                        let new_energy = cur.energy - energy;
                        let nodes = &self.nodes;
                        let poke = &pk[p];
                        let mut current_debuffs: Option<i32> = None;
                        let insert = self.queue.dedup_front_turn(
                            next_turn,
                            |q| {
                                if q.opp_health == new_opp_health
                                    && q.buffs == attack_mult
                                    && q.energy == new_energy
                                {
                                    let queued = Self::debuff_count(nodes, poke, q.moves);
                                    let current = *current_debuffs.get_or_insert_with(|| {
                                        let mut c = Self::debuff_count(nodes, poke, cur.moves);
                                        if self_debuffing {
                                            c += 1;
                                        }
                                        if self_buff {
                                            c -= 1;
                                        }
                                        c
                                    });
                                    queued > current
                                } else {
                                    false
                                }
                            },
                            |q| q.opp_health == new_opp_health && q.buffs == attack_mult,
                        );
                        if insert {
                            if new_opp_health <= 0.0 && next_turn < best_finish_turn {
                                best_finish_turn = next_turn;
                            }
                            let moves = self.push(cur.moves, m);
                            self.queue
                                .insert(next(new_energy, new_opp_health, next_turn, moves), false);
                        }
                    }

                    if stackable {
                        let (new_energy, opp_health, new_turn, skip) = stacked();
                        if !skip
                            && (self.queue.is_slow_only()
                                || new_turn <= best_finish_turn
                                || new_turn.is_nan())
                        {
                            if opp_health <= 0.0 && new_turn < best_finish_turn {
                                best_finish_turn = new_turn;
                            }
                            let moves = self.push(cur.moves, m);
                            self.queue
                                .insert(next(new_energy, opp_health, new_turn, moves), false);
                        }
                    }
                } else {
                    let k = ((energy - cur.energy) / fast_energy).ceil();
                    let new_turn = cur.turn + k * fast_turns + 1.0;
                    if self.queue.is_slow_only()
                        || new_turn <= best_finish_turn
                        || new_turn.is_nan()
                    {
                        let new_energy = cur.energy - energy + fast_energy * k;
                        let mut new_opp_health = cur.opp_health - move_damage - fast_damage * k;
                        if cur.opp_shields > 0 {
                            new_opp_health = cur.opp_health - fast_damage * k - 1.0;
                        }
                        if new_opp_health <= 0.0 && new_turn < best_finish_turn {
                            best_finish_turn = new_turn;
                        }
                        let moves = self.push(cur.moves, m);
                        self.queue
                            .insert(next(new_energy, new_opp_health, new_turn, moves), true);
                    }

                    if stackable {
                        let (new_energy, opp_health, new_turn, _) = stacked();
                        if self.queue.is_slow_only()
                            || new_turn <= best_finish_turn
                            || new_turn.is_nan()
                        {
                            if opp_health <= 0.0 && new_turn < best_finish_turn {
                                best_finish_turn = new_turn;
                            }
                            let moves = self.push(cur.moves, m);
                            self.queue
                                .insert(next(new_energy, opp_health, new_turn, moves), true);
                        }
                    }
                }
            }
        }

        let Some(fin) = finished else {
            return false;
        };
        pk[p].turns_to_ko = f64::from(turns) + fin.turn;
        let mut node = fin.moves;
        while node != NONE {
            let Node { m, parent } = self.nodes[node as usize];
            self.plan.push(m);
            node = parent;
        }
        self.plan.reverse();
        true
    }
}
