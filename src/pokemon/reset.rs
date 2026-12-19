//! The reset before a battle and `ResetMoves`.

use super::moves::higher_buff_chance;
use super::{Arena, BuffTarget, Error, Pokemon};
use crate::gamemaster::Trigger;

impl<'gm> Pokemon<'gm> {
    /// The ranker must play these matchups in order. A form change can
    /// replace moves. The Aegislash and Zap Cannon rules below can also
    /// change move properties that survive the next reset.
    pub(crate) fn reset_changes_form_or_moves(&self) -> bool {
        let has = |id| {
            self.charged_moves
                .iter()
                .flatten()
                .any(|m| self.mv(m).id() == id)
        };
        self.form_change.is_some()
            || self.is_aegislash_shield()
            || (has("FOCUS_BLAST") && has("ZAP_CANNON"))
    }

    /// `Reset`: the battle state from the start values before a battle (or a switch): HP, energy, cooldown,
    /// shields and stat stages come from their start values, the damage window and faint source are cleared. A
    /// Pokemon with a form change goes back to its start form, unless this is a switch and the form keeps its
    /// state on a switch (Mimikyu). Then the native stat stages are added and the moves are reset. The error is
    /// `change_form`'s; the fields set before it stay.
    pub fn reset(&mut self, is_switch: bool, arena: &Arena) -> Result<(), Error> {
        self.reset_inner(is_switch, true, arena)
    }

    /// `ResetForBattle`: `reset(false)` for the start of a battle, which re-initializes only the moves that a
    /// battle reads (the selected moves, the extra pool and the form moves), not the pool moves that are not
    /// selected.
    pub fn reset_for_battle(&mut self, arena: &Arena) -> Result<(), Error> {
        self.reset_inner(false, false, arena)
    }

    fn reset_inner(&mut self, is_switch: bool, pools: bool, arena: &Arena) -> Result<(), Error> {
        self.hp = self.start_hp;
        self.energy = self.start_energy;
        self.cooldown = self.start_cooldown;
        self.damage_window = 0;
        self.shields = self.starting_shields;
        self.stat_buffs = self.start_stat_buffs;
        self.faint_source = None;

        if self
            .form_change
            .is_some_and(|fc| fc.reset_on_switch || !is_switch)
        {
            self.change_form(self.start_form_id.unwrap_or(""), arena)?;
        }

        self.apply_stat_buffs(self.native_stat_buffs);
        self.reset_moves_inner(pools, arena);
        Ok(())
    }

    /// `FullReset`: no start values (full HP, no energy, no cooldown, no start or native stat stages, the
    /// original form), then `reset`. The starting shields do not change.
    pub fn full_reset(&mut self, arena: &Arena) -> Result<(), Error> {
        self.start_hp = self.stats.hp;
        self.start_energy = 0;
        self.start_cooldown = 0;
        self.start_stat_buffs = [0, 0];
        self.native_stat_buffs = [0, 0];
        self.start_form_id = Some(self.original_form_id);
        self.reset(false, arena)
    }

    /// The form in which a new simulated battle starts: the alternative form when the original form has a
    /// "battle_start" form change, else the original form.
    pub fn battle_start_form_id(&self) -> &'gm str {
        let original = self.form_data(self.original_form_id);
        match original.and_then(|d| d.form_change.as_ref()) {
            Some(fc) if fc.trigger == Trigger::BattleStart => fc
                .alternative_form_id
                .as_deref()
                .filter(|id| !id.is_empty())
                .unwrap_or(self.original_form_id),
            _ => self.original_form_id,
        }
    }

    /// `ResetMoves`: every pool move against the arena's opponent, the active charged moves in their order of
    /// use, and the fastest and best charged moves. A series of preference rules orders the active moves (the
    /// first one is the bait move); the Zap Cannon and Aegislash shield rules change the moves for good.
    pub fn reset_moves(&mut self, arena: &Arena) {
        self.reset_moves_inner(true, arena);
    }

    /// `reset_moves`; without pools it re-initializes only the selected moves of the fast and charged pools.
    fn reset_moves_inner(&mut self, pools: bool, arena: &Arena) {
        let inputs = self
            .opponent_defender(arena)
            .map(|d| self.damage_inputs(d, arena));
        let inputs = inputs.as_ref();
        if pools {
            for i in 0..self.fast_move_pool.len() {
                self.initialize_move_with(self.fast_move_pool[i], inputs);
            }
            for i in 0..self.charged_move_pool.len() {
                self.initialize_move_with(self.charged_move_pool[i], inputs);
            }
        } else {
            if let Some(m) = self.fast_move {
                self.initialize_move_with(m, inputs);
            }
            let slots = self.charged_moves;
            for m in slots.iter().flatten() {
                self.initialize_move_with(m, inputs);
            }
        }
        for i in 0..self.extra_charged_move_pool.len() {
            self.initialize_move_with(self.extra_charged_move_pool[i], inputs);
        }
        for i in 0..self.form_moves.len() {
            self.initialize_move_with(self.form_moves[i], inputs);
        }

        self.active_charged_moves.clear();
        if self.charged_moves.count() == 0 {
            self.best_charged_move = None; // the fastest charged move is kept
            return;
        }

        let slots = self.charged_moves;
        for id in slots.iter().flatten() {
            // Each chance buff move has an incrementing buff apply meter that applies the chance buffs once it
            // crosses each whole number.
            let m = self.mv_mut(id);
            if let Some(c) = m.buff_apply_chance
                && m.has_buffs()
                && c < 1.0
            {
                m.uses_buff_meter = true;
                // A move with a 50% chance applies on the second activation.
                m.buff_apply_meter = if c == 0.5 { 0.0 } else { c };
            }
            self.active_charged_moves.push(id);
        }

        // A stable sort by energy.
        let mut a = self.active_charged_moves;
        let energy = |p: &Self, a: &super::ActiveMoves, i: usize| p.mv(a.get(i)).energy();
        for i in 1..a.len() {
            let mut j = i;
            while j > 0 && energy(self, &a, j) < energy(self, &a, j - 1) {
                a.swap(j, j - 1);
                j -= 1;
            }
        }
        self.fastest_charged_move = Some(a.get(0));

        for i in 1..a.len() {
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));

            // The same energy and one has a buff effect: prefer the buffing move, or the move that does more
            // damage.
            if mi.energy() == m0.energy()
                && !mi.self_debuffing
                && (mi.has_buffs() || mi.damage > m0.damage)
            {
                a.rotate();
            }

            // The same energy and one has a more certain buff effect: prefer it.
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));
            if mi.energy() == m0.energy()
                && m0.has_buffs()
                && mi.has_buffs()
                && !mi.self_debuffing
                && higher_buff_chance(mi, m0)
            {
                a.rotate();
            }

            // The Zap Cannon Registeel rule: treat Focus Blast like a self-debuffing move, so Zap Cannon is
            // preferred while the opponent has shields.
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));
            if m0.id() == "FOCUS_BLAST" && mi.id() == "ZAP_CANNON" {
                let closer = mi.dpe - m0.dpe > -0.3;
                let first = self.mv_mut(a.get(0));
                if closer {
                    first.mark_self_debuffing(BuffTarget::User);
                } else {
                    first.buffs = [0, 0];
                    first.buff_target = None;
                    first.self_debuffing = false;
                }
            }

            // Aegislash builds energy in Shield Form.
            if self.is_aegislash_shield() {
                for k in 0..a.len() {
                    self.mv_mut(a.get(k))
                        .mark_self_debuffing(BuffTarget::Marked);
                }
            }

            // Similar energy and DPE and one has a buff effect: prefer the buffing move.
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));
            if mi.energy() - m0.energy() <= 10
                && !mi.self_debuffing
                && mi.self_buffing
                && m0.dpe - mi.dpe < 0.3
            {
                a.rotate();
            }

            // The cheaper move is self-debuffing and the other is a close non-debuffing move: prefer the
            // non-debuffing move.
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));
            if mi.energy() - m0.energy() <= 10 && m0.self_attack_debuffing && !mi.self_debuffing {
                a.rotate();
            }

            // The same, if the self-debuffing move cannot be stacked.
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));
            if mi.energy() - m0.energy() <= 10
                && m0.self_debuffing
                && m0.energy() > 50
                && !mi.self_debuffing
            {
                a.rotate();
            }

            // The second move is a close energy, self-buffing move: prefer it as the bait move.
            let (mi, m0) = (self.mv(a.get(i)), self.mv(a.get(0)));
            if mi.energy() - m0.energy() <= 5 && mi.self_buffing {
                a.rotate();
            }
        }
        self.active_charged_moves = a;

        let dpe_of = |p: &mut Self, id| {
            let m = p.mv_mut(id);
            m.dpe = f64::from(m.damage) / f64::from(m.energy());
        };
        let mut best = a.get(0);
        dpe_of(self, best);
        for i in 0..a.len() {
            let id = a.get(i);
            dpe_of(self, id);
            let (m, b) = (self.mv(id), self.mv(best));

            // Use moves that have higher DPE.
            if ((m.dpe - b.dpe > 0.03 && m.id() != "SUPER_POWER") || m.dpe - b.dpe > 0.3)
                && (!b.self_buffing || m.dpe - b.dpe > 0.3)
            {
                best = id;
            }

            // When DPE is close, favor moves with guaranteed buff effects.
            let (m, b) = (self.mv(id), self.mv(best));
            if (m.dpe - b.dpe).abs() < 0.03
                && b.has_buffs()
                && m.has_buffs()
                && higher_buff_chance(m, b)
                && !m.self_debuffing
            {
                best = id;
            }

            // Favor Obstruct over close energy moves.
            if m.id() == "OBSTRUCT" {
                best = id;
            }
        }
        self.best_charged_move = Some(best);

        // Favor Obstruct over close energy moves.
        let (first, b) = (self.mv(a.get(0)), self.mv(best));
        if first.id() == "OBSTRUCT" && first.energy() - b.energy() <= 5 && first.dpe / b.dpe > 0.2 {
            self.best_charged_move = Some(a.get(0));
        }
    }
}
