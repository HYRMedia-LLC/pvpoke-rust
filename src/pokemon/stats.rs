//! Stats, CP, stat stages, the setters and `Initialize`.

use super::shadow::set_shadow;
use super::{Arena, CPMS, Error, Ivs, NUM_CPMS, Pokemon, ShadowType, stats_changed};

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

impl Pokemon<'_> {
    /// The CP for a CP multiplier and IVs.
    pub fn calculate_cp(&self, cpm: f64, ivs: Ivs) -> i32 {
        let b = self.base_stats;
        cp_formula(b.atk, b.def, b.hp, ivs, cpm)
    }

    /// The attack (index 0) or defense (index 1) with the stage multiplier and the shadow multiplier. The
    /// shadow multiplier scales the stage multiplier first: stat * (stage_mult * shadow_mult).
    pub fn effective_stat(&self, index: usize, use_start: bool) -> f64 {
        let stage = if use_start {
            self.start_stat_buffs[index]
        } else {
            self.stat_buffs[index]
        };
        let mut multiplier = stat_buff_multiplier(self.gm.settings.buff_divisor, stage);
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
        initialize_with(self, defaults, true, arena)
    }

    /// `InitializeAtCP`: PvPoke's initialize(cp) with the battle's CP (Battle.setNewPokemon, setCP, setLevelCap
    /// and GameMaster.generateFilteredPokemonList): `initialize(true)`, but Mega level 4 gets the level cap 52
    /// only below CP 10000 (PvPoke fork a977965d).
    pub fn initialize_at_cp(&mut self, arena: &Arena) -> Result<(), Error> {
        initialize_with(self, true, arena.cp < 10000, arena)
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
}

/// The multiplier of an attack or defense stage: (d+s)/d for a positive stage s, else d/(d-s), with the divisor d
/// of the gamemaster settings.
fn stat_buff_multiplier(divisor: f64, stage: i32) -> f64 {
    let stage = f64::from(stage);
    if stage > 0.0 {
        (divisor + stage) / divisor
    } else {
        divisor / (divisor - stage)
    }
}

/// `initialize`; `mega_level_cap` gives Mega level 4 the level cap 52.
fn initialize_with(
    p: &mut Pokemon,
    defaults: bool,
    mega_level_cap: bool,
    arena: &Arena,
) -> Result<(), Error> {
    p.cp = p.calculate_cp(p.cpm, p.ivs);

    if arena.level_cap <= p.base_level_cap && p.level_cap - arena.level_cap > 1.0 {
        p.level_cap = arena.level_cap;
    }
    if p.mega_level == 4 && mega_level_cap {
        p.base_level_cap = 52.0;
        p.level_cap = 52.0;
    }

    let max_cp = arena.cp;
    let is_default = p.level == 40.0 && p.ivs == Ivs::default() && !p.auto_level;
    if (defaults && !p.is_custom) || (p.cp > max_cp && is_default) {
        if max_cp == 10000 {
            p.ivs = Ivs {
                atk: 15,
                def: 15,
                hp: 15,
            };
            p.set_level(p.level_cap);
        } else {
            let key = format!("cp{max_cp}");
            let mut combination = p.data.default_ivs.get(&key);
            if p.level_cap == 40.0
                && let Some(c40) = p.data.default_ivs.get(&format!("{key}l40"))
            {
                combination = Some(c40);
            }
            match combination {
                Some(c) => {
                    p.ivs = Ivs {
                        atk: c.atk,
                        def: c.def,
                        hp: c.hp,
                    };
                    p.set_level(p.level_cap.min(c.level));
                }
                None => {
                    p.ivs = Ivs {
                        atk: 15,
                        def: 15,
                        hp: 15,
                    };
                    p.set_level(1.0);
                }
            }
        }
    }

    set_stats_from_cpm(p);

    // Shedinja always has 10 HP.
    if p.dex == 292 {
        p.stats.hp = 10;
        stats_changed(p);
    }

    p.hp = p.stats.hp;
    p.start_hp = p.hp;
    p.cp = p.calculate_cp(p.cpm, p.ivs).max(10);

    if p.data.has_tag("shadow") {
        set_shadow(p, arena)?;
    }

    // Select default moves if none are selected.
    if p.fast_move.is_none() {
        p.fast_move = Some(p.fast_move_pool[0]);
        let n = p.charged_move_pool.len().min(2);
        p.charged_moves = super::ChargedSlots::of(&p.charged_move_pool[..n]);
    }
    p.reset_moves(arena);
    Ok(())
}

/// The stats from the CP multiplier, the base stats and the IVs (at least 10 HP). The shadow multipliers
/// are not applied here (`effective_stat` applies them).
pub(super) fn set_stats_from_cpm(p: &mut Pokemon) {
    stats_changed(p);
    let b = p.base_stats;
    p.stats.atk = p.cpm * (b.atk + f64::from(p.ivs.atk));
    p.stats.def = p.cpm * (b.def + f64::from(p.ivs.def));
    p.stats.hp = ((p.cpm * (b.hp + f64::from(p.ivs.hp))).floor() as i32).max(10);
}
