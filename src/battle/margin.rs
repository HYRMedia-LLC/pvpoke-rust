//! Post-battle turn margin.

use super::{Battle, fast_of};
use crate::pokemon::Pokemon;

impl Battle {
    /// `TurnMargin`: after a battle, the turns that the loser (the Pokemon with less HP) needs to faint the
    /// winner with fast moves or with its fastest charged move sequence: the lower of the two (the charged move
    /// value is at most 100).
    pub fn turn_margin(&self, pk: &[Pokemon]) -> f64 {
        let s0 = self.slots[0].expect("slot 0 set");
        let s1 = self.slots[1].expect("slot 1 set");
        let (target, subject) = if pk[s1].hp > pk[s0].hp {
            (&pk[s1], &pk[s0])
        } else {
            (&pk[s0], &pk[s1])
        };
        let fm = subject.mv(fast_of(subject));
        let (hp, fast_damage, fast_turns) = (
            f64::from(target.hp),
            f64::from(fm.damage),
            f64::from(fm.turns()),
        );
        let fast_move_turns = (hp / fast_damage).ceil() * fast_turns;
        let mut fastest_charged_move_turns = 100.0_f64;
        for cm_id in subject.charged_moves.iter().flatten() {
            let cm = subject.mv(cm_id);
            let mut fast_moves =
                (f64::from(cm.energy() - subject.energy) / f64::from(fm.energy_gain())).ceil();
            let sequence_damage = f64::from(cm.damage) + fast_moves * fast_damage;
            if fast_moves < 0.0 {
                fast_moves = 0.0;
            }
            let turns = if sequence_damage >= hp {
                1.0 + fast_moves * fast_turns
            } else {
                1.0 + fast_moves * fast_turns
                    + ((hp - sequence_damage) / fast_damage).ceil() * fast_turns
            };
            fastest_charged_move_turns = fastest_charged_move_turns.min(turns);
        }
        fast_move_turns.min(fastest_charged_move_turns)
    }
}
