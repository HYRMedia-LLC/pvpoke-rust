//! `New`: a Pokemon of a species, with its move pools and the forms it can change to.

use std::borrow::Cow;

use super::{
    ActiveMoves, Arena, ChargedSlots, Error, Ivs, Move, MoveId, Pokemon, ShadowType, Stats,
};
use crate::damage::effectiveness_table;
use crate::gamemaster::{GameMaster, PokemonData};

/// The CP multiplier of level 50 (`CPMS[98]`).
const LEVEL_50_CPM: f64 = 0.840300023555755;

impl<'gm> Pokemon<'gm> {
    /// `New`: the Pokemon of a species id (a "_xl" in it is ignored) at battle slot `index`: a copy of the
    /// gamemaster entry, the three move pools with RETURN and FRUSTRATION where the tags ask for them, every pool
    /// sorted by move id. It has no selected moves, stats or level until `initialize` runs. It reads the CP and
    /// the level cap of the arena.
    pub fn new(
        gm: &'gm GameMaster,
        species_id: &str,
        index: usize,
        arena: &Arena,
    ) -> Result<Pokemon<'gm>, Error> {
        let id = species_id.replacen("_xl", "", 1);
        let data = gm
            .pokemon_by_id(&id)
            .ok_or_else(|| Error::UnknownSpecies(id.clone()))?;
        let types = data.types;
        let mut p = Pokemon {
            gm,
            data,
            forms: forms_of(gm, data),
            canonical_id: id.replacen("_xs", "", 1),
            species_id: id,
            alias_id: non_empty(&data.alias_id).unwrap_or(&data.species_id),
            active_form_id: &data.species_id,
            original_form_id: non_empty(&data.original_form_id).unwrap_or(&data.species_id),
            // May differ for specific sims or training matchup evaluations.
            start_form_id: non_empty(&data.original_form_id),
            species_name: Cow::Borrowed(&data.species_name),
            dex: data.dex,
            base_stats: data.base_stats,
            stats: Stats::default(),
            ivs: Ivs::default(),
            types,
            type_eff: effectiveness_table(types),
            level: 50.0,
            level_cap: arena.level_cap,
            base_level_cap: 50.0,
            base_level_floor: 1.0,
            cpm: LEVEL_50_CPM,
            mega_level: if data.has_tag("supermega") { 4 } else { 3 },
            cp: 0,
            hp: 0,
            start_hp: 0,
            energy: 0,
            start_energy: 0,
            cooldown: 0,
            start_cooldown: 0,
            damage_window: 0,
            shields: 0,
            starting_shields: 0,
            stat_buffs: [0, 0],
            start_stat_buffs: [0, 0],
            native_stat_buffs: [0, 0],
            shadow_type: ShadowType::Normal,
            shadow_atk_mult: 1.0,
            shadow_def_mult: 1.0,
            shadow_eligible: false,
            moves: Vec::new(),
            fast_move_pool: Vec::new(),
            charged_move_pool: Vec::new(),
            extra_charged_move_pool: Vec::new(),
            form_moves: Vec::new(),
            fast_move: None,
            charged_moves: ChargedSlots::default(),
            active_charged_moves: ActiveMoves::default(),
            fastest_charged_move: None,
            best_charged_move: None,
            form_change: data.form_change.as_ref(),
            index,
            priority: 0,
            has_acted: false,
            charged_moves_only: false,
            farm_energy: false,
            optimize_move_timing: true,
            is_custom: false,
            auto_level: false,
            bait_shields: 1,
            faint_source: None,
            turns_to_ko: -1.0,
            shields_used: 0,
            weight_modifier: 1.0,
            overall: 0.0,
            special: 0,
            yawn: gm.new_move("YAWN"),
            scratch_fast: Vec::new(),
            scratch_charged: Vec::new(),
        };

        // Level cap: the battle's, unless the species has its own.
        if let Some(cap) = data.level_cap.filter(|&c| c != 0.0) {
            p.base_level_cap = cap;
            p.level_cap = cap;
        }
        if let Some(floor) = data.level_floor.filter(|&f| f != 0.0) {
            p.base_level_floor = floor;
        }

        // Battle moves. The legacy and elite flags use the data's lists: RETURN and FRUSTRATION are added to the
        // legacy list later (only the extra pool sees them).
        let mut legacy: Vec<&str> = data.legacy_moves.iter().map(String::as_str).collect();
        p.fast_move_pool = p.build_pool(&data.fast_moves, &legacy);
        if p.fast_move_pool.is_empty() {
            // Safeguard for Pokemon with an empty fast move pool.
            let m = p
                .add_template("SPLASH")
                .ok_or(Error::MissingMove("SPLASH"))?;
            p.fast_move_pool.push(m);
        }
        p.charged_move_pool = p.build_pool(&data.charged_moves, &legacy);
        if p.charged_move_pool.is_empty() {
            // Safeguard for Pokemon with an empty charged move pool.
            let m = p
                .add_template("STRUGGLE")
                .ok_or(Error::MissingMove("STRUGGLE"))?;
            p.charged_move_pool.push(m);
        }

        // RETURN and FRUSTRATION for eligible Pokemon.
        if data.has_tag("shadoweligible") {
            p.shadow_eligible = true;
            // RETURN when the species can be caught at level 25 within the league.
            if data.level25_cp.is_some_and(|c| c > 0 && c <= arena.cp) {
                let m = p
                    .add_template("RETURN")
                    .ok_or(Error::MissingMove("RETURN"))?;
                p.charged_move_pool.push(m);
                legacy.push("RETURN");
            }
        }
        if data.has_tag("shadow") {
            p.shadow_eligible = true;
            let m = p
                .add_template("FRUSTRATION")
                .ok_or(Error::MissingMove("FRUSTRATION"))?;
            p.charged_move_pool.push(m);
            legacy.push("FRUSTRATION");
        }

        // Extra charged moves for Mega Evolutions and other qualifying Pokemon.
        if !data.extra_charged_moves.is_empty() {
            p.extra_charged_move_pool = p.build_pool(&data.extra_charged_moves, &legacy);
        }

        // Keep the other Aura Wheel outside the selectable pool. Form changes reuse it without allocating.
        let wheel = match p.species_id.as_str() {
            "morpeko_full_belly" => Some("AURA_WHEEL_DARK"),
            "morpeko_hangry" => Some("AURA_WHEEL_ELECTRIC"),
            _ => None,
        };
        if let Some(m) = wheel.and_then(|w| p.add_template(w)) {
            p.form_moves.push(m);
        }
        // The same for the fast moves of the other Aegislash form (change_form swaps them), when the fast pool
        // does not have them.
        if matches!(
            p.species_id.as_str(),
            "aegislash_shield" | "aegislash_blade"
        ) {
            for fast in [
                "AIR_SLASH",
                "PSYCHO_CUT",
                "AEGISLASH_CHARGE_AIR_SLASH",
                "AEGISLASH_CHARGE_PSYCHO_CUT",
            ] {
                if p.find_in(&p.fast_move_pool, fast).is_some() {
                    continue;
                }
                if let Some(m) = p.add_template(fast) {
                    p.form_moves.push(m);
                }
            }
        }

        // Sort the pools by id for a consistent order (stable).
        for pool in [
            &mut p.fast_move_pool,
            &mut p.charged_move_pool,
            &mut p.extra_charged_move_pool,
        ] {
            pool.sort_by(|&a, &b| p.moves[a.index()].id().cmp(p.moves[b.index()].id()));
        }
        p.refresh_special();
        Ok(p)
    }

    /// A new move of a gamemaster id in `moves`; `None` for "none" and an unknown id.
    pub(crate) fn add_template(&mut self, id: &str) -> Option<MoveId> {
        let t = self.gm.new_move(id)?;
        Some(self.push_move(Move::new(t)))
    }

    /// Adds a move to `moves`.
    pub(crate) fn push_move(&mut self, m: Move<'gm>) -> MoveId {
        let id = MoveId(u16::try_from(self.moves.len()).expect("move count"));
        self.moves.push(m);
        id
    }

    /// `buildPool`: a pool of ids in data order, with the legacy and elite flags. Unknown ids are skipped (the
    /// gamemaster decode checks that every pool move exists).
    fn build_pool(&mut self, ids: &[String], legacy: &[&str]) -> Vec<MoveId> {
        let elite = &self.data.elite_moves;
        let mut pool = Vec::with_capacity(ids.len() + 2);
        for id in ids {
            let Some(m) = self.add_template(id) else {
                continue;
            };
            let mv = &mut self.moves[m.index()];
            mv.elite = elite.iter().any(|e| e == mv.id());
            mv.legacy = !mv.elite && legacy.contains(&mv.id());
            pool.push(m);
        }
        pool
    }

    /// The gamemaster entry of a form id: the forms of the Pokemon first, then the gamemaster index.
    pub(crate) fn form_data(&self, id: &str) -> Option<&'gm PokemonData> {
        match self.forms.iter().find(|d| d.species_id == id) {
            Some(d) => Some(*d),
            None => self.gm.pokemon_by_id(id),
        }
    }
}

/// Legacy moves in the game master plus any RETURN and FRUSTRATION added at this CP.
pub fn legacy_moves(data: &PokemonData, cp: i32) -> Vec<&str> {
    let mut list: Vec<&str> = data.legacy_moves.iter().map(String::as_str).collect();
    if data.has_tag("shadoweligible") && data.level25_cp.is_some_and(|c| c > 0 && c <= cp) {
        list.push("RETURN");
    }
    if data.has_tag("shadow") {
        list.push("FRUSTRATION");
    }
    list
}

/// A data id, `None` when absent or empty.
fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().filter(|s| !s.is_empty())
}

/// The entries of the forms that a species can change to: the species, then the original, alternative and
/// default forms of each form found, and for a form change of a variable alternative ("variable", Cramorant)
/// every entry whose original form is a form found.
fn forms_of<'gm>(gm: &'gm GameMaster, data: &'gm PokemonData) -> Vec<&'gm PokemonData> {
    let mut forms = vec![data];
    let mut i = 0;
    while i < forms.len() {
        let f = forms[i];
        let mut ids = vec![f.original_form_id.as_deref()];
        if let Some(fc) = &f.form_change {
            ids.push(fc.alternative_form_id.as_deref());
            ids.push(fc.default_form_id.as_deref());
        }
        for d in ids
            .into_iter()
            .flatten()
            .filter_map(|id| gm.pokemon_by_id(id))
        {
            if !forms.iter().any(|g| g.species_id == d.species_id) {
                forms.push(d);
            }
        }
        if f.form_change.is_some() {
            for d in &gm.pokemon {
                if d.original_form_id.as_deref() == Some(f.species_id.as_str())
                    && !forms.iter().any(|g| g.species_id == d.species_id)
                {
                    forms.push(d);
                }
            }
        }
        i += 1;
    }
    forms
}
