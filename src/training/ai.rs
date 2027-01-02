//! The AI: the strategy of a matchup (`evaluate_matchup`), `process_strategy` and
//! `calculate_potential_damage`.

use super::{
    Archetype, Error, Scenario, ScenarioKind, Scenarios, Strategy, Tactic, hp_ratio, round_half_up,
};
use crate::battle::{Battle, Weighted, choose_option, league_of};
use crate::pokemon::Pokemon;

// The tunables of evaluate_matchup.
const SWITCH_THRESHOLD_BASIC: f64 = 500.0;
const SWITCH_THRESHOLD_PRESERVE: f64 = 450.0;
/// The opponent's switch timer (ms) above which a counter switch is checked.
const SWITCH_LOCK_TIME: i32 = 30000;
const COUNTER_SWITCH_FACTOR: f64 = 1.2;
/// ms.
const PRESERVE_SWITCH_TIMER_WINDOW: i32 = 30;
const LOW_HP_RATIO: f64 = 0.25;
const HALF_HP_RATIO: f64 = 0.5;
const SWITCH_FARM_DPT_LIMIT: f64 = 3.0;
const SWITCH_FARM_LOW_FACTOR: f64 = 0.1;
const SWITCH_WEIGHT_LIMIT: f64 = 10.0;
const BAIT_SCALE: f64 = 20.0;
const BAIT_DPE_WINDOW: f64 = 0.1;
const BAIT_DPE_BONUS: f64 = 5.0;
const BAIT_SHIELD_BONUS: f64 = 2.0;
const BAD_MATCHUP_RATING: f64 = 250.0;
const LOW_HP_BAIT_ENERGY: i32 = 70;
const BIGGEST_DAMAGE_HP_RATIO: f64 = 0.9;
const FARM_BASE: f64 = 600.0;
const FARM_SCALE: f64 = 20.0;
const FARM_LOW_ENERGY: i32 = 20;
const FARM_WIN_RATING: f64 = 500.0;
const FARM_WIN_BONUS: f64 = 12.0;
const FARM_PROTECT_THRESHOLD: f64 = 15.0;
const FARM_PROTECT_FACTOR: f64 = 5.0;

/// The Training AI of one player of a real-time battle: it picks a strategy for each matchup and decides the
/// actions, switches and shields of its side. It plays given teams (no roster or team generation), and owns
/// the scenario battle of its scenarios.
#[derive(Clone, Debug)]
pub struct Ai<'a> {
    pub(super) level: usize,
    pub(super) props: &'a Archetype,
    /// The player index.
    pub(super) side: usize,
    pub(super) current: Option<Tactic>,
    pub(super) previous: Option<Tactic>,
    /// The scenarios of the last `evaluate_matchup` (`None` before the first one).
    pub(super) scenarios: Option<Scenarios>,
    pub(super) turn_last_evaluated: i32,
    pub(super) scenario: Battle,
}

impl<'a> Ai<'a> {
    /// `NewAI`: the AI of player `side` with the archetype of the level.
    pub fn new(side: usize, level: usize, archetypes: &'a [Archetype]) -> Result<Ai<'a>, Error> {
        let props = archetypes.get(level).ok_or(Error::UnknownLevel(level))?;
        Ok(Ai {
            level,
            props,
            side,
            current: None,
            previous: None,
            scenarios: None,
            turn_last_evaluated: 0,
            scenario: Battle::new(),
        })
    }

    /// `HasStrategy`.
    pub fn has(&self, s: Strategy) -> bool {
        self.props.has(s)
    }

    /// The strategy of the current matchup (`None` before the first evaluation).
    pub fn current_strategy(&self) -> Option<Tactic> {
        self.current
    }

    /// The strategy before the current one.
    pub fn previous_strategy(&self) -> Option<Tactic> {
        self.previous
    }

    /// The turn of the last evaluation.
    pub fn turn_last_evaluated(&self) -> i32 {
        self.turn_last_evaluated
    }

    /// The scenarios of the last evaluation.
    pub fn scenarios(&self) -> Option<&Scenarios> {
        self.scenarios.as_ref()
    }

    /// `EvaluateMatchup`: the four scenarios of the Pokemon in the AI's slot against the other slot, the
    /// weighted strategies, one draw that picks one, and `process_strategy`. The AI records the turn of the
    /// evaluation: the battle's turn, or 1 before the battle starts.
    pub fn evaluate_matchup(&mut self, b: &mut Battle, pk: &mut [Pokemon]) -> Result<(), Error> {
        let (poke, opponent) = (b.slot(self.side), b.slot(1 - self.side));
        let options = self.matchup_options(b, pk, poke, opponent)?;
        let choice = choose_option(b.random(), &options);
        self.process_strategy(b, pk, choice.name);
        self.turn_last_evaluated = b.turns().max(1);
        Ok(())
    }

    /// The weighted strategies of `evaluate_matchup` of list Pokemon `poke` against `opponent` (the slot of the
    /// other player): the bait and farm flags of both are set, the four scenarios run (and are kept), then the
    /// switch, bait and farm rules weigh the options.
    pub fn matchup_options(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
        poke: usize,
        opponent: usize,
    ) -> Result<Vec<Weighted<Tactic>>, Error> {
        for i in [poke, opponent] {
            pk[i].bait_shields = 1;
            pk[i].farm_energy = false;
        }

        // Sim multiple scenarios to help determine strategy.
        self.scenarios = None;
        let both_bait = self.run_scenario(b, pk, ScenarioKind::BothBait, poke, opponent)?;
        let neither_bait = self.run_scenario(b, pk, ScenarioKind::NeitherBait, poke, opponent)?;
        let no_bait = self.run_scenario(b, pk, ScenarioKind::NoBait, poke, opponent)?;
        let farm = self.run_scenario(b, pk, ScenarioKind::Farm, poke, opponent)?;
        let m = Matchup {
            poke,
            opponent,
            both_bait: both_bait.average,
            no_bait: no_bait.average,
            farm: farm.average,
            overall: (both_bait.average + neither_bait.average + no_bait.average) / 3.0,
        };
        self.scenarios = Some(Scenarios {
            both_bait,
            neither_bait,
            no_bait,
            farm,
        });

        let mut options = Vec::with_capacity(5);
        let mut add = |name, weight| options.push(Weighted { name, weight });
        let player = &b.players()[self.side];
        let mut total_switch_weight = 0.0;
        if self.has(Strategy::SwitchBasic)
            && player.switch_timer == 0
            && player.remaining_pokemon(pk) > 1
        {
            let (weight, can_counter_switch) = self.switch_weight(b, pk, &m)?;
            add(Tactic::SwitchBasic, weight);
            total_switch_weight += weight;

            // See if it's feasible to build up energy before switching.
            if self.has(Strategy::SwitchFarm) {
                let farm_weight =
                    weight * self.switch_farm_factor(b, pk, &m, can_counter_switch)?;
                total_switch_weight += farm_weight;
                add(Tactic::SwitchFarm, farm_weight.floor());
            }
        }

        // If there's a decent chance this Pokemon really shouldn't switch out, add other actions.
        if total_switch_weight < SWITCH_WEIGHT_LIMIT {
            add(Tactic::Default, 1.0);
            if self.has(Strategy::BaitShields)
                && pk[opponent].shields > 0
                && pk[poke].charged_moves.len() > 1
            {
                add(Tactic::BaitShields, self.bait_weight(b, pk, &m)?);
                if let Some(weight) = harmless_weight(&pk[poke])? {
                    add(Tactic::Default, weight);
                }
            }
            if self.has(Strategy::FarmEnergy) {
                add(Tactic::Farm, self.farm_weight(b, pk, &m));
            }
        }
        Ok(options)
    }

    /// The weight of a switch now, and whether a better Pokemon can counter an opponent that is switch locked.
    fn switch_weight(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
        m: &Matchup,
    ) -> Result<(f64, bool), Error> {
        let (side, other) = (self.side, 1 - self.side);
        let preserve = self.has(Strategy::PreserveSwitchAdvantage);
        let threshold = if preserve && b.players()[other].remaining_pokemon(pk) > 1 {
            SWITCH_THRESHOLD_PRESERVE
        } else {
            SWITCH_THRESHOLD_BASIC
        };
        let mut weight = ((threshold - m.overall) / 10.0).max(0.0).floor();
        let mut can_counter_switch = false;

        // Is the opponent switch locked and do I have a better Pokemon for it?
        if b.players()[other].switch_timer > SWITCH_LOCK_TIME {
            for n in 0..b.players()[side].team.len() {
                let p = b.players()[side].team[n];
                if pk[p].hp <= 0 || p == m.poke {
                    continue;
                }
                let rating = self
                    .run_scenario(b, pk, ScenarioKind::NoBait, p, m.opponent)?
                    .average;
                if rating - 500.0 > (m.overall.max(500.0) - 500.0) * COUNTER_SWITCH_FACTOR {
                    weight += round_half_up((rating - m.overall) / 10.0);
                    can_counter_switch = true;
                }
            }
        }

        // Don't switch Pokemon when HP is low.
        let (me, them) = (&b.players()[side], &b.players()[other]);
        if preserve
            && them.switch_timer - me.switch_timer < PRESERVE_SWITCH_TIMER_WINDOW
            && hp_ratio(&pk[m.poke]) <= LOW_HP_RATIO
            && them.remaining_pokemon(pk) > 1
        {
            weight = 0.0;
        }
        Ok((weight, can_counter_switch))
    }

    /// The factor on the switch weight for farming energy before the switch.
    fn switch_farm_factor(
        &self,
        b: &Battle,
        pk: &[Pokemon],
        m: &Matchup,
        can_counter_switch: bool,
    ) -> Result<f64, Error> {
        let (p, o) = (&pk[m.poke], &pk[m.opponent]);
        let fast = o.mv(o.fast_move.ok_or(Error::MissingMove)?);
        let per_turn = |v: i32| f64::from(v) / (f64::from(fast.cooldown()) / 500.0);
        // The opponent's fast attack deals this % damage per turn.
        let percent_per_turn = (per_turn(fast.damage) / f64::from(p.stats.hp)) * 100.0;
        let mut factor = libm::pow(
            round_half_up((SWITCH_FARM_DPT_LIMIT - percent_per_turn).max(0.0)),
            2.0,
        );
        // Switch immediately if previously failed to switch before a Charged Move.
        if self.previous == Some(Tactic::SwitchFarm) {
            factor = 0.0;
        }
        if percent_per_turn > SWITCH_FARM_DPT_LIMIT {
            factor = 0.0;
        }
        if per_turn(fast.energy_gain()) < SWITCH_FARM_DPT_LIMIT {
            factor = 0.0;
        }
        let them = &b.players()[1 - self.side];
        if hp_ratio(p) < HALF_HP_RATIO && them.remaining_pokemon(pk) > 1 {
            factor = SWITCH_FARM_LOW_FACTOR;
        }
        if can_counter_switch {
            factor = SWITCH_FARM_LOW_FACTOR;
        }
        if hp_ratio(p) < LOW_HP_RATIO {
            factor = 0.0;
        }
        Ok(factor)
    }

    /// The weight of baiting shields.
    fn bait_weight(&self, b: &Battle, pk: &[Pokemon], m: &Matchup) -> Result<f64, Error> {
        let p = &pk[m.poke];
        let (me, them) = (&b.players()[self.side], &b.players()[1 - self.side]);
        let mut weight = round_half_up((m.both_bait - m.no_bait) / BAIT_SCALE).max(1.0);

        // If this Pokemon's moves are very close in DPE, prefer the shorter energy move.
        if m.both_bait >= 500.0 && p.charged_moves.len() == 2 {
            let m0 = p.charged_moves.get(0).ok_or(Error::MissingMove)?;
            let m1 = p.charged_moves.get(1).ok_or(Error::MissingMove)?;
            if (p.mv(m0).dpe - p.mv(m1).dpe).abs() <= BAIT_DPE_WINDOW {
                weight += BAIT_DPE_BONUS;
            }
        }
        // If behind on shields, bait more.
        if me.shields < them.shields {
            weight += BAIT_SHIELD_BONUS;
        }
        // If this matchup is very bad, consider not baiting.
        if m.overall < BAD_MATCHUP_RATING {
            weight = 1.0;
        }
        // For Skull Bash specifically, prefer not to bait.
        let best = p.best_charged_move.ok_or(Error::MissingMove)?;
        if p.mv(best).id() == "SKULL_BASH" && me.remaining_pokemon(pk) > 1 {
            weight = 0.0;
        }
        // If the Pokemon has very low health, don't bait.
        if hp_ratio(p) < LOW_HP_RATIO && p.energy < LOW_HP_BAIT_ENERGY {
            weight = 0.0;
        }
        Ok(weight)
    }

    /// The weight of farming energy.
    fn farm_weight(&self, b: &Battle, pk: &[Pokemon], m: &Matchup) -> f64 {
        let mut weight = round_half_up((m.farm - FARM_BASE) / FARM_SCALE);
        // Let's farm if we'll win and the opponent is low on energy.
        if pk[m.opponent].energy < FARM_LOW_ENERGY && m.farm > FARM_WIN_RATING {
            weight += FARM_WIN_BONUS;
        }
        // Don't farm against the last Pokemon.
        if b.players()[1 - self.side].remaining_pokemon(pk) < 2 {
            weight = 0.0;
        }
        // Let's make very certain to farm if that looks like a winning strategy.
        if self.has(Strategy::BadDecisionProtection) && weight >= FARM_PROTECT_THRESHOLD {
            weight *= FARM_PROTECT_FACTOR;
        }
        weight
    }

    /// `processStrategy`: the strategy becomes the current one and sets the bait and farm flags that it implies
    /// on the AI's Pokemon in the live battle (not always the one that `evaluate_matchup` evaluated). Switch
    /// Basic changes no flag.
    pub fn process_strategy(&mut self, b: &Battle, pk: &mut [Pokemon], t: Tactic) {
        self.previous = self.current;
        self.current = Some(t);
        let p = &mut pk[b.slot(self.side)];
        match t {
            Tactic::SwitchFarm | Tactic::Farm => p.farm_energy = true,
            Tactic::Default => {
                p.bait_shields = 0;
                p.farm_energy = false;
            }
            Tactic::BaitShields => {
                p.bait_shields = 1;
                p.farm_energy = false;
            }
            Tactic::SwitchBasic => {}
        }
    }
}

/// The matchup that `matchup_options` weighs: the list Pokemon and the average ratings of the scenarios.
struct Matchup {
    poke: usize,
    opponent: usize,
    both_bait: f64,
    no_bait: f64,
    farm: f64,
    /// The average without the farm scenario.
    overall: f64,
}

/// The weight of not baiting when the most powerful charged move of p doesn't threaten shields.
fn harmless_weight(p: &Pokemon) -> Result<Option<f64>, Error> {
    let mut biggest_damage = 0;
    for m in p.charged_moves.iter() {
        biggest_damage = biggest_damage.max(p.mv(m.ok_or(Error::MissingMove)?).damage);
    }
    let harmless = f64::from(biggest_damage) < f64::from(p.hp) * BIGGEST_DAMAGE_HP_RATIO
        && p.boost_move().is_none();
    // biggest_damage >= 1: charged moves have power.
    Ok(harmless.then(|| (f64::from(p.hp) / f64::from(biggest_damage)).ceil()))
}

/// `CalculatePotentialDamage`: the largest damage that one charged move of list Pokemon `attacker` deals to
/// `defender` with the energy. With `stack` the damage counts floor(energy / move energy) times (negative for
/// a negative energy), else once when the energy is enough. No charged moves give 0. The result is an `i64`: a
/// large energy must not overflow. The two Pokemon need not be in the slots of the battle, so it does not use the
/// damage table, which holds the damage between the slots.
pub fn calculate_potential_damage(
    b: &Battle,
    pk: &[Pokemon],
    attacker: usize,
    defender: usize,
    energy: i32,
    stack: bool,
) -> Result<i64, Error> {
    let (a, d) = (&pk[attacker], pk[defender].defender());
    let league = league_of(b, attacker);
    let mut best = 0;
    for (i, m) in a.charged_moves.iter().enumerate() {
        let m = m.ok_or(Error::MissingMove)?;
        let cost = a.mv(m).energy();
        let count = if stack {
            energy.div_euclid(cost)
        } else {
            i32::from(cost <= energy)
        };
        let damage = i64::from(count) * i64::from(a.damage_to(m, &d, &league));
        if i == 0 || damage > best {
            best = damage;
        }
    }
    Ok(best)
}

/// The scenario of a kind, for a caller that reads one.
impl Scenarios {
    pub fn get(&self, kind: ScenarioKind) -> &Scenario {
        match kind {
            ScenarioKind::BothBait => &self.both_bait,
            ScenarioKind::NeitherBait => &self.neither_bait,
            ScenarioKind::NoBait => &self.no_bait,
            ScenarioKind::Farm => &self.farm,
        }
    }
}
