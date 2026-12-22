//! Simulated battles and the player state for Training AI decisions.

use super::step::step;
use super::{
    Battle, Error, NoObserver, Observer, Player, StartingValues, TIME_CAP, Venues, Winner,
    alternative_form,
};
use crate::pokemon::Pokemon;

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
        start(self, pk, &mut NoObserver)
    }
}

pub(super) fn run<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    obs: &mut O,
) -> Result<(), Error> {
    start(b, pk, obs)?;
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

/// `start`: both Pokemon are reset (slot 0 then 1), a "battle_start" form change applies (Minior's Meteor
/// Form), the starting values are recorded, charged move priority is decided (CMP: the Pokemon with the
/// higher attack moves first, or both Cramorant), and the turn state is cleared.
pub(super) fn start<O: Observer>(
    b: &mut Battle,
    pk: &mut [Pokemon],
    obs: &mut O,
) -> Result<(), Error> {
    let mut cell = [0; 2];
    let slot0 = b.slots[0].ok_or(Error::NoPokemon)?;
    let slot1 = b.slots[1].ok_or(Error::NoPokemon)?;
    for (k, c) in cell.iter_mut().enumerate() {
        let i = if k == 0 { slot0 } else { slot1 };
        *c = i;
        let arena = b.arena(pk, i);
        pk[i].reset_for_battle(&arena)?;
        // A "battle_start" form change (Minior: Meteor Form) applies in a simulated battle only.
        if let Some(fc) = pk[i].form_change
            && fc.trigger == crate::gamemaster::Trigger::BattleStart
        {
            let arena = b.arena(pk, i);
            pk[i].change_form(alternative_form(fc), &arena)?;
        }
        b.starting_values[k] = StartingValues {
            hp: pk[i].hp,
            energy: pk[i].energy,
        };
    }
    b.cell = cell;
    let [p, o] = cell;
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
