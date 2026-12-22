//! The decisions of the AI in a live battle: `decide_switch`, `decide_shield` and
//! `decide_action`.

use super::{
    Ai, Error, ScenarioKind, Strategy, Tactic, calculate_potential_damage, hp_ratio, round_half_up,
};
use crate::battle::{ActionKind, Battle, ChargedMove, Weighted, choose_option, decide_action};
use crate::pokemon::{MoveId, Pokemon};

// The tunables of decide_switch.
const SWITCH_WIN_RATING: f64 = 500.0;
/// The opponent's switch timer (ms) above which the hard counter is favored.
const SWITCH_LOCKED_TIMER: i32 = 10;
const SWITCH_HARD_COUNTER_AVG: f64 = 250.0;
const SWITCH_SOFT_COUNTER_AVG: f64 = 1000.0;
const SWITCH_LOSING_SCALE: f64 = 20.0;
const SWITCH_WEIGHT_POWER: f64 = 4.0;
const SWITCH_PROTECT_FACTOR: f64 = 4.0;

// The tunables of decide_shield.
const SHIELD_BASE_WEIGHT: f64 = 4.0;
const SHIELD_MAX_LEVEL: i32 = 3;
const SHIELD_LEVEL_SCALE: i32 = 2;
const SHIELD_MINIMUM_ENERGY: i32 = 100;
const SHIELD_LOW_HP_ATTACKER: f64 = 0.25;
const SHIELD_LOW_HP_BONUS: f64 = 8.0;
const SHIELD_ACID_SPRAY_BONUS: f64 = 12.0;
const SHIELD_LAST_KO_BONUS: f64 = 4.0;
const SHIELD_WEAKER_MOVE_BONUS: f64 = 20.0;
const SHIELD_DAMAGE_SCALE: f64 = 10.0;
const SHIELD_HIGH_DAMAGE: f64 = 5.0;
const SHIELD_HIGH_DAMAGE_OFFSET: f64 = 3.0;
const SHIELD_LOW_DAMAGE_OFFSET: f64 = 8.0;
const SHIELD_LOW_DAMAGE_SCALE: f64 = 2.0;
const SHIELD_HARD_HIT: f64 = 6.0;
const SHIELD_FAST_MOVE_COUNT: i32 = 2;
const SHIELD_RATING_PIVOT: f64 = 400.0;
const SHIELD_RATING_PIVOT_LOW_HP: f64 = 500.0;
const SHIELD_LOW_HP_DEFENDER: f64 = 0.35;
const SHIELD_LOCKED_FACTOR: f64 = 2.0;
const SHIELD_MONKEY_BONUS: f64 = 4.0;
const SHIELD_MONKEY_DAMAGE: f64 = 2.0;
const SHIELD_BIG_MOVE_RATIO: f64 = 0.8;
const SHIELD_ADVANCED_BONUS: f64 = 4.0;
const SHIELD_LAST_FACTOR: f64 = 2.0;
const SHIELD_LAST_NO_DIVISOR: f64 = 4.0;
const SHIELD_PROTECT_RATIO: f64 = 4.0;

// The tunables of decide_action.
const SWITCH_FARM_THREAT_RATIO: f64 = 0.14;
const SWITCH_FARM_LOW_HP_RATIO: f64 = 0.2;
const OVERFARM_RATING: f64 = 450.0;
const OVERFARM_BASE_CHANCE: f64 = 2.0;
const OVERFARM_ENERGY_PIVOT: i32 = 50;
const OVERFARM_ENERGY_SCALE: f64 = 10.0;
const OVERFARM_THREAT_RATIO: f64 = 0.15;
const OVERFARM_ENERGY_CAP: i32 = 100;
const OVERFARM_LOW_HP_RATIO: f64 = 0.2;
const OVERFARM_NO_CHANCE: f64 = -1.0;

/// A switch weight before and after exponentiation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchPower {
    pub base: f64,
    pub power: f64,
}

/// The weight of a bench Pokemon whose NO_BAIT scenario against the opponent has `average`: dramatically
/// scaled by winning or losing; a win favors the hard counter when the opponent is switch locked (`locked`),
/// else the softer counter. At least 1.
pub fn switch_weight(average: f64, locked: bool) -> (f64, SwitchPower) {
    let (base, scale) = if average < SWITCH_WIN_RATING {
        (average / 100.0, SWITCH_LOSING_SCALE)
    } else if locked {
        ((average - SWITCH_HARD_COUNTER_AVG) / 100.0, 1.0)
    } else {
        ((SWITCH_SOFT_COUNTER_AVG - average) / 100.0, 1.0)
    };
    let power = libm::pow(base, SWITCH_WEIGHT_POWER);
    let weight = if average < SWITCH_WIN_RATING {
        round_half_up(power / scale)
    } else {
        round_half_up(power)
    };
    (weight.max(1.0), SwitchPower { base, power })
}

/// The charged move that an AI expects from the attacker.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveGuess {
    /// The charged moves that the attacker can use with its guessed energy, by damage (descending, stable).
    pub moves: Vec<MoveId>,
    /// The weight of each move. The name of an option is its index in `moves`.
    pub options: Vec<Weighted<usize>>,
}

impl Ai<'_> {
    /// `DecideSwitch`: the team index of the Pokemon to switch to. Each living bench Pokemon gets a weight from
    /// its NO_BAIT scenario against the opponent; BAD_DECISION_PROTECTION drops a clearly worse second choice;
    /// then one draw picks.
    pub fn decide_switch(&mut self, b: &mut Battle, pk: &mut [Pokemon]) -> Result<usize, Error> {
        let mut options = self.switch_options(b, pk)?;
        if self.has(Strategy::BadDecisionProtection) {
            protect_switch_options(&mut options);
        }
        if options.is_empty() {
            return Err(Error::NoOptions);
        }
        Ok(choose_option(b.random(), &options).name)
    }

    /// The weighted bench Pokemon of `decide_switch` (name = team index).
    pub fn switch_options(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
    ) -> Result<Vec<Weighted<usize>>, Error> {
        let (poke, opponent) = (b.slot(self.side), b.slot(1 - self.side));
        let mut options = Vec::with_capacity(5);
        for n in 0..b.players()[self.side].team.len() {
            let p = b.players()[self.side].team[n];
            if pk[p].hp <= 0 || p == poke {
                continue;
            }
            let average = self
                .run_scenario(b, pk, ScenarioKind::NoBait, p, opponent)?
                .average;
            let locked = b.players()[pk[opponent].index].switch_timer > SWITCH_LOCKED_TIMER
                || pk[poke].hp <= 0;
            options.push(Weighted {
                name: n,
                weight: switch_weight(average, locked).0,
            });
        }
        Ok(options)
    }

    /// `DecideShield`: whether the AI shields a charged move of list Pokemon `attacker` against `defender`.
    /// It runs the NO_BAIT scenario of the defender, guesses the attacker's energy (one draw) and move (one
    /// draw), weighs yes and no like a player would, and picks (one draw). The AI guesses the move, so it does
    /// not read the move that the attacker uses.
    pub fn decide_shield(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
        attacker: usize,
        defender: usize,
    ) -> Result<bool, Error> {
        let options = self.shield_options(b, pk, attacker, defender)?;
        Ok(choose_option(b.random(), &options).name)
    }

    /// The weighted yes and no of `decide_shield`.
    pub fn shield_options(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
        attacker: usize,
        defender: usize,
    ) -> Result<[Weighted<bool>; 2], Error> {
        // First, how hot are we looking in this current matchup?
        let current_rating = self
            .run_scenario(b, pk, ScenarioKind::NoBait, defender, attacker)?
            .average;

        let guess = self.move_guess(b, pk, attacker, defender)?;
        if guess.options.is_empty() {
            return Err(Error::NoOptions);
        }
        let m = guess.moves[choose_option(b.random(), &guess.options).name]; // The guessed move of the attacker.

        let player = &b.players()[self.side];
        let remaining = player.remaining_pokemon(pk);
        let (a, d) = (&pk[attacker], &pk[defender]);
        // Lower difficulties will make more random choices.
        let level_weight = SHIELD_BASE_WEIGHT
            + f64::from((SHIELD_MAX_LEVEL - self.level as i32) * SHIELD_LEVEL_SCALE);
        let (mut yes_weight, mut no_weight) = (level_weight, level_weight);

        // Will this attack hurt?
        let move_damage = a.mv(m).damage;
        let damage_weight = round_half_up(
            (f64::from(move_damage) / f64::from(d.hp).max(f64::from(d.stats.hp) / 2.0))
                * SHIELD_DAMAGE_SCALE,
        )
        .min(SHIELD_DAMAGE_SCALE);
        let fast_move_damage = a.mv(a.fast_move.ok_or(Error::MissingMove)?).damage;

        // Prefer shielding high damage moves over low damage moves.
        if damage_weight >= SHIELD_HIGH_DAMAGE {
            yes_weight +=
                (damage_weight - SHIELD_HIGH_DAMAGE_OFFSET) * f64::from(player.shields + 1);
        } else {
            no_weight += (SHIELD_LOW_DAMAGE_OFFSET - damage_weight) * SHIELD_LOW_DAMAGE_SCALE;
        }

        // Prefer to shield hard hitting or knockout moves in good matchups over bad matchups.
        if damage_weight >= SHIELD_HARD_HIT
            || move_damage + fast_move_damage * SHIELD_FAST_MOVE_COUNT >= d.hp
        {
            if remaining > 1 {
                let (mut yes_rating, mut no_rating) = (
                    current_rating - SHIELD_RATING_PIVOT,
                    SHIELD_RATING_PIVOT - current_rating,
                );
                if hp_ratio(d) < SHIELD_LOW_HP_DEFENDER {
                    yes_rating = current_rating - SHIELD_RATING_PIVOT_LOW_HP;
                    no_rating = SHIELD_RATING_PIVOT_LOW_HP - current_rating;
                }
                // If we're locked in, prefer to shield good matchups and let bad matchups go.
                if player.switch_timer > 0 && remaining > 1 {
                    yes_rating *= SHIELD_LOCKED_FACTOR;
                    no_rating *= SHIELD_LOCKED_FACTOR;
                }
                yes_weight += round_half_up((yes_rating / 100.0) * damage_weight);
                no_weight +=
                    round_half_up((no_rating / 100.0) * (SHIELD_DAMAGE_SCALE - damage_weight));
            } else {
                yes_weight += damage_weight;
                no_weight -= damage_weight;
            }
        }

        // Monkey see, monkey do.
        if a.shields_used > 0
            && damage_weight > SHIELD_MONKEY_DAMAGE
            && !self.has(Strategy::AdvancedShielding)
        {
            yes_weight += SHIELD_MONKEY_BONUS;
        }

        // Is this Pokemon close to a move that will faint or seriously injure the attacker? The condition reads
        // the damage of the guessed move; each charged move of the defender gives only its turns away.
        for dm in d.charged_moves.iter() {
            let dm = d.mv(dm.ok_or(Error::MissingMove)?);
            let fast = d.mv(d.fast_move.ok_or(Error::MissingMove)?);
            let turns_away = (f64::from(dm.energy() - d.energy) / f64::from(fast.energy_gain()))
                .ceil()
                * (f64::from(fast.cooldown()) / 500.0);
            if (move_damage >= a.hp
                || f64::from(move_damage) >= f64::from(d.stats.hp) * SHIELD_BIG_MOVE_RATIO)
                && turns_away <= 1.0
                && self.has(Strategy::AdvancedShielding)
            {
                yes_weight += SHIELD_ADVANCED_BONUS;
            }
        }

        // Preserve shield advantage where possible.
        if remaining > 1 && a.starting_shields >= d.starting_shields && d.shields_used > 0 {
            yes_weight = round_half_up(yes_weight / 2.0);
        }

        // Is this the last Pokemon remaining? If so, protect it at all costs.
        if remaining == 1 {
            yes_weight *= SHIELD_LAST_FACTOR;
            no_weight = round_half_up(no_weight / SHIELD_LAST_NO_DIVISOR);
        }

        // If one of these options is significantly more weighted than the other, make it the only option.
        if self.has(Strategy::BadDecisionProtection) {
            if ratio_at_least(yes_weight, no_weight, SHIELD_PROTECT_RATIO) {
                no_weight = 0.0;
            } else if ratio_at_least(no_weight, yes_weight, SHIELD_PROTECT_RATIO) {
                yes_weight = 0.0;
            }
        }
        Ok([
            Weighted {
                name: true,
                weight: yes_weight,
            },
            Weighted {
                name: false,
                weight: no_weight,
            },
        ])
    }

    /// The move guess of `decide_shield`: the guessed energy of the attacker (one draw), the charged moves that
    /// it affords sorted by damage (descending, stable), and their weighted options (name = index into the
    /// moves).
    pub fn move_guess(
        &self,
        b: &mut Battle,
        pk: &[Pokemon],
        attacker: usize,
        defender: usize,
    ) -> Result<MoveGuess, Error> {
        // In i64: a large range of an archetype file must not overflow.
        let range = i64::from(self.props.energy_guess_range);
        let estimate = i64::from(pk[attacker].energy)
            + (b.random() * (range * 2) as f64).floor() as i64
            - range;
        let player = &b.players()[self.side];
        let (a, d) = (&pk[attacker], &pk[defender]);

        // Don't allow the AI to guess less energy than the opponent's fastest move.
        let mut minimum_energy = SHIELD_MINIMUM_ENERGY;
        for m in a.charged_moves.iter() {
            minimum_energy = minimum_energy.min(a.mv(m.ok_or(Error::MissingMove)?).energy());
        }
        // Want to make sure at least one valid move can be guessed.
        let estimate = estimate.max(i64::from(minimum_energy));
        let mut moves: Vec<MoveId> = a
            .charged_moves
            .iter()
            .flatten()
            .filter(|&m| estimate >= i64::from(a.mv(m).energy()))
            .collect();
        // Sort moves by damage.
        moves.sort_by_key(|&m| std::cmp::Reverse(a.mv(m).damage));

        let remaining = player.remaining_pokemon(pk);
        let mut options: Vec<Weighted<usize>> = Vec::with_capacity(moves.len());
        for (i, &m) in moves.iter().enumerate() {
            let mv = a.mv(m);
            let mut weight = 1.0;
            // Is the opponent low on HP? Probably the higher damage move.
            if i == 0 && hp_ratio(a) <= SHIELD_LOW_HP_ATTACKER {
                weight += SHIELD_LOW_HP_BONUS;
                if mv.name() == "Acid Spray" {
                    weight += SHIELD_ACID_SPRAY_BONUS;
                }
            }
            // Be more cautious when you have more shields.
            if i == 0 {
                weight += f64::from(player.shields);
            }
            // Am I the last Pokemon and will this move faint me? Better protect myself.
            if remaining == 1 && mv.damage >= d.hp {
                weight += SHIELD_LAST_KO_BONUS;
            }
            // Is this move lower damage and higher energy? Definitely the other one, then.
            let first = a.mv(moves[0]);
            if i == 1
                && mv.damage < first.damage
                && mv.energy() >= first.energy()
                && mv.name() != "Acid Spray"
            {
                options[0].weight += SHIELD_WEAKER_MOVE_BONUS;
            }
            options.push(Weighted { name: i, weight });
        }
        Ok(MoveGuess { moves, options })
    }

    /// `DecideAction`: the action of the AI's Pokemon this turn. It attaches the Pokemon to the live battle
    /// again (the scenario battles leave it on the last scenario battle), stops farming against a lethal
    /// charged move, switches for the switch strategies (with `decide_switch`), may overfarm one more fast move
    /// (one draw), and otherwise returns the decision of the battle logic. `None` is "use the fast move".
    pub fn decide_action(
        &mut self,
        b: &mut Battle,
        pk: &mut [Pokemon],
        turn: i32,
    ) -> Result<Option<ActionKind>, Error> {
        let (poke, opponent) = (b.slot(self.side), b.slot(1 - self.side));
        b.attach(pk, poke);
        let arena = b.arena(pk, poke);
        pk[poke].reset_moves(&arena);
        if self.current.is_none() {
            return Err(Error::NoStrategy);
        }
        let (p, o) = (&pk[poke], &pk[opponent]);
        let poke_cooldown = p.mv(p.fast_move.ok_or(Error::MissingMove)?).cooldown();
        let of = o.mv(o.fast_move.ok_or(Error::MissingMove)?);
        let (opp_cooldown, opp_gain) = (of.cooldown(), of.energy_gain());

        // How much potential damage will they have after one more Fast Move?
        let mut extra_fast_moves = (poke_cooldown - pk[opponent].cooldown).div_euclid(opp_cooldown);
        // Give some extra room for overfarming.
        if !self.current.is_some_and(Tactic::is_switch) {
            extra_fast_moves += 1;
        }
        if pk[opponent].cooldown > 0 && pk[opponent].cooldown < poke_cooldown {
            extra_fast_moves = extra_fast_moves.max(1);
        }
        let future_energy = pk[opponent].energy + extra_fast_moves * opp_gain;
        let future_damage = calculate_potential_damage(b, pk, opponent, poke, future_energy, true)?;
        let threat = |pk: &[Pokemon], ratio: f64| {
            future_damage >= i64::from(pk[poke].hp)
                || future_damage as f64 >= f64::from(pk[poke].stats.hp) * ratio
        };

        // Stop farming if they're about to get a lethal Charged Move. The previous strategy becomes DEFAULT too.
        if future_damage >= i64::from(pk[poke].hp) && self.current == Some(Tactic::Farm) {
            self.current = Some(Tactic::Default);
            self.process_strategy(b, pk, Tactic::Default);
        }
        let current = self.current.expect("a strategy");

        let mut action = None;
        if current.is_switch() && b.players()[self.side].switch_timer == 0 {
            let mut perform = current == Tactic::SwitchBasic
                && turn - self.turn_last_evaluated >= self.props.reaction_time;
            // Check to see if the opposing Pokemon is close to a damaging Charged Move.
            if current == Tactic::SwitchFarm
                && (threat(pk, SWITCH_FARM_THREAT_RATIO)
                    || hp_ratio(&pk[poke]) < SWITCH_FARM_LOW_HP_RATIO)
            {
                perform = true;
            }
            if perform {
                // Determine a Pokemon to switch to.
                action = Some(ActionKind::Switch(self.decide_switch(b, pk)?));
            }
        }

        // Potentially farm more energy than needed.
        let no_bait = self.scenarios.as_ref().map_or(0.0, |s| s.no_bait.average);
        if self.has(Strategy::Overfarm) && no_bait > OVERFARM_RATING && !current.is_switch() {
            let opponent_player = &b.players()[pk[opponent].index];
            if opponent_player.remaining_pokemon(pk) > 1 {
                // Be likely to overfarm if the opponent is low on energy.
                let p = &pk[poke];
                let mut chance = OVERFARM_BASE_CHANCE
                    + round_half_up(
                        f64::from(OVERFARM_ENERGY_PIVOT - pk[opponent].energy)
                            / OVERFARM_ENERGY_SCALE,
                    );
                if threat(pk, OVERFARM_THREAT_RATIO) {
                    chance = OVERFARM_NO_CHANCE;
                }
                if p.energy == OVERFARM_ENERGY_CAP {
                    chance = OVERFARM_NO_CHANCE;
                }
                // Don't overfarm with Power-Up Punch or Acid Spray.
                for m in p.charged_moves.iter() {
                    let name = p.mv(m.ok_or(Error::MissingMove)?).name();
                    if name == "Power-Up Punch" || name == "Acid Spray" {
                        chance = OVERFARM_NO_CHANCE;
                    }
                }
                // Don't overfarm if this Pokemon has extremely low HP.
                if hp_ratio(p) < OVERFARM_LOW_HP_RATIO {
                    chance = OVERFARM_NO_CHANCE;
                }
                // Perform overfarm.
                if (b.random() * chance).floor() > 0.0 {
                    action = Some(ActionKind::Fast);
                }
            }
        }

        let arena = b.arena(pk, poke);
        pk[poke].reset_moves(&arena);
        if action.is_none() {
            action = decide_action(b, pk, poke, opponent).map(|m| {
                let slot = pk[poke]
                    .charged_moves
                    .iter()
                    .position(|c| c == Some(m))
                    .expect("the battle logic decides a selected charged move");
                ActionKind::Charged(ChargedMove::Slot(slot))
            });
        }
        Ok(action)
    }
}

/// `protectSwitchOptions`: the options sorted by weight (descending, stable); the second one is dropped when the
/// first weight is more than 4 times the second.
pub fn protect_switch_options(options: &mut Vec<Weighted<usize>>) {
    options.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    if options.len() > 1 && options[0].weight > options[1].weight * SWITCH_PROTECT_FACTOR {
        options.remove(1);
    }
}

/// `ratioAtLeast`: a / b >= r for r > 0. Over b = 0, a positive a is above every ratio and a = 0 has no ratio.
fn ratio_at_least(a: f64, b: f64, r: f64) -> bool {
    if b == 0.0 { a > 0.0 } else { a / b >= r }
}
