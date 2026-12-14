//! `wouldShield` of the default battle logic.

use super::{Battle, fast_of};
use crate::pokemon::{MoveId, Pokemon};

const WS_CHARGED_KO_DIVISOR: f64 = 1.4;
const WS_FAST_DPT_SHIELD: f64 = 1.5;
const WS_FAST_DPT_HEAVY: f64 = 2.0;
const WS_HALF_DIVISOR: f64 = 2.0;
const WS_ATTACK_DEBUFF_RATIO: f64 = 0.55;
const WS_AEGIS_DAMAGE_FACTOR: f64 = 2.0;
const WS_GULP_DAMAGE_FACTOR: f64 = 2.2;
const WS_MINIOR_DAMAGE_FACTOR: f64 = 2.0;
const WS_CRAMORANT_SMALL_RATIO: f64 = 0.33;

/// The result of `would_shield`: the boolean decision and the weights for `DecisionMethod::Random`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShieldDecision {
    pub value: bool,
    pub shield_weight: f64,
    pub no_shield_weight: f64,
}

impl Battle {
    /// `wouldShield`: whether list Pokemon d would shield move m of a: when the move and the fast moves until
    /// the next one would leave it at the edge of fainting, or when a's charged moves are a threat. It writes
    /// the move's damage; the stat stages of a (when the move raises its attack) or else of d change for the
    /// fast damage and are restored. a and d may be one Pokemon (a mirror cell).
    pub(super) fn would_shield(
        &mut self,
        pk: &mut [Pokemon],
        a: usize,
        d: usize,
        m: MoveId,
    ) -> ShieldDecision {
        let mut use_shield = false;
        let mut shield_weight = 1.0;
        let no_shield_weight = 2.0;
        let damage = self.damage(pk, a, d, m);
        pk[a].mv_mut(m).damage = damage;
        let post_move_hp = pk[d].hp - damage;

        // The stages go to the attacker when the move raises its attack, else both to the defender, whatever
        // the move's target is.
        let move_buffs = pk[a].mv(m).buffs;
        let holder = if move_buffs[0] > 0 { a } else { d };
        let current_buffs = pk[holder].stat_buffs;
        pk[holder].apply_stat_buffs(move_buffs);

        let afm = fast_of(&pk[a]);
        let fast_damage = self.damage(pk, a, d, afm);
        let (energy, attacker_energy) = (pk[a].mv(m).energy(), pk[a].energy);
        let (fast_gain, fast_turns) = (pk[a].mv(afm).energy_gain(), pk[a].mv(afm).turns());
        let fast_attacks =
            (f64::from(energy - (attacker_energy - energy).max(0)) / f64::from(fast_gain)).ceil()
                + 1.0;
        let fast_attack_damage = fast_attacks * f64::from(fast_damage);
        let cycle_damage = (fast_attack_damage + 1.0) * f64::from(pk[d].shields);
        if f64::from(post_move_hp) <= cycle_damage {
            use_shield = true;
            shield_weight = 2.0;
        }
        pk[holder].stat_buffs = current_buffs;

        // The fast damage per turn uses the fast damage measured with the temporary stages.
        let fast_dpt = f64::from(fast_damage) / f64::from(fast_turns);
        let hp = f64::from(pk[d].hp);
        let slots = pk[a].charged_moves;
        for cm in slots.iter().flatten() {
            let e = pk[a].mv(cm).energy();
            if pk[a].energy + e >= e {
                let charged_damage = f64::from(self.damage(pk, a, d, cm));
                if charged_damage >= hp / WS_CHARGED_KO_DIVISOR && fast_dpt > WS_FAST_DPT_SHIELD {
                    use_shield = true;
                    shield_weight = 4.0;
                }
                if charged_damage >= hp - cycle_damage {
                    use_shield = true;
                    shield_weight = 4.0;
                }
                if charged_damage >= hp / WS_HALF_DIVISOR && fast_dpt > WS_FAST_DPT_HEAVY {
                    shield_weight = 12.0;
                }
            }
        }

        let mv = pk[a].mv(m);
        let move_damage = f64::from(mv.damage);
        // A defender without HP left takes any damage as more than the ratio.
        if mv.self_attack_debuffing
            && (hp == 0.0 && move_damage > 0.0
                || hp > 0.0 && move_damage / hp > WS_ATTACK_DEBUFF_RATIO)
        {
            use_shield = true;
            shield_weight = 4.0;
        }
        // A Pokemon that always baits makes the opponent shield (simulated battles only).
        if pk[a].bait_shields == 2 {
            use_shield = true;
        }
        if pk[d].is_aegislash_shield() && move_damage * WS_AEGIS_DAMAGE_FACTOR < hp {
            use_shield = false;
        }
        if pk[d].is_cramorant_gulp() && move_damage * WS_GULP_DAMAGE_FACTOR < hp {
            use_shield = false;
        }
        if pk[d].is_minior_meteor() && move_damage * WS_MINIOR_DAMAGE_FACTOR < hp {
            use_shield = false;
        }
        let cramorant = pk[a].is_cramorant();
        if cramorant && mv.damage != 0 && hp > 0.0 && move_damage / hp < WS_CRAMORANT_SMALL_RATIO {
            use_shield = false;
        }
        // Cramorant's Dive is not shielded when it would knock out anyway.
        if cramorant && mv.id() == "DIVE" && mv.damage > pk[d].hp {
            use_shield = false;
        }
        ShieldDecision {
            value: use_shield,
            shield_weight,
            no_shield_weight,
        }
    }
}
