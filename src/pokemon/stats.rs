//! Stats, CP, stat stages, the setters and `Initialize`.

use std::borrow::Cow;

use super::{Arena, CPMS, Error, Ivs, Move, MoveSlot, NUM_CPMS, Pokemon, ShadowType};
use crate::damage::{SHADOW_ATK, SHADOW_DEF, STAB, Type};

/// The CP before the floor: ((atk * sqrt(def)) * sqrt(hp)) * cpm^2 / 10, with the IVs added to the stats.
pub(crate) fn cp_value(atk: f64, def: f64, hp: f64, ivs: Ivs, cpm: f64) -> f64 {
    let a = atk + f64::from(ivs.atk);
    let sd = (def + f64::from(ivs.def)).sqrt();
    let sh = (hp + f64::from(ivs.hp)).sqrt();
    a * sd * sh * (cpm * cpm) / 10.0
}

/// `floor(cp_value)`.
pub(crate) fn cp_formula(atk: f64, def: f64, hp: f64, ivs: Ivs, cpm: f64) -> i32 {
    cp_value(atk, def, hp, ivs, cpm).floor() as i32
}

impl<'gm> Pokemon<'gm> {
    /// The STAB multiplier when the move type is one of the Pokemon's two types, else 1.
    pub fn get_stab(&self, m: &Move) -> f64 {
        if m.move_type() == self.types[0] || m.move_type() == self.types[1] {
            STAB
        } else {
            1.0
        }
    }

    /// The multiplier of an attack of type t against this Pokemon (1 for `Type::None`).
    pub fn type_effectiveness(&self, t: Type) -> f64 {
        t.index().map_or(1.0, |i| self.type_eff[i])
    }

    /// The CP for a CP multiplier and IVs.
    pub fn calculate_cp(&self, cpm: f64, ivs: Ivs) -> i32 {
        let b = self.base_stats;
        cp_formula(b.atk, b.def, b.hp, ivs, cpm)
    }

    /// The CP for the current CP multiplier and IVs.
    pub fn calculate_current_cp(&self) -> i32 {
        self.calculate_cp(self.cpm, self.ivs)
    }

    /// The multiplier of the attack (index 0) or defense (index 1) stage: (d+s)/d for a positive stage s, else
    /// d/(d-s), with the divisor d of the gamemaster settings. `use_start` reads the start stages.
    pub fn stat_buff_multiplier(&self, index: usize, use_start: bool) -> f64 {
        let divisor = self.gm.settings.buff_divisor;
        let stage = f64::from(if use_start {
            self.start_stat_buffs[index]
        } else {
            self.stat_buffs[index]
        });
        if stage > 0.0 {
            (divisor + stage) / divisor
        } else {
            divisor / (divisor - stage)
        }
    }

    /// The attack (index 0) or defense (index 1) with the stage multiplier and the shadow multiplier. The
    /// shadow multiplier scales the stage multiplier first: stat * (stage_mult * shadow_mult).
    pub fn effective_stat(&self, index: usize, use_start: bool) -> f64 {
        let mut multiplier = self.stat_buff_multiplier(index, use_start);
        let shadow = self.shadow_type == ShadowType::Shadow;
        if index == 0 {
            if shadow {
                multiplier *= self.shadow_atk_mult;
            }
            return self.stats.atk * multiplier;
        }
        if shadow {
            multiplier *= self.shadow_def_mult;
        }
        self.stats.def * multiplier
    }

    /// Adds attack and defense stage changes and clamps each stage to the gamemaster's maximum.
    pub fn apply_stat_buffs(&mut self, b: [i32; 2]) {
        let max = self.gm.settings.max_buff_stages;
        for (s, d) in self.stat_buffs.iter_mut().zip(b) {
            *s = (*s + d).max(-max).min(max);
        }
    }

    /// floor(500 * (the opponent's lost HP share) + 500 * (own HP share)), 0 without an opponent.
    pub fn battle_rating(&self, opponent: Option<&Pokemon>) -> i32 {
        let Some(o) = opponent else { return 0 };
        let (opp_max, max_hp) = (f64::from(o.stats.hp), f64::from(self.stats.hp));
        (500.0 * ((opp_max - f64::from(o.hp)) / opp_max) + 500.0 * (f64::from(self.hp) / max_hp))
            .floor() as i32
    }

    /// `Initialize`: the level, IVs, stats, HP and CP, and the default moves when none are selected.
    ///
    /// With defaults, a Pokemon that is not custom gets the league's default IVs and level for the arena's CP:
    /// 15/15/15 at the level cap for CP 10000, else the gamemaster's default IVs of the league (the level-40
    /// set when the level cap is 40), or 15/15/15 at level 1 for a league without default IVs. A Pokemon that
    /// is still at the zero state (level 40, IVs 0) gets them too when it is above the league CP.
    ///
    /// It is PvPoke's initialize with a boolean argument: Mega level 4 gets the level cap 52.
    /// `initialize_at_cp` is initialize with the CP.
    pub fn initialize(&mut self, defaults: bool, arena: &Arena) -> Result<(), Error> {
        self.initialize_with(defaults, true, arena)
    }

    /// `InitializeAtCP`: PvPoke's initialize(cp) with the battle's CP (Battle.setNewPokemon, setCP, setLevelCap
    /// and GameMaster.generateFilteredPokemonList): `initialize(true)`, but Mega level 4 gets the level cap 52
    /// only below CP 10000 (PvPoke fork a977965d).
    pub fn initialize_at_cp(&mut self, arena: &Arena) -> Result<(), Error> {
        self.initialize_with(true, arena.cp < 10000, arena)
    }

    fn initialize_with(
        &mut self,
        defaults: bool,
        mega_level_cap: bool,
        arena: &Arena,
    ) -> Result<(), Error> {
        self.cp = self.calculate_current_cp();

        if arena.level_cap <= self.base_level_cap && self.level_cap - arena.level_cap > 1.0 {
            self.level_cap = arena.level_cap;
        }
        if self.mega_level == 4 && mega_level_cap {
            self.base_level_cap = 52.0;
            self.level_cap = 52.0;
        }

        let max_cp = arena.cp;
        let is_default = self.level == 40.0 && self.ivs == Ivs::default() && !self.auto_level;
        if (defaults && !self.is_custom) || (self.cp > max_cp && is_default) {
            if max_cp == 10000 {
                self.ivs = Ivs {
                    atk: 15,
                    def: 15,
                    hp: 15,
                };
                self.set_level(self.level_cap);
            } else {
                let key = format!("cp{max_cp}");
                let mut combination = self.data.default_ivs.get(&key);
                if self.level_cap == 40.0
                    && let Some(c40) = self.data.default_ivs.get(&format!("{key}l40"))
                {
                    combination = Some(c40);
                }
                match combination {
                    Some(c) => {
                        self.ivs = Ivs {
                            atk: c.atk,
                            def: c.def,
                            hp: c.hp,
                        };
                        self.set_level(self.level_cap.min(c.level));
                    }
                    None => {
                        self.ivs = Ivs {
                            atk: 15,
                            def: 15,
                            hp: 15,
                        };
                        self.set_level(1.0);
                    }
                }
            }
        }

        self.set_stats_from_cpm();

        // Shedinja always has 10 HP.
        if self.dex == 292 {
            self.stats.hp = 10;
        }

        self.hp = self.stats.hp;
        self.start_hp = self.hp;
        self.cp = self.calculate_current_cp().max(10);

        if self.has_tag("shadow") {
            self.set_shadow(arena)?;
        }

        // Select default moves if none are selected.
        if self.fast_move.is_none() {
            self.fast_move = Some(self.fast_move_pool[0]);
            let n = self.charged_move_pool.len().min(2);
            self.charged_moves = super::ChargedSlots::of(&self.charged_move_pool[..n]);
        }
        self.reset_moves(arena);
        Ok(())
    }

    /// The stats from the CP multiplier, the base stats and the IVs (at least 10 HP). The shadow multipliers
    /// are not applied here (`effective_stat` applies them).
    pub(super) fn set_stats_from_cpm(&mut self) {
        let b = self.base_stats;
        self.stats.atk = self.cpm * (b.atk + f64::from(self.ivs.atk));
        self.stats.def = self.cpm * (b.def + f64::from(self.ivs.def));
        self.stats.hp = ((self.cpm * (b.hp + f64::from(self.ivs.hp))).floor() as i32).max(10);
    }

    /// Sets the level and its CP multiplier, and raises the level cap to the level. A level off the
    /// half-level grid uses the grid level below it (clamped to the table). The stats do not change.
    pub fn set_level(&mut self, level: f64) {
        self.level = level;
        let i = ((level - 1.0) * 2.0).floor() as i64;
        self.cpm = CPMS[i.clamp(0, NUM_CPMS as i64 - 1) as usize];
        if level > self.level_cap {
            self.level_cap = level;
        }
    }

    /// Sets the level cap, at most the species' own cap.
    pub fn set_level_cap(&mut self, level_cap: f64) {
        self.level_cap = level_cap.min(self.base_level_cap);
    }

    /// Sets the shield count the Pokemon starts a battle with (the next reset copies it).
    pub fn set_shields(&mut self, n: i32) {
        self.starting_shields = n;
    }

    /// Sets the HP the Pokemon starts a battle with, at most its maximum HP; 0 means full HP.
    pub fn set_start_hp(&mut self, hp: i32) {
        self.start_hp = if hp == 0 {
            self.stats.hp
        } else {
            hp.min(self.stats.hp)
        };
    }

    /// Sets the energy the Pokemon starts a battle with, at most 100.
    pub fn set_start_energy(&mut self, energy: i32) {
        self.start_energy = energy.min(100);
    }

    /// `SetShadowType`: shadow as `set_shadow`; normal and purified reset the multipliers and, when the name
    /// contains " (Shadow)", strip it and remove FRUSTRATION from the charged pool (`remove_move`). The stats do
    /// not change.
    pub fn set_shadow_type(&mut self, t: ShadowType, arena: &Arena) -> Result<(), Error> {
        if t == ShadowType::Shadow {
            return self.set_shadow(arena);
        }
        self.shadow_type = t;
        self.shadow_atk_mult = 1.0;
        self.shadow_def_mult = 1.0;
        if self.species_name.contains(" (Shadow)") {
            self.species_name = Cow::Owned(self.species_name.replacen(" (Shadow)", "", 1));
            self.refresh_special();
            self.remove_move("FRUSTRATION");
        }
        Ok(())
    }

    /// `RemoveMove`: the first move with this id leaves the charged pool; whether one did. A selected move stays
    /// selected until the caller selects a replacement.
    pub fn remove_move(&mut self, id: &str) -> bool {
        match self
            .charged_move_pool
            .iter()
            .position(|&m| self.mv(m).id() == id)
        {
            Some(i) => {
                self.charged_move_pool.remove(i);
                true
            }
            None => false,
        }
    }

    /// `SetShadowType(ShadowTypeShadow)`: the shadow multipliers and, unless the species name already contains
    /// "Shadow", " (Shadow)" in the name and FRUSTRATION at the end of the charged pool (not selected). The
    /// stats do not change; `effective_stat` applies the multipliers.
    fn set_shadow(&mut self, arena: &Arena) -> Result<(), Error> {
        self.shadow_type = ShadowType::Shadow;
        self.shadow_atk_mult = SHADOW_ATK;
        self.shadow_def_mult = SHADOW_DEF;
        if !self.species_name.contains("Shadow") {
            self.species_name = Cow::Owned(format!("{} (Shadow)", self.species_name));
            self.refresh_special();
            if !self.knows_move("FRUSTRATION") {
                self.add_new_move("FRUSTRATION", MoveSlot::Charged, false, 0, arena)?;
            }
        }
        Ok(())
    }
}
