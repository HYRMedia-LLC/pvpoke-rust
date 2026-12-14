//! Simulated battles and the player state for Training AI decisions.

use super::{
    Battle, Error, NoObserver, Observer, Player, StartingValues, TIME_CAP, Venue, Winner,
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
        self.venue = vec![Venue::Live; list_len];
        Ok(())
    }

    /// Change a player's shields or switch timer.
    pub fn player_mut(&mut self, side: usize) -> &mut Player {
        &mut self.players[side]
    }

    /// `Start` of a simulated battle: both slot Pokemon are reset for the battle, a "battle_start" form change
    /// applies, charged move priority is decided, and the battle is at turn 1.
    pub fn start_simulated(&mut self, pk: &mut [Pokemon]) -> Result<(), Error> {
        self.start(pk, &mut NoObserver)
    }

    pub(super) fn run_simulation<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        obs: &mut O,
    ) -> Result<(), Error> {
        self.start(pk, obs)?;
        let [a, b] = self.cell;
        loop {
            self.step(pk, obs)?;
            if !(pk[a].hp > 0 && pk[b].hp > 0) || self.time > TIME_CAP {
                break;
            }
        }

        let r = [
            pk[a].battle_rating(Some(&pk[b])),
            pk[b].battle_rating(Some(&pk[a])),
        ];
        self.battle_ratings = r;
        let won = |slot: usize, p: &Pokemon| Winner {
            slot: Some(slot),
            rating: r[slot],
            hp: p.hp,
            energy: p.energy,
            buffs: p.stat_buffs,
            shields: pk[a].shields,
        };
        self.winner = match r[0].cmp(&r[1]) {
            std::cmp::Ordering::Greater => won(0, &pk[a]),
            std::cmp::Ordering::Less => won(1, &pk[b]),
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
        &mut self,
        pk: &mut [Pokemon],
        obs: &mut O,
    ) -> Result<(), Error> {
        let mut cell = [0; 2];
        let slot0 = self.slots[0].ok_or(Error::NoPokemon)?;
        let slot1 = self.slots[1].ok_or(Error::NoPokemon)?;
        for (k, c) in cell.iter_mut().enumerate() {
            let i = if k == 0 { slot0 } else { slot1 };
            *c = i;
            let arena = self.arena(pk, i);
            pk[i].reset_for_battle(&arena)?;
            // A "battle_start" form change (Minior: Meteor Form) applies in a simulated battle only.
            if let Some(fc) = pk[i].form_change
                && fc.trigger == crate::gamemaster::Trigger::BattleStart
            {
                let arena = self.arena(pk, i);
                pk[i].change_form(alternative_form(fc), &arena)?;
            }
            self.starting_values[k] = StartingValues {
                hp: pk[i].hp,
                energy: pk[i].energy,
            };
        }
        self.cell = cell;
        let [a, b] = cell;
        self.use_priority =
            pk[a].stats.atk != pk[b].stats.atk || pk[a].is_cramorant() && pk[b].is_cramorant();

        self.time = 0;
        self.display_time = 0;
        self.switch_marked = false;
        self.turns = 1;
        self.last_processed_turn = 0;
        self.turns_to_win = [0; 2];
        self.queued.clear();
        self.turn_actions.clear();
        self.charged_last_turn = false;
        self.actions.clear();
        obs.start(&pk[a], &pk[b]);
        Ok(())
    }
}
