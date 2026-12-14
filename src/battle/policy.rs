//! Action selection in PvPoke's ActionLogic.js.
use super::random::{Weighted, choose_option};
use super::{Battle, ENERGY_CAP};
use crate::pokemon::{MoveId, Pokemon};

/// How the Pokemon of a simulated battle decide: the default battle logic and shield rules, or random choices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecisionMethod {
    #[default]
    Default,
    Random,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RandomChoice {
    Charged(usize),
    Fast,
}

impl Battle {
    /// Sets the decision method (`SetDecisionMethod`).
    pub fn set_decision_method(&mut self, method: DecisionMethod) {
        self.decision_method = method;
    }

    /// `decideRandomAction`: chooses an action at random, weighted by energy and damage (`DecisionMethod::Random`).
    pub(super) fn decide_random_action(
        &mut self,
        pk: &mut [Pokemon],
        p: usize,
        o: usize,
    ) -> Option<MoveId> {
        let mut fast_move_weight = 10.0;
        let mut has_knockout_move = false;
        let ac = pk[p].active_charged_moves;

        #[derive(Clone, Copy)]
        struct ChargedValue {
            move_id: MoveId,
            damage: i32,
            weight: f64,
            index: usize,
        }

        let mut values = [ChargedValue {
            move_id: MoveId(0),
            damage: 0,
            weight: 0.0,
            index: 0,
        }; 3];
        let mut val_len = 0usize;

        for i in 0..ac.len() {
            let m = ac.get(i);
            if pk[p].energy >= pk[p].mv(m).energy() {
                let damage = self.damage(pk, p, o, m);
                pk[p].mv_mut(m).damage = damage;
                let energy = pk[p].energy;
                let best_energy = pk[p].best_charged_move.map_or(0, |b| pk[p].mv(b).energy());
                let mut weight = if energy < best_energy {
                    (f64::from(energy) / 50.0).round()
                } else {
                    (f64::from(energy) / 4.0).round()
                };
                if has_knockout_move {
                    weight = 0.0;
                }
                if damage >= pk[o].hp && pk[o].shields == 0 {
                    fast_move_weight = 0.0;
                    has_knockout_move = true;
                }
                if i > 0 {
                    let m0 = pk[p].mv(ac.get(0));
                    let mi = pk[p].mv(m);
                    if mi.damage < m0.damage && mi.energy() >= m0.energy() && !mi.self_buffing {
                        weight = 0.0;
                    }
                }
                if energy == ENERGY_CAP {
                    weight *= 2.0;
                }
                values[val_len] = ChargedValue {
                    move_id: m,
                    damage,
                    weight,
                    index: i,
                };
                val_len += 1;
            }
        }

        if val_len > 1 {
            let opp_hp = pk[o].hp;
            let opp_shields = pk[o].shields;
            if values[0].damage >= opp_hp && values[1].damage >= opp_hp && opp_shields > 0 {
                let m0 = pk[p].mv(values[0].move_id);
                let m1 = pk[p].mv(values[1].move_id);
                if m0.self_debuffing && !m1.self_debuffing && m1.energy() <= m0.energy() {
                    values[0].weight = 0.0;
                } else if m1.self_debuffing && !m0.self_debuffing && m0.energy() <= m1.energy() {
                    values[1].weight = 0.0;
                }
            }
        }

        let mut options = [Weighted {
            name: RandomChoice::Fast,
            weight: 0.0,
        }; 4];
        for (k, v) in values[..val_len].iter().enumerate() {
            options[k] = Weighted {
                name: RandomChoice::Charged(v.index),
                weight: v.weight,
            };
        }
        options[val_len] = Weighted {
            name: RandomChoice::Fast,
            weight: fast_move_weight,
        };
        let r = self.random();
        let chosen = choose_option(r, &options[..=val_len]);
        match chosen.name {
            RandomChoice::Charged(0) => Some(ac.get(0)),
            RandomChoice::Charged(1) => Some(ac.get(1)),
            // FAST_MOVE and CHARGED_MOVE_2 use the fast move.
            _ => None,
        }
    }
}
