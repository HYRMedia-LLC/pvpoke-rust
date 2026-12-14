//! Move damage and derived move statistics.

use super::{Arena, Defender, MoveId, Pokemon};
use crate::damage;

/// The inputs of the damage formula that depend only on the attacker and the defender: one computation serves
/// every move of a reset.
pub(crate) struct DamageInputs {
    attack: f64,
    defender: Defender,
    mega_attacker: bool,
    mega_level: usize,
    /// The attack of the Blade Form for the charged moves of Aegislash in Shield Form.
    blade: Option<f64>,
}

impl DamageInputs {
    /// The damage of move m of the attacker, the bits of `Pokemon::damage_to`.
    fn damage(&self, m: &super::Move) -> i32 {
        if m.percent_max_hp {
            return damage::percent_max_hp(m.power(), self.defender.max_hp);
        }
        let eff = self.defender.type_effectiveness(m.move_type());
        let attack = match self.blade {
            Some(blade) if m.charged => blade,
            _ => self.attack,
        };
        let mega = damage::mega_multiplier(m.is_mega_move() && self.mega_attacker, self.mega_level);
        damage::default(
            m.power(),
            m.stab,
            attack,
            self.defender.defense,
            eff,
            1.0,
            mega,
        )
    }
}

impl<'gm> Pokemon<'gm> {
    /// The damage inputs of this Pokemon against a defender.
    pub(crate) fn damage_inputs(&self, defender: Defender, arena: &Arena) -> DamageInputs {
        DamageInputs {
            attack: self.effective_stat(0, false),
            defender,
            mega_attacker: self.is_mega(),
            mega_level: self.mega_level,
            blade: self.is_aegislash_shield().then(|| self.blade_attack(arena)),
        }
    }

    /// `InitializeMove`: the move's STAB, damage and efficiency values against the arena's opponent (without
    /// one the damage is floor(power * stab)): dps and dpe for a charged move, eps and deps for a fast move.
    pub fn initialize_move(&mut self, m: MoveId, arena: &Arena) {
        let inputs = self
            .opponent_defender(arena)
            .map(|d| self.damage_inputs(d, arena));
        self.initialize_move_with(m, inputs.as_ref());
    }

    /// `initialize_move` with the damage inputs computed once by the caller.
    pub(crate) fn initialize_move_with(&mut self, id: MoveId, inputs: Option<&DamageInputs>) {
        let stab = self.get_stab(self.mv(id));
        if stab != self.mv(id).stab {
            self.mv_mut(id).stab = stab;
        }
        let buff_divisor = self.gm.settings.buff_divisor;
        let m = &mut self.moves[id.index()];
        m.damage = match inputs {
            Some(i) => i.damage(m),
            None => (f64::from(m.power()) * m.stab).floor() as i32,
        };

        let damage = f64::from(m.damage);
        m.dps = damage / (f64::from(m.cooldown()) / 500.0); // damage per turn

        if m.energy() > 0 {
            let energy = f64::from(m.energy());
            m.dpe = damage / energy;

            // Value moves that raise the user's attack or lower the opponent's defense.
            if m.has_buffs() {
                use super::BuffTarget::{Opponent, User};
                let buff_effect = match m.buff_target {
                    // About how often the move is used in a battle.
                    Some(User) if m.buffs[0] > 0 => f64::from(m.buffs[0]) * (80.0 / energy),
                    Some(Opponent) if m.buffs[1] < 0 => f64::from(-m.buffs[1]) * (80.0 / energy),
                    _ => 0.0,
                };
                let mut multiplier = 1.0;
                if buff_effect > 0.0 {
                    let chance = m.buff_apply_chance.unwrap_or(0.0);
                    multiplier = (buff_divisor + buff_effect * chance) / buff_divisor;
                }
                m.dpe *= multiplier;
            }
        } else {
            m.eps = f64::from(m.energy_gain()) / (f64::from(m.cooldown()) / 500.0);
            m.deps = m.dps * m.eps;
        }
    }

    /// `DamageTo`: the damage of move m of this Pokemon against the defender. The move
    /// must have been initialized (it reads the STAB). Aegislash in Shield Form uses its Blade Form's attack
    /// for charged moves (which reads the arena's CP); a percent move reads only its power and the defender's
    /// maximum HP.
    pub fn damage_to(&self, m: MoveId, defender: &Defender, arena: &Arena) -> i32 {
        let mv = self.mv(m);
        if mv.percent_max_hp {
            return damage::percent_max_hp(mv.power(), defender.max_hp);
        }
        let eff = defender.type_effectiveness(mv.move_type());
        let mut attack = self.effective_stat(0, false);
        let mega = damage::mega_multiplier(mv.is_mega_move() && self.is_mega(), self.mega_level);
        if self.is_aegislash_shield() && mv.charged {
            attack = self.blade_attack(arena);
        }
        damage::default(
            mv.power(),
            mv.stab,
            attack,
            defender.defense,
            eff,
            1.0,
            mega,
        )
    }
}
