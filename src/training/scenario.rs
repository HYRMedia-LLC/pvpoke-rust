//! `RunScenario`: the simulated battles of one matchup for each pair of shield counts, in the
//! scenario battle of the AI.

use super::{Ai, Error};
use crate::battle::Battle;
use crate::pokemon::Pokemon;

/// The weights of 0, 1 and 2 shields in the scenario average.
const SHIELD_WEIGHTS: [i32; 3] = [4, 4, 1];
/// The rating at or above which a shield count goes into `min_shields`.
const WIN_RATING: i32 = 500;

/// The bait and farm flags of a scenario.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenarioKind {
    /// Both Pokemon bait shields.
    BothBait,
    /// Neither baits (the flags of `NoBait`).
    NeitherBait,
    NoBait,
    /// The evaluated Pokemon baits and farms energy, the opponent baits.
    Farm,
}

impl ScenarioKind {
    /// PvPoke's name ("BOTH_BAIT", ...).
    pub fn as_str(self) -> &'static str {
        match self {
            ScenarioKind::BothBait => "BOTH_BAIT",
            ScenarioKind::NeitherBait => "NEITHER_BAIT",
            ScenarioKind::NoBait => "NO_BAIT",
            ScenarioKind::Farm => "FARM",
        }
    }
}

/// The result of `run_scenario`.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    /// The list index of the opponent.
    pub opponent: usize,
    pub kind: ScenarioKind,
    /// The battle rating of the evaluated Pokemon for each shield pair, in loop order.
    pub matchups: Vec<i32>,
    /// The weighted average of `matchups`.
    pub average: f64,
    /// The fewest own shields with a rating of 500 or more; 3 when none.
    pub min_shields: i32,
}

/// The four scenarios of the last `evaluate_matchup` (`decide_action` reads `no_bait`).
#[derive(Clone, Debug, PartialEq)]
pub struct Scenarios {
    pub both_bait: Scenario,
    pub neither_bait: Scenario,
    pub no_bait: Scenario,
    pub farm: Scenario,
}

impl Ai<'_> {
    /// `RunScenario`: the matchup of list Pokemon `poke` against `opponent` from their current state, for each
    /// shield pair 0..shields x 0..shields (poke's shields in the outer loop), in the scenario battle of the AI,
    /// with the flags of the kind. The average weighs each rating by the weight of each side's shield count (4,
    /// 4, 1 for 0, 1, 2 shields). Then both Pokemon are reset to the state of the call.
    ///
    /// The scenario battle is a new `Battle` (CP 1500, level cap 50, in every league) that the AI reuses, with
    /// the random source of the live battle `b`, so the chance buff rolls of its moves draw from the battle's
    /// stream. After the call the start values hold the state of the call (the start stages without the native
    /// stages of the form, and the original form as the start form of a Pokemon with a form change),
    /// `bait_shields` keeps the scenario value, `farm_energy` is false, and both Pokemon stay attached to the
    /// scenario battle (its level cap, its slots) until a live battle attaches them again when the AI decides an
    /// action.
    pub fn run_scenario(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
        kind: ScenarioKind,
        poke: usize,
        opponent: usize,
    ) -> Result<Scenario, Error> {
        for i in [poke, opponent] {
            let p = &mut pk[i];
            if p.shields < 0 || p.shields >= SHIELD_WEIGHTS.len() as i32 {
                return Err(Error::Shields);
            }
            p.start_hp = p.hp;
            p.start_energy = p.energy;
            // The live stages contain the native stages of the form, which every reset adds.
            p.start_stat_buffs = [0, 1].map(|k| p.stat_buffs[k] - p.native_stat_buffs[k]);
            p.start_cooldown = p.cooldown;
            p.starting_shields = p.shields;
            p.start_form_id = Some(p.active_form_id);
        }
        // The shields, HP, energy, cooldown and index of the call.
        let saved = [poke, opponent].map(|i| {
            let p = &pk[i];
            (p.starting_shields, p.hp, p.energy, p.cooldown, p.index)
        });

        let (own, other) = match kind {
            ScenarioKind::BothBait => ((1, false), (1, false)),
            ScenarioKind::NeitherBait | ScenarioKind::NoBait => ((0, false), (0, false)),
            ScenarioKind::Farm => ((1, true), (1, false)),
        };
        (pk[poke].bait_shields, pk[poke].farm_energy) = own;
        (pk[opponent].bait_shields, pk[opponent].farm_energy) = other;

        let s = &mut self.scenario;
        s.clear_pokemon();
        s.set_new_pokemon(pk, poke, 0)?;
        s.set_new_pokemon(pk, opponent, 1)?;
        b.venues
            .attach_scenario(self.side, [Some(poke), Some(opponent)], &[poke, opponent]);

        let mut matchups = Vec::with_capacity(((saved[0].0 + 1) * (saved[1].0 + 1)) as usize);
        let (mut total_weight, mut weighted_sum) = (0, 0);
        let mut min_shields = 3;
        s.rng = b.rng.take();
        let played = (|| -> Result<(), Error> {
            for i in 0..=saved[0].0 {
                for n in 0..=saved[1].0 {
                    pk[poke].starting_shields = i;
                    pk[opponent].starting_shields = n;
                    s.simulate(pk)?;
                    let rating = s.battle_ratings()[0];
                    matchups.push(rating);
                    let weight = SHIELD_WEIGHTS[i as usize] * SHIELD_WEIGHTS[n as usize];
                    total_weight += weight;
                    weighted_sum += rating * weight;
                    if rating >= WIN_RATING && i < min_shields {
                        min_shields = i;
                    }
                }
            }
            Ok(())
        })();
        b.rng = s.rng.take();
        played?;
        // total_weight > 0: every shield weight is.
        let average = f64::from(weighted_sum) / f64::from(total_weight);

        for (k, i) in [poke, opponent].into_iter().enumerate() {
            let p = &mut pk[i];
            (
                p.starting_shields,
                p.start_hp,
                p.start_energy,
                p.start_cooldown,
            ) = (saved[k].0, saved[k].1, saved[k].2, saved[k].3);
        }
        let arena = s.arena(pk, poke);
        pk[poke].reset(false, &arena)?;
        let arena = s.arena(pk, opponent);
        pk[opponent].reset(false, &arena)?;
        // The reset restored the form of the call; later resets start from the original form.
        for (k, i) in [poke, opponent].into_iter().enumerate() {
            let p = &mut pk[i];
            p.index = saved[k].4;
            p.farm_energy = false;
            if p.form_change.is_some() {
                p.start_form_id = Some(p.original_form_id);
                // Without the native stages of the form, a start stage can be above the cap.
                let max = p.gm.settings.max_buff_stages;
                p.start_stat_buffs = p.start_stat_buffs.map(|s| s.max(-max).min(max));
            }
        }
        Ok(Scenario {
            opponent,
            kind,
            matchups,
            average,
            min_shields,
        })
    }
}
