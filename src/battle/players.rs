use super::{Battle, Error, Player};
use crate::pokemon::Pokemon;

/// The battle whose arena a list Pokemon reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    /// This battle.
    Live,
    /// The scenario battle of the AI of this side: CP 1500, level cap 50, the slots of its last scenario.
    Scenario(usize),
}

impl Battle {
    /// The players attached to this battle.
    pub fn players(&self) -> &[Player] {
        &self.players
    }

    /// `Player.SetTeam` of side: the list indexes of its team, in team order.
    pub fn set_team(&mut self, pk: &mut [Pokemon], side: usize, team: Vec<usize>) {
        self.players[side].set_team(pk, team);
    }

    /// The list Pokemon in slot k of a battle with both slots set.
    pub fn slot(&self, k: usize) -> usize {
        self.slots[k].expect("the battle slot is set")
    }

    /// A draw of the random source (0 without one).
    pub fn random(&mut self) -> f64 {
        self.rng.as_mut().map_or(0.0, |r| r.next_f64())
    }

    /// The venue of list Pokemon i.
    pub fn venue(&self, i: usize) -> Venue {
        self.venue.get(i).copied().unwrap_or(Venue::Live)
    }

    /// List Pokemon i joins this battle and takes its level cap.
    pub fn attach(&mut self, pk: &mut [Pokemon], i: usize) {
        if let Some(v) = self.venue.get_mut(i) {
            *v = Venue::Live;
        }
        pk[i].set_level_cap(self.level_cap);
    }

    /// The list Pokemon of `attached` joined the scenario battle of the AI of side, whose slots are now
    /// `slots` (that battle gave them its level cap).
    pub fn attach_scenario(&mut self, side: usize, slots: [Option<usize>; 2], attached: &[usize]) {
        self.scenario_slots[side] = slots;
        for &i in attached {
            self.venue[i] = Venue::Scenario(side);
        }
    }

    /// `Reset` of list Pokemon i on its arena.
    pub fn reset(&self, pk: &mut [Pokemon], i: usize, is_switch: bool) -> Result<(), Error> {
        let arena = self.arena(pk, i);
        Ok(pk[i].reset(is_switch, &arena)?)
    }

    /// `FullReset` of list Pokemon i on its arena.
    pub fn full_reset(&self, pk: &mut [Pokemon], i: usize) -> Result<(), Error> {
        let arena = self.arena(pk, i);
        Ok(pk[i].full_reset(&arena)?)
    }

    /// `ResetMoves` of list Pokemon i on its arena.
    pub fn reset_moves(&self, pk: &mut [Pokemon], i: usize) {
        let arena = self.arena(pk, i);
        pk[i].reset_moves(&arena);
    }
}
