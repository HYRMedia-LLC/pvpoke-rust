use super::{Battle, Player};
use crate::pokemon::Pokemon;

/// The battle whose arena a list Pokemon reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    /// This battle.
    Live,
    /// The scenario battle of the AI of this side: CP 1500, level cap 50, the slots of its last scenario.
    Scenario(usize),
}

/// The battle that each list Pokemon is attached to. Without entries, every Pokemon reads the live battle.
#[derive(Clone, Debug, Default)]
pub struct Venues {
    of: Vec<Venue>,
    /// The slots of the scenario battle of each AI, for the Pokemon attached to it.
    scenarios: [[Option<usize>; 2]; 2],
}

impl Venues {
    /// Every one of the `list_len` list Pokemon is attached to the live battle.
    pub(super) fn live(list_len: usize) -> Venues {
        Venues {
            of: vec![Venue::Live; list_len],
            scenarios: [[None; 2]; 2],
        }
    }

    /// The venue of list Pokemon i.
    #[inline(always)]
    pub fn get(&self, i: usize) -> Venue {
        self.of.get(i).copied().unwrap_or(Venue::Live)
    }

    /// The slots of the scenario battle that list Pokemon i is attached to, if any.
    #[inline(always)]
    pub(super) fn scenario_slots(&self, i: usize) -> Option<[Option<usize>; 2]> {
        match self.get(i) {
            Venue::Scenario(side) => Some(self.scenarios[side]),
            Venue::Live => None,
        }
    }

    /// The list Pokemon of `attached` joined the scenario battle of the AI of side, whose slots are now
    /// `slots` (that battle gave them its level cap).
    pub fn attach_scenario(&mut self, side: usize, slots: [Option<usize>; 2], attached: &[usize]) {
        self.scenarios[side] = slots;
        for &i in attached {
            self.of[i] = Venue::Scenario(side);
        }
    }
}

impl Battle {
    /// The players attached to this battle.
    pub fn players(&self) -> &[Player] {
        &self.players
    }

    /// The list Pokemon in slot k of a battle with both slots set.
    pub fn slot(&self, k: usize) -> usize {
        self.slots[k].expect("the battle slot is set")
    }

    /// A draw of the random source (0 without one).
    pub fn random(&mut self) -> f64 {
        self.rng.as_mut().map_or(0.0, |r| r.next_f64())
    }

    /// List Pokemon i joins this battle and takes its level cap.
    pub fn attach(&mut self, pk: &mut [Pokemon], i: usize) {
        if let Some(v) = self.venues.of.get_mut(i) {
            *v = Venue::Live;
        }
        pk[i].set_level_cap(self.level_cap);
    }
}
