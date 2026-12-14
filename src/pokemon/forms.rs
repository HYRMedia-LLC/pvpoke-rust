//! Form stats and form changes.

use std::borrow::Cow;

use super::stats::cp_formula;
use super::{Arena, Error, MoveSlot, Pokemon, cpm_by_level, cpm_index};
use crate::damage::effectiveness_table;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormStats {
    pub atk: f64,
    pub def: f64,
    pub hp: i32,
    pub level: f64,
}

impl<'gm> Pokemon<'gm> {
    pub fn form_stats(&self, form_id: &str, arena: &Arena) -> Option<FormStats> {
        let new_form = self.form_data(form_id)?;
        let battle_cp = arena.cp;
        let mut new_level = self.level;
        if self.species_id != form_id {
            new_level = form_level(form_id, self.level, battle_cp);
        }
        cpm_index(self.cpm)?;
        new_level = new_level.min(55.0);
        let step = if self.active_form_id == "minior_core" {
            0.5
        } else {
            1.0
        };
        // Lower the level until the form's CP fits under the cap.
        let b = new_form.base_stats;
        loop {
            let cpm = cpm_by_level(new_level)?;
            if cp_formula(b.atk, b.def, b.hp, self.ivs, cpm) <= battle_cp {
                return Some(FormStats {
                    atk: cpm * (b.atk + f64::from(self.ivs.atk)),
                    def: cpm * (b.def + f64::from(self.ivs.def)),
                    hp: ((cpm * (b.hp + f64::from(self.ivs.hp))).floor() as i32).max(10),
                    level: new_level,
                });
            }
            new_level -= step;
        }
    }

    /// The attack of the Blade Form, which Aegislash in Shield Form uses for charged moves (its own attack when
    /// the Blade Form has no stats at this CP).
    pub(crate) fn blade_attack(&self, arena: &Arena) -> f64 {
        match self.form_stats("aegislash_blade", arena) {
            Some(fs) => fs.atk,
            None => self.effective_stat(0, false),
        }
    }

    /// `ChangeForm`: switches the Pokemon to another form in battle. It takes the form's name, types (and type
    /// effectiveness), form change (when the form has one), and, when the base stats differ, the attack and
    /// defense of `form_stats` (HP, level, CPM and CP do not change). The form's native stat stages replace
    /// `native_stat_buffs` and are added to the stat stages. Morpeko and Aegislash then swap moves with
    /// `replace_move`, and the call ends with `reset_moves`.
    pub fn change_form(&mut self, id: &str, arena: &Arena) -> Result<(), Error> {
        let form = self.form_data(id).ok_or(Error::UnknownForm)?;

        self.species_name = Cow::Borrowed(&form.species_name);
        self.active_form_id = &form.species_id;
        self.refresh_special();
        self.types = form.types;
        self.type_eff = effectiveness_table(self.types);

        // A form with no form change keeps the one already set (Hangry keeps the one of Full Belly).
        if let Some(fc) = &form.form_change {
            self.form_change = Some(fc);
        }

        // Adjust the stats if the new form has other base stats.
        if self.base_stats != form.base_stats {
            let new_stats = self.form_stats(id, arena);
            self.base_stats = form.base_stats;
            let s = new_stats.ok_or(Error::NoFormStats)?;
            self.stats.atk = s.atk;
            self.stats.def = s.def;
        }

        // The form's stat buffs or debuffs.
        self.native_stat_buffs = form.native_stat_buffs;
        self.apply_stat_buffs(self.native_stat_buffs);

        // Form specific moves.
        let (slot, swaps): (MoveSlot, &[(&str, &str)]) = match id {
            "morpeko_full_belly" => (
                MoveSlot::Charged,
                &[("AURA_WHEEL_DARK", "AURA_WHEEL_ELECTRIC")],
            ),
            "morpeko_hangry" => (
                MoveSlot::Charged,
                &[("AURA_WHEEL_ELECTRIC", "AURA_WHEEL_DARK")],
            ),
            "aegislash_blade" => (
                MoveSlot::Fast,
                &[
                    ("AEGISLASH_CHARGE_AIR_SLASH", "AIR_SLASH"),
                    ("AEGISLASH_CHARGE_PSYCHO_CUT", "PSYCHO_CUT"),
                ],
            ),
            "aegislash_shield" => (
                MoveSlot::Fast,
                &[
                    ("AIR_SLASH", "AEGISLASH_CHARGE_AIR_SLASH"),
                    ("PSYCHO_CUT", "AEGISLASH_CHARGE_PSYCHO_CUT"),
                ],
            ),
            _ => (MoveSlot::Fast, &[]),
        };
        for (old, new) in swaps {
            self.replace_move(slot, old, new, arena)?;
        }

        self.reset_moves(arena);
        Ok(())
    }
}

/// Level remaps in PvPoke's Pokemon.js, getFormStats.
fn form_level(form: &str, level: f64, cp: i32) -> f64 {
    match (form, cp) {
        ("aegislash_blade", 1500) => (level * 0.5).ceil() + 1.0,
        ("aegislash_blade", 2500) => (level * 0.75).ceil(),
        ("aegislash_shield", 1500) => level / 0.5 + 2.0,
        ("aegislash_shield", 2500) => (level / 0.75).round(),
        ("minior_meteor", 1500) => ((47.0 * level / 25.0 + 1.0) * 2.0).floor() / 2.0,
        ("minior_meteor", 2500) => ((73.0 * level / 50.0 + 26.0 / 25.0) * 2.0).floor() / 2.0,
        ("minior_core", 1500) => ((level - 1.0) * 25.0 / 47.0 * 2.0).round() / 2.0,
        ("minior_core", 2500) => ((level - 26.0 / 25.0) * 50.0 / 73.0 * 2.0).round() / 2.0,
        _ => level,
    }
}
