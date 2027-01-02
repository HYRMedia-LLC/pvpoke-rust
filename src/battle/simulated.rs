//! Simulated battles and the player state for Training AI decisions.

use super::step::step;
use super::{
    Battle, Error, NoObserver, Observer, Player, StartingValues, TIME_CAP, Venues, Winner,
    alternative_form, arena_opponent,
};
use crate::gamemaster::Trigger;
use crate::pokemon::{Pokemon, check_moves, reset_for_battle_cached};

impl Battle {
    /// `SetPlayers` on a new simulated battle: the two players (reset), and every one of the `list_len` list
    /// Pokemon attached to this battle (`Venue::Live`), so the scenario battles of an AI can attach them to
    /// theirs. The battle stays simulated: no virtual clock, and a "battle_start" form change applies at the start.
    pub fn set_up_simulated_players(
        &mut self,
        players: [Player; 2],
        list_len: usize,
    ) -> Result<(), Error> {
        if !self.players.is_empty() {
            return Err(Error::Players("the battle is not new"));
        }
        self.players = players.into();
        for p in &mut self.players {
            p.reset();
        }
        self.venues = Venues::live(list_len);
        Ok(())
    }

    /// Change a player's shields or switch timer.
    pub fn player_mut(&mut self, side: usize) -> &mut Player {
        &mut self.players[side]
    }

    /// `Start` of a simulated battle: both slot Pokemon are reset for the battle, a "battle_start" form change
    /// applies, charged move priority is decided, and the battle is at turn 1.
    pub fn start_simulated(&mut self, pk: &mut [Pokemon]) -> Result<(), Error> {
        start(self, pk, [false; 2], &mut NoObserver)
    }
}

/// Puts list Pokemon i in slot 0 and t in slot 1 before `simulate_cached`: `set_new_pokemon` without the reset that
/// the start of the battle does again. A Pokemon with a form change is reset, because `scenario_energy` reads its
/// fast move. `clear_table` is true for a new pair.
pub(crate) fn set_pair(
    b: &mut Battle,
    pk: &mut [Pokemon],
    (i, t): (usize, usize),
    clear_table: bool,
) -> Result<(), Error> {
    for (slot, x) in [(0, i), (1, t)] {
        pk[x].set_level_cap(b.level_cap);
        check_moves(&pk[x])?;
        if pk[x].form_change.is_some() {
            let arena = b.arena(pk, x);
            pk[x].reset_for_battle(&arena)?;
        } else {
            pk[x].stat_buffs = pk[x].start_stat_buffs;
            pk[x].apply_stat_buffs(pk[x].native_stat_buffs);
        }
        pk[x].index = slot;
        b.slots[slot] = Some(x);
    }
    if clear_table {
        b.table.clear();
    }
    Ok(())
}

/// `Battle::simulate`, with the cached reset for each side of `cached` whose moves a battle of the same pair reset
/// before.
pub(crate) fn simulate_cached(
    b: &mut Battle,
    pk: &mut [Pokemon],
    cached: [bool; 2],
) -> Result<(), Error> {
    run(b, pk, cached, &mut NoObserver)
}

pub(super) fn run<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    cached: [bool; 2],
    obs: &mut O,
) -> Result<(), Error> {
    start(b, pk, cached, obs)?;
    let [p, o] = b.cell;
    loop {
        step(b, pk, obs)?;
        if !(pk[p].hp > 0 && pk[o].hp > 0) || b.time > TIME_CAP {
            break;
        }
    }

    let r = [
        pk[p].battle_rating(Some(&pk[o])),
        pk[o].battle_rating(Some(&pk[p])),
    ];
    b.battle_ratings = r;
    let won = |slot: usize, w: &Pokemon| Winner {
        slot: Some(slot),
        rating: r[slot],
        hp: w.hp,
        energy: w.energy,
        buffs: w.stat_buffs,
        shields: pk[p].shields,
    };
    b.winner = match r[0].cmp(&r[1]) {
        std::cmp::Ordering::Greater => won(0, &pk[p]),
        std::cmp::Ordering::Less => won(1, &pk[o]),
        std::cmp::Ordering::Equal => Winner {
            rating: r[0],
            ..Winner::default()
        },
    };
    Ok(())
}

/// `start`: both Pokemon are reset (slot 0 then 1; `cached` as in `simulate_cached`), a "battle_start" form change
/// applies (Minior's Meteor Form), the starting values are recorded, charged move priority is decided (CMP: the
/// Pokemon with the higher attack moves first, or both Cramorant), and the turn state is cleared.
pub(super) fn start<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    cached: [bool; 2],
    obs: &mut O,
) -> Result<(), Error> {
    b.cell = [
        b.slots[0].ok_or(Error::NoPokemon)?,
        b.slots[1].ok_or(Error::NoPokemon)?,
    ];
    let [p, o] = b.cell;
    reset_pair(b, pk, cached)?;
    b.use_priority = pk[p].stats.atk != pk[o].stats.atk
        || pk[p].special.is_cramorant() && pk[o].special.is_cramorant();

    b.time = 0;
    b.display_time = 0;
    b.switch_marked = false;
    b.turns = 1;
    b.last_processed_turn = 0;
    b.turns_to_win = [0; 2];
    b.queued.clear();
    b.turn_actions.clear();
    b.charged_last_turn = false;
    b.actions.clear();
    obs.start(&pk[p], &pk[o]);
    Ok(())
}

/// Resets both Pokemon, records their starting values, and gives the table the damage of their moves. A reset
/// computes that damage against the opponent of its arena: it is valid when that is the Pokemon in the other slot and
/// it does not change after it. At the start of a real-time battle, the lead of side 1 is its own arena opponent.
/// Without a cached reset the table starts empty: the caller can change a stat between two battles.
fn reset_pair(b: &mut Battle, pk: &mut [Pokemon], cached: [bool; 2]) -> Result<(), Error> {
    if cached == [false; 2] {
        b.table.clear();
    }
    let mut valid_for = [None; 2];
    let mut form_changed = false;
    for k in 0..2 {
        let (i, opponent) = (b.cell[k], b.cell[1 - k]);
        let version = pk[opponent].dmg_ver;
        if !(cached[k] && reset_for_battle_cached(&mut pk[i], &b.table, k, version)) {
            let same_opponent = arena_opponent(b, pk, i) == Some(opponent);
            valid_for[k] = (same_opponent && pk[opponent].stat_buffs[1] == 0).then_some(version);
            form_changed |= reset_for_start(b, pk, i)?;
        }
        b.starting_values[k] = StartingValues {
            hp: pk[i].hp,
            energy: pk[i].energy,
        };
    }
    if form_changed {
        return Ok(());
    }
    for (k, version) in valid_for.into_iter().enumerate() {
        let (attacker, defender) = (&pk[b.cell[k]], &pk[b.cell[1 - k]]);
        if version == Some(defender.dmg_ver) {
            b.table.seed_base(k, attacker, defender);
        }
    }
    Ok(())
}

/// Resets list Pokemon i. In a simulated battle, a "battle_start" form change (Minior: Meteor Form) applies: it
/// returns whether one did.
fn reset_for_start(b: &Battle, pk: &mut [Pokemon], i: usize) -> Result<bool, Error> {
    let arena = b.arena(pk, i);
    pk[i].reset_for_battle(&arena)?;
    match pk[i].form_change {
        Some(fc) if fc.trigger == Trigger::BattleStart && !b.real_time => {
            let arena = b.arena(pk, i);
            pk[i].change_form(alternative_form(fc), &arena)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
