//! The plan search of `decideAction`, PvPoke's DPQueue of ActionLogic.js: a breadth-first search,
//! ordered by turn, over the charged moves the Pokemon can use, until the first state in which the opponent
//! faints. A state's move list is a node of a persistent list (move and parent), so child states share their
//! prefix.

use super::dp_queue::{NONE, Queue, State};
use super::fast_of;
use crate::pokemon::{Arena, BuffTarget, DamageTable, Move, MoveId, Pokemon};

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
    /// The turn of the first queued state in which the opponent faints.
    best_finish_turn: f64,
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
        table: &mut DamageTable,
        league: &Arena,
        pk: &mut [Pokemon],
        p: usize,
        o: usize,
        turns: i32,
    ) -> bool {
        let infos = move_infos(&pk[p], &pk[o]);
        let infos = &infos[..pk[p].active_charged_moves.len()];
        let fast = pk[p].mv(fast_of(&pk[p]));
        let fast = FastMove {
            energy: f64::from(fast.energy_gain()),
            turns: f64::from(fast.turns()),
        };
        // Pre-read the damage at the current attack stage. The other stages are read when a state needs them.
        let mut damages = [None; 9];
        damages[BUFF_CAP as usize] = Some(StageDamage::read(table, league, &pk[p], &pk[o], infos));
        let opp_hp_start = f64::from(pk[o].hp);

        self.start(&pk[p], &pk[o]);
        let mut state_count = 0;
        while let Some(mut cur) = self.queue.pop_front() {
            if state_count >= MAX_STATES {
                return false;
            }
            state_count += 1;
            cur.buffs = cur.buffs.clamp(-BUFF_CAP, BUFF_CAP);
            if cur.opp_health <= 0.0 {
                pk[p].turns_to_ko = f64::from(turns) + cur.turn;
                self.write_plan(cur.moves);
                return true;
            }

            let damage = *damages[(cur.buffs + BUFF_CAP) as usize].get_or_insert_with(|| {
                let current = pk[p].stat_buffs;
                pk[p].apply_stat_buffs([cur.buffs, 0]);
                let damage = StageDamage::read(table, league, &pk[p], &pk[o], infos);
                pk[p].stat_buffs = current;
                damage
            });
            let mut farmed = false;
            for (mi, move_damage) in infos.iter().zip(damage.moves) {
                if mi.melmetal_factor > 0.0 && opp_hp_start > move_damage * mi.melmetal_factor {
                    continue;
                }
                // The farm state is identical across the moves, so insert at most once per popped state.
                if !farmed {
                    farmed = true;
                    self.farm_down(&cur, fast, damage.fast);
                }
                let step = Step {
                    cur: &cur,
                    mi,
                    move_damage,
                    fast,
                    fast_damage: damage.fast,
                };
                if cur.energy >= mi.energy {
                    self.use_now(&step, &pk[p]);
                } else {
                    self.use_later(&step);
                }
                if mi.stackable {
                    self.use_twice(&step);
                }
            }
        }
        false
    }

    /// Empties the buffers and queues the state of the battle now.
    fn start(&mut self, p: &Pokemon, o: &Pokemon) {
        self.queue.reset();
        self.nodes.clear();
        self.plan.clear();
        self.best_finish_turn = f64::INFINITY;
        let now = State {
            energy: f64::from(p.energy),
            opp_health: f64::from(o.hp),
            turn: 0.0,
            opp_shields: o.shields,
            buffs: 0,
            moves: NONE,
            next: NONE,
        };
        self.queue.insert(now, false);
    }

    /// Whether a state at this turn can matter: it is not later than a queued finished state.
    #[inline(always)]
    fn in_time(&self, turn: f64) -> bool {
        self.queue.is_slow_only() || turn <= self.best_finish_turn || turn.is_nan()
    }

    #[inline(always)]
    fn insert(&mut self, state: State, strict: bool) {
        if state.opp_health <= 0.0 && state.turn < self.best_finish_turn {
            self.best_finish_turn = state.turn;
        }
        self.queue.insert(state, strict);
    }

    /// Farm the opponent down with fast moves.
    #[inline(always)]
    fn farm_down(&mut self, cur: &State, fast: FastMove, fast_damage: f64) {
        let moves_to_farm_down = (cur.opp_health / fast_damage).ceil();
        let turn = cur.turn + moves_to_farm_down * fast.turns;
        if self.in_time(turn) {
            let farmed = State {
                energy: cur.energy + fast.energy * moves_to_farm_down,
                opp_health: 0.0,
                turn,
                opp_shields: 0,
                buffs: cur.buffs,
                moves: cur.moves,
                next: NONE,
            };
            self.insert(farmed, false);
        }
    }

    /// Uses the move with the energy of the state, unless an equal or better state is queued at that turn.
    #[inline(always)]
    fn use_now(&mut self, step: &Step, p: &Pokemon) {
        let (cur, mi) = (step.cur, step.mi);
        let turn = cur.turn + 1.0;
        if !self.in_time(turn) {
            return;
        }
        let opp_health = cur.opp_health - step.shielded_damage();
        let energy = cur.energy - mi.energy;
        let buffs = cur.buffs + mi.attack_delta;
        let nodes = &self.nodes;
        let mut current_debuffs: Option<i32> = None;
        let insert = self.queue.dedup_front_turn(
            turn,
            |q| {
                if q.opp_health == opp_health && q.buffs == buffs && q.energy == energy {
                    let queued = Self::debuff_count(nodes, p, q.moves);
                    let current = *current_debuffs.get_or_insert_with(|| {
                        Self::debuff_count(nodes, p, cur.moves) + i32::from(mi.self_debuffing)
                            - i32::from(mi.self_buff)
                    });
                    queued > current
                } else {
                    false
                }
            },
            |q| q.opp_health == opp_health && q.buffs == buffs,
        );
        if insert {
            let moves = self.push(cur.moves, mi.id);
            self.insert(step.next(energy, opp_health, turn, moves), false);
        }
    }

    /// Uses the move after the fast moves that give its energy.
    #[inline(always)]
    fn use_later(&mut self, step: &Step) {
        let (cur, mi, fast) = (step.cur, step.mi, step.fast);
        let k = ((mi.energy - cur.energy) / fast.energy).ceil();
        let turn = cur.turn + k * fast.turns + 1.0;
        if self.in_time(turn) {
            let energy = cur.energy - mi.energy + fast.energy * k;
            // The order of the subtractions changes the last bits.
            let opp_health = if cur.opp_shields > 0 {
                cur.opp_health - step.fast_damage * k - 1.0
            } else {
                cur.opp_health - step.move_damage - step.fast_damage * k
            };
            let moves = self.push(cur.moves, mi.id);
            self.insert(step.next(energy, opp_health, turn, moves), true);
        }
    }

    /// Stacks two attack-debuffing moves: the state after the fast moves to the second one. A state that has the
    /// energy for both needs no fast moves and is not queued again.
    #[inline(always)]
    fn use_twice(&mut self, step: &Step) {
        let (cur, mi, fast) = (step.cur, step.mi, step.fast);
        let ready = cur.energy >= mi.energy;
        let q = ((mi.energy * 2.0 - cur.energy) / fast.energy).ceil();
        let dt = q * fast.turns;
        let turn = dt + cur.turn + 1.0;
        if !(ready && dt == 0.0) && self.in_time(turn) {
            let energy = q * fast.energy + cur.energy - mi.energy;
            let opp_health = cur.opp_health - step.fast_damage * q - step.shielded_damage();
            let moves = self.push(cur.moves, mi.id);
            self.insert(step.next(energy, opp_health, turn, moves), !ready);
        }
    }

    /// Writes the moves of a node, first to last, as the plan.
    fn write_plan(&mut self, mut node: u32) {
        while node != NONE {
            let Node { m, parent } = self.nodes[node as usize];
            self.plan.push(m);
            node = parent;
        }
        self.plan.reverse();
    }
}

/// The energy gain and the turns of the fast move.
#[derive(Clone, Copy)]
struct FastMove {
    energy: f64,
    turns: f64,
}

/// What the search reads of an active charged move.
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

/// The values of the active charged moves of p against o. The entries after the last move are not used.
fn move_infos(p: &Pokemon, o: &Pokemon) -> [MoveInfo; 3] {
    let ac = &p.active_charged_moves;
    // Melmetal against Cresselia: skip self-debuffing moves while the opponent's current HP is high.
    let melmetal = p.special.is_melmetal()
        && o.special.is_cresselia()
        && ac.iter().any(|m| !p.mv(m).self_debuffing);
    let mut infos = [MoveInfo {
        id: fast_of(p),
        energy: 0.0,
        attack_delta: 0,
        stackable: false,
        self_debuffing: false,
        self_buff: false,
        melmetal_factor: 0.0,
    }; 3];
    for (info, id) in infos.iter_mut().zip(ac.iter()) {
        let mv = p.mv(id);
        let attack_delta = match mv.buff_target {
            Some(BuffTarget::User) if mv.certain_buffs() => mv.buffs[0],
            Some(BuffTarget::Opponent) if mv.certain_buffs() => -mv.buffs[1],
            _ => 0,
        };
        let melmetal_factor =
            if melmetal && mv.self_debuffing && mv.buffs[1] < 1 && mv.buffs[0] < BUFF_CAP {
                1.0 + 4.0 / (4.0 - f64::from(mv.buffs[0]))
            } else {
                0.0
            };
        *info = MoveInfo {
            id,
            energy: f64::from(mv.energy()),
            attack_delta,
            stackable: mv.self_debuffing && mv.buffs[0] < 0 && mv.energy() * 2 <= ENERGY_LIMIT,
            self_debuffing: mv.self_debuffing,
            self_buff: certain_self_buff(mv),
            melmetal_factor,
        };
    }
    infos
}

/// The damage of the fast move and of the active charged moves at one attack stage.
#[derive(Clone, Copy)]
struct StageDamage {
    fast: f64,
    moves: [f64; 3],
}

impl StageDamage {
    /// The damage at the stage that p has now.
    fn read(
        table: &mut DamageTable,
        league: &Arena,
        p: &Pokemon,
        o: &Pokemon,
        infos: &[MoveInfo],
    ) -> StageDamage {
        let mut damage = |m| f64::from(table.damage(p.index, p, o, m, league));
        let mut moves = [0.0; 3];
        for (d, mi) in moves.iter_mut().zip(infos) {
            *d = damage(mi.id);
        }
        StageDamage {
            fast: damage(fast_of(p)),
            moves,
        }
    }
}

/// One charged move from one state.
struct Step<'a> {
    cur: &'a State,
    mi: &'a MoveInfo,
    move_damage: f64,
    fast: FastMove,
    fast_damage: f64,
}

impl Step<'_> {
    /// The damage of the move: 1 when the opponent shields it.
    #[inline(always)]
    fn shielded_damage(&self) -> f64 {
        if self.cur.opp_shields > 0 {
            1.0
        } else {
            self.move_damage
        }
    }

    /// The state after the move.
    #[inline(always)]
    fn next(&self, energy: f64, opp_health: f64, turn: f64, moves: u32) -> State {
        State {
            energy,
            opp_health,
            turn,
            opp_shields: (self.cur.opp_shields - 1).max(0),
            buffs: self.cur.buffs + self.mi.attack_delta,
            moves,
            next: NONE,
        }
    }
}
