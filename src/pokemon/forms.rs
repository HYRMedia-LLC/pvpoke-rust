//! Form stats and form changes.

use std::borrow::Cow;

use super::stats::{cp_formula, cp_value};
use super::{
    Arena, CPMS, Error, MoveSlot, NUM_CPMS, Pokemon, cpm_by_level, cpm_index, refresh_special,
    replace_move, stats_changed,
};
use crate::damage::effectiveness_table;
use crate::gamemaster::{self, PokemonData, Rules, Trigger};

/// The top of the level steps of a battle form.
const FORM_STEP_TOP_LEVEL: f64 = 80.0;

/// The stats of another form. A battle form of `Rules::PvPRank` keeps the level of the Pokemon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FormStats {
    pub atk: f64,
    pub def: f64,
    pub hp: i32,
    pub level: f64,
}

impl<'gm> Pokemon<'gm> {
    /// The stats this Pokemon has in another form of its species, by the rules of the gamemaster. `None` for an
    /// unknown form, or when no level of the form fits the CP limit of the arena.
    pub fn form_stats(&self, form_id: &str, arena: &Arena) -> Option<FormStats> {
        let form = form_data(self, form_id)?.base_stats;
        match self.gm.rules {
            Rules::PvPoke => pvpoke_form_stats(self, form_id, form, arena),
            Rules::PvPRank => pvprank_form_stats(self, form_id, form, arena),
        }
    }

    /// `ChangeForm`: switches the Pokemon to another form in battle. It takes the form's name, types (and type
    /// effectiveness), form change (when the form has one), and, when the base stats differ, the attack and
    /// defense of `form_stats` (HP, level, CPM and CP do not change). The form's native stat stages replace
    /// `native_stat_buffs` and are added to the stat stages. Morpeko and Aegislash then swap moves with
    /// `replace_move`, and the call ends with `reset_moves`.
    pub fn change_form(&mut self, id: &str, arena: &Arena) -> Result<(), Error> {
        let form = form_data(self, id).ok_or(Error::UnknownForm)?;

        stats_changed(self);
        self.species_name = Cow::Borrowed(&form.species_name);
        self.active_form_id = &form.species_id;
        refresh_special(self);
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
        stats_changed(self);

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
            replace_move(self, slot, old, new, arena)?;
        }

        self.reset_moves(arena);
        Ok(())
    }
}

/// The gamemaster entry of a form id: the forms of the Pokemon first, then the gamemaster index.
fn form_data<'gm>(p: &Pokemon<'gm>, id: &str) -> Option<&'gm PokemonData> {
    match p.forms.iter().find(|d| d.species_id == id) {
        Some(d) => Some(*d),
        None => p.gm.pokemon_by_id(id),
    }
}

/// The attack of the Blade Form, which Aegislash in Shield Form uses for charged moves (its own attack when
/// the Blade Form has no stats at this CP).
pub(super) fn blade_attack(p: &Pokemon, arena: &Arena) -> f64 {
    match p.form_stats("aegislash_blade", arena) {
        Some(fs) => fs.atk,
        None => p.effective_stat(0, false),
    }
}

/// The form in which a new simulated battle starts: the alternative form when the original form has a
/// "battle_start" form change, else the original form.
pub fn battle_start_form_id<'gm>(p: &Pokemon<'gm>) -> &'gm str {
    let original = form_data(p, p.original_form_id);
    match original.and_then(|d| d.form_change.as_ref()) {
        Some(fc) if fc.trigger == Trigger::BattleStart => fc
            .alternative_form_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or(p.original_form_id),
        _ => p.original_form_id,
    }
}

/// The form stats of PvPoke: a level remap for each form and league, then `fitted_stats`.
fn pvpoke_form_stats(
    p: &Pokemon,
    form_id: &str,
    form: gamemaster::Stats,
    arena: &Arena,
) -> Option<FormStats> {
    let mut level = p.level;
    if p.species_id != form_id {
        level = form_level(form_id, p.level, arena.cp);
    }
    cpm_index(p.cpm)?;
    let step = if p.active_form_id == "minior_core" {
        0.5
    } else {
        1.0
    };
    fitted_stats(p, form, level.min(55.0), step, arena.cp)
}

/// The form stats of PvPRank. Meteor Form of Minior (Core) and Blade Form of Aegislash (Shield) use the battle form
/// step, as in Pokemon GO. Other changes between Minior's forms keep the CP multiplier.
fn pvprank_form_stats(
    p: &Pokemon,
    form_id: &str,
    form: gamemaster::Stats,
    arena: &Arena,
) -> Option<FormStats> {
    if scaled_battle_form(&p.species_id) == Some(form_id) {
        let own = form_data(p, &p.species_id)?.base_stats;
        return Some(stats_at_cpm(p, form, scaled_form_cpm(p, own, form, arena)));
    }
    let minior = |id: &str| id == "minior_core" || id == "minior_meteor";
    if minior(&p.species_id) && minior(form_id) {
        return Some(stats_at_cpm(p, form, p.cpm));
    }
    let mut level = p.level;
    if p.species_id != form_id && form_id == "aegislash_shield" {
        level = form_level(form_id, p.level, arena.cp);
    } else {
        cpm_index(p.cpm)?;
    }
    fitted_stats(p, form, level, 1.0, arena.cp)
}

/// The stats of a form at the highest level, from `level` down in steps, whose CP is at most `cp`.
fn fitted_stats(
    p: &Pokemon,
    form: gamemaster::Stats,
    mut level: f64,
    step: f64,
    cp: i32,
) -> Option<FormStats> {
    loop {
        let cpm = cpm_by_level(level)?;
        if cp_formula(form.atk, form.def, form.hp, p.ivs, cpm) <= cp {
            return Some(FormStats {
                atk: cpm * (form.atk + f64::from(p.ivs.atk)),
                def: cpm * (form.def + f64::from(p.ivs.def)),
                hp: ((cpm * (form.hp + f64::from(p.ivs.hp))).floor() as i32).max(10),
                level,
            });
        }
        level -= step;
    }
}

/// The battle form of a species whose form scales its stats by `battle_form_step`.
pub fn scaled_battle_form(species_id: &str) -> Option<&'static str> {
    match species_id {
        "minior_core" => Some("minior_meteor"),
        "aegislash_shield" => Some("aegislash_blade"),
        _ => None,
    }
}

/// The level step of a battle form: 1 + floor(2 * (form_max - 1) * level / own_max) / 2. `own_max` and `form_max`
/// are the highest levels of the two forms in the league.
pub fn battle_form_step(level: f64, own_max: f64, form_max: f64) -> f64 {
    1.0 + (2.0 * (form_max - 1.0) * level / own_max).floor() / 2.0
}

/// The attack and defense of a form at a CP multiplier. HP uses the multiplier of the Pokemon, and the level stays.
fn stats_at_cpm(p: &Pokemon, form: gamemaster::Stats, cpm: f64) -> FormStats {
    FormStats {
        atk: cpm * (form.atk + f64::from(p.ivs.atk)),
        def: cpm * (form.def + f64::from(p.ivs.def)),
        hp: ((p.cpm * (form.hp + f64::from(p.ivs.hp))).floor() as i32).max(10),
        level: p.level,
    }
}

/// The CP multiplier of the step of a battle form. Steps above level 55 repeat the level 55 multiplier.
fn scaled_form_cpm(
    p: &Pokemon,
    own: gamemaster::Stats,
    form: gamemaster::Stats,
    arena: &Arena,
) -> f64 {
    let step = battle_form_step(
        p.level,
        max_form_level(p, own, arena),
        max_form_level(p, form, arena),
    );
    CPMS[(((step - 1.0) * 2.0) as usize).min(NUM_CPMS - 1)]
}

/// The highest level step whose CP before the floor is at most the CP limit of the arena. The CP stops rising at
/// the end of the CPM table.
fn max_form_level(p: &Pokemon, b: gamemaster::Stats, arena: &Arena) -> f64 {
    let limit = f64::from(arena.cp);
    let cp = |cpm: f64| cp_value(b.atk, b.def, b.hp, p.ivs, cpm);
    if cp(CPMS[NUM_CPMS - 1]) <= limit {
        return FORM_STEP_TOP_LEVEL;
    }
    let over = CPMS.partition_point(|&c| cp(c) <= limit);
    over.saturating_sub(1) as f64 / 2.0 + 1.0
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
