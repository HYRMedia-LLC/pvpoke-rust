//! The players of a real-time battle: a team, shields, the switch timer and the priority.

use crate::pokemon::Pokemon;

/// The shields of a player at the start.
pub(crate) const PLAYER_SHIELDS: i32 = 2;
/// The switch cooldown (ms).
const PLAYER_SWITCH_TIME: i32 = 45000;

/// One side of a real-time battle. `team` holds the list indexes of the Pokemon in the battle, in team order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub index: usize,
    pub team: Vec<usize>,
    pub shields: i32,
    /// The switch timer (ms): a switch out of a living Pokemon starts it at the switch time.
    pub switch_timer: i32,
    pub switch_time: i32,
    pub priority: i32,
}

impl Player {
    /// `NewPlayer`: 2 shields, no switch timer, a 45 s switch time and priority = index.
    pub fn new(index: usize) -> Player {
        Player {
            index,
            team: Vec::new(),
            shields: PLAYER_SHIELDS,
            switch_timer: 0,
            switch_time: PLAYER_SWITCH_TIME,
            priority: index as i32,
        }
    }

    /// `Reset`: 2 shields and no switch timer.
    pub fn reset(&mut self) {
        self.shields = PLAYER_SHIELDS;
        self.switch_timer = 0;
    }

    /// `SetTeam`: the team; the battle statistics of each team Pokemon are cleared.
    pub fn set_team(&mut self, pk: &mut [Pokemon], team: Vec<usize>) {
        for &i in &team {
            pk[i].shields_used = 0;
        }
        self.team = team;
    }

    /// `UseShield`: one shield less; false when none was left.
    pub fn use_shield(&mut self) -> bool {
        if self.shields > 0 {
            self.shields -= 1;
            return true;
        }
        false
    }

    /// `StartSwitchTimer`: the switch timer at the switch time.
    pub fn start_switch_timer(&mut self) {
        self.switch_timer = self.switch_time;
    }

    /// `RemainingPokemon`: the team Pokemon with HP left.
    pub fn remaining_pokemon(&self, pk: &[Pokemon]) -> usize {
        self.team.iter().filter(|&&i| pk[i].hp > 0).count()
    }
}
