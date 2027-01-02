//! The reset before a battle and `ResetMoves`.

use super::damage::{DamageInputs, initialize_move_with};
use super::moves::higher_buff_chance;
use super::{ActiveMoves, Arena, BuffTarget, DamageTable, Error, Move, MoveId, Pokemon, in_pool};

impl Pokemon<'_> {
    /// `Reset`: the battle state from the start values before a battle (or a switch): HP, energy, cooldown,
    /// shields and stat stages come from their start values, the damage window and faint source are cleared. A
    /// Pokemon with a form change goes back to its start form, unless this is a switch and the form keeps its
    /// state on a switch (Mimikyu). The native stat stages of the form are added one time, and the moves are
    /// reset. The error is `change_form`'s; the fields set before it stay.
    pub fn reset(&mut self, is_switch: bool, arena: &Arena) -> Result<(), Error> {
        reset_state(self, is_switch, true, arena)
    }

    /// `ResetForBattle`: `reset(false)` for the start of a battle. It re-initializes the extra pool and the selected
    /// moves that are in a pool. A battle does not read the other pool moves, so only a form change (`change_form`)
    /// re-initializes them.
    pub fn reset_for_battle(&mut self, arena: &Arena) -> Result<(), Error> {
        reset_state(self, false, false, arena)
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

    /// `ResetMoves`: every pool move against the arena's opponent, the active charged moves in their order of
    /// use, and the fastest and best charged moves. A series of preference rules orders the active moves (the
    /// first one is the bait move); the Zap Cannon and Aegislash shield rules change the moves for good.
    pub fn reset_moves(&mut self, arena: &Arena) {
        reset_move_values(self, true, arena);
    }
}

/// `reset_for_battle` for the next battle of the same pair, when the move order, the DPE, the DPS and the STAB are
/// already valid at `(0, 0)` stages and the table holds the base damage of every selected move. It is false, with p
/// unchanged, when they are not.
pub(crate) fn reset_for_battle_cached(
    p: &mut Pokemon,
    table: &DamageTable,
    slot: usize,
    defender_dmg_ver: u32,
) -> bool {
    if p.form_change.is_some()
        || !p.extra_charged_move_pool.is_empty()
        || !p.form_moves.is_empty()
        || p.start_stat_buffs != [0, 0]
        || p.native_stat_buffs != [0, 0]
        || !table.restore_base_damages(slot, p, defender_dmg_ver)
    {
        return false;
    }
    restore_start_values(p);
    p.stat_buffs = [0, 0];
    let slots = p.charged_moves;
    for id in slots.iter().flatten() {
        start_buff_meter(p.mv_mut(id));
    }
    true
}

/// The start values that every reset restores.
fn restore_start_values(p: &mut Pokemon) {
    p.hp = p.start_hp;
    p.energy = p.start_energy;
    p.cooldown = p.start_cooldown;
    p.damage_window = 0;
    p.shields = p.starting_shields;
    p.faint_source = None;
}

/// Starts the buff meter of a chance buff move: it applies the chance buffs once it crosses each whole number.
fn start_buff_meter(m: &mut Move) {
    if let Some(c) = m.buff_apply_chance
        && m.has_buffs()
        && c < 1.0
    {
        m.uses_buff_meter = true;
        // A move with a 50% chance applies on the second activation.
        m.buff_apply_meter = if c == 0.5 { 0.0 } else { c };
    }
}

/// `reset` with every pool move, or without `pools` only the moves that a battle reads.
fn reset_state(p: &mut Pokemon, is_switch: bool, pools: bool, arena: &Arena) -> Result<(), Error> {
    restore_start_values(p);
    p.stat_buffs = p.start_stat_buffs;

    if p.form_change
        .is_some_and(|fc| fc.reset_on_switch || !is_switch)
    {
        // It adds the native stat stages of the form.
        p.change_form(p.start_form_id.unwrap_or(""), arena)?;
    } else {
        p.apply_stat_buffs(p.native_stat_buffs);
    }
    reset_move_values(p, pools, arena);
    Ok(())
}

/// `reset_moves`; without pools it re-initializes only the selected moves of the fast and charged pools.
fn reset_move_values(p: &mut Pokemon, pools: bool, arena: &Arena) {
    initialize_moves(p, pools, arena);
    p.active_charged_moves.clear();
    if p.charged_moves.count() == 0 {
        p.best_charged_move = None; // the fastest charged move is kept
        return;
    }

    let mut a = energy_order(p);
    p.fastest_charged_move = Some(a.get(0));
    for i in 1..a.len() {
        prefer_move(p, &mut a, i);
    }
    p.active_charged_moves = a;
    p.best_charged_move = Some(best_move(p, &a));
}

/// The values of the pool moves against the opponent of the arena. A selected move that is not in a pool keeps the
/// values of the `replace_move` that selected it (a form change), as in PvPoke: `resetMoves` reads only the pools.
fn initialize_moves(p: &mut Pokemon, pools: bool, arena: &Arena) {
    let inputs = DamageInputs::new(p, arena);
    let inputs = inputs.as_ref();
    if pools {
        for i in 0..p.fast_move_pool.len() {
            initialize_move_with(p, p.fast_move_pool[i], inputs);
        }
        for i in 0..p.charged_move_pool.len() {
            initialize_move_with(p, p.charged_move_pool[i], inputs);
        }
    } else {
        let (fast, charged) = (p.fast_move, p.charged_moves);
        for m in fast.into_iter().chain(charged.iter().flatten()) {
            if in_pool(p, m) {
                initialize_move_with(p, m, inputs);
            }
        }
    }
    for i in 0..p.extra_charged_move_pool.len() {
        initialize_move_with(p, p.extra_charged_move_pool[i], inputs);
    }
}

/// The selected charged moves, by energy (a stable sort). It starts the buff meter of each chance buff move.
fn energy_order(p: &mut Pokemon) -> ActiveMoves {
    let mut a = ActiveMoves::default();
    let slots = p.charged_moves;
    for id in slots.iter().flatten() {
        start_buff_meter(p.mv_mut(id));
        a.push(id);
    }

    let energy = |a: &ActiveMoves, i: usize| p.mv(a.get(i)).energy();
    for i in 1..a.len() {
        let mut j = i;
        while j > 0 && energy(&a, j) < energy(&a, j - 1) {
            a.swap(j, j - 1);
            j -= 1;
        }
    }
    a
}

/// The preference rules between active move i and the first one. Each rule that prefers move i rotates the list,
/// and the next rule compares the moves at the same two places again.
fn prefer_move(p: &mut Pokemon, a: &mut ActiveMoves, i: usize) {
    // The same energy and one has a buff effect: prefer the buffing move, or the move that does more damage.
    rotate_if(p, a, i, |mi, m0| {
        mi.energy() == m0.energy()
            && !mi.self_debuffing
            && (mi.has_buffs() || mi.damage > m0.damage)
    });
    // The same energy and one has a more certain buff effect: prefer it.
    rotate_if(p, a, i, |mi, m0| {
        mi.energy() == m0.energy()
            && m0.has_buffs()
            && mi.has_buffs()
            && !mi.self_debuffing
            && higher_buff_chance(mi, m0)
    });
    mark_debuffing_moves(p, a, i);
    // Similar energy and DPE and one has a buff effect: prefer the buffing move.
    rotate_if(p, a, i, |mi, m0| {
        mi.energy() - m0.energy() <= 10
            && !mi.self_debuffing
            && mi.self_buffing
            && m0.dpe - mi.dpe < 0.3
    });
    // The cheaper move is self-debuffing and the other is a close non-debuffing move: prefer the non-debuffing
    // move.
    rotate_if(p, a, i, |mi, m0| {
        mi.energy() - m0.energy() <= 10 && m0.self_attack_debuffing && !mi.self_debuffing
    });
    // The same, if the self-debuffing move cannot be stacked.
    rotate_if(p, a, i, |mi, m0| {
        mi.energy() - m0.energy() <= 10
            && m0.self_debuffing
            && m0.energy() > 50
            && !mi.self_debuffing
    });
    // The second move is a close energy, self-buffing move: prefer it as the bait move.
    rotate_if(p, a, i, |mi, m0| {
        mi.energy() - m0.energy() <= 5 && mi.self_buffing
    });
}

/// Moves the first active move to the end when the rule prefers move i (its first argument) to it.
#[inline(always)]
fn rotate_if(p: &Pokemon, a: &mut ActiveMoves, i: usize, prefers: impl Fn(&Move, &Move) -> bool) {
    if prefers(p.mv(a.get(i)), p.mv(a.get(0))) {
        a.rotate();
    }
}

/// The Zap Cannon and Aegislash rules, which change the moves for good.
fn mark_debuffing_moves(p: &mut Pokemon, a: &ActiveMoves, i: usize) {
    // The Zap Cannon Registeel rule: treat Focus Blast like a self-debuffing move, so Zap Cannon is
    // preferred while the opponent has shields.
    let (mi, m0) = (p.mv(a.get(i)), p.mv(a.get(0)));
    if m0.id() == "FOCUS_BLAST" && mi.id() == "ZAP_CANNON" {
        let closer = mi.dpe - m0.dpe > -0.3;
        let first = p.mv_mut(a.get(0));
        if closer {
            first.mark_self_debuffing(BuffTarget::User);
        } else {
            first.buffs = [0, 0];
            first.buff_target = None;
            first.self_debuffing = false;
        }
    }

    // Aegislash builds energy in Shield Form.
    if p.special.is_aegislash_shield() {
        for m in a.iter() {
            p.mv_mut(m).mark_self_debuffing(BuffTarget::Marked);
        }
    }
}

/// The best charged move of the active moves. It writes their DPE without the stat changes.
fn best_move(p: &mut Pokemon, a: &ActiveMoves) -> MoveId {
    for id in a.iter() {
        let m = p.mv_mut(id);
        m.dpe = f64::from(m.damage) / f64::from(m.energy());
    }
    let mut best = a.get(0);
    for id in a.iter() {
        let (m, b) = (p.mv(id), p.mv(best));

        // Use moves that have higher DPE.
        if ((m.dpe - b.dpe > 0.03 && m.id() != "SUPER_POWER") || m.dpe - b.dpe > 0.3)
            && (!b.self_buffing || m.dpe - b.dpe > 0.3)
        {
            best = id;
        }

        // When DPE is close, favor moves with guaranteed buff effects.
        let b = p.mv(best);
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

    // Favor Obstruct over close energy moves.
    let (first, b) = (p.mv(a.get(0)), p.mv(best));
    if first.id() == "OBSTRUCT" && first.energy() - b.energy() <= 5 && first.dpe / b.dpe > 0.2 {
        best = a.get(0);
    }
    best
}
