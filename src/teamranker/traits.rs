//! The Pokemon helpers of the Team Builder flow: the moveset string, the traits and the similarity of two
//! Pokemon.

use std::collections::HashMap;

use super::Error;
use crate::damage::{NUM_TYPES, Type, effectiveness};
use crate::gamemaster::RankingEntry;
use crate::pokemon::{Move, Pokemon};

/// `MovesetString`: the short moveset text of a Pokemon: the fast move abbreviation, then "+" before the first
/// and "/" before every further charged move abbreviation (empty slots skipped).
pub fn moveset_string(p: &Pokemon) -> Result<String, Error> {
    let fast = p.fast_move.ok_or(Error::NoFastMove)?;
    let mut s = p.mv(fast).template.abbreviation.clone();
    let mut sep = "+";
    for m in p.charged_moves.iter().flatten() {
        s.push_str(sep);
        s.push_str(&p.mv(m).template.abbreviation);
        sep = "/";
    }
    Ok(s)
}

/// The pro and con trait names of a Pokemon, in the order they are found.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Traits {
    pub pros: Vec<&'static str>,
    pub cons: Vec<&'static str>,
}

// The trait thresholds.
const TURN_MS: f64 = 500.0;
/// Turns of the charged move pressure cycle.
const CYCLE_TURNS: f64 = 30.0;
/// Charged moves in the activation speed average.
const CHARGED_CYCLES: f64 = 2.0;
/// Energy per turn of an energy-driven Pokemon.
const ENERGY_RATE_MIN: f64 = 3.0;
/// Seconds.
const SPAMMY_MAX: f64 = 12.0;
const SLOW_MIN: f64 = 19.0;
/// Milliseconds.
const AGILE_COOLDOWN: i32 = 500;
const CLUMSY_COOLDOWN: i32 = 2000;
const FLEXIBLE_POWER: f64 = 200.0;
const INFLEXIBLE_POWER: f64 = 240.0;
/// The switch or safety ranking score of a dynamic Pokemon.
const SCORE_HIGH: f64 = 90.0;
/// The consistency ranking score of an inconsistent Pokemon.
const CONSISTENCY_LOW: f64 = 75.0;
/// Fast move damage per turn.
const FAST_HIGH: f64 = 4.0;
const FAST_LOW: f64 = 2.0;
/// Charged move power per cycle.
const SHIELD_HIGH: f64 = 210.0;
const SHIELD_LOW: f64 = 150.0;
/// The effectiveness of a resisted type, of a weakness and of a double weakness.
const RESIST_MAX: f64 = 0.9;
const WEAK_MIN: f64 = 1.1;
const DOUBLE_WEAK_MIN: f64 = 2.0;
const MS_PER_SECOND: f64 = 1000.0;

/// A value by battle CP: 500, 2500, 10000, else the default.
fn cp_table<T>(cp: i32, def: T, little: T, ultra: T, master: T) -> T {
    match cp {
        500 => little,
        2500 => ultra,
        10000 => master,
        _ => def,
    }
}

/// `GenerateTraits`: the traits of a Pokemon at the league CP `cp`. `rankings` is the overall ranking file of
/// the format: the last entry of the species gives "Dynamic" and "Inconsistent". The errors: `NoFastMove`, and
/// `NilChargedMove` when the Pokemon has no fastest or best charged move, or when the first of its two charged
/// move slots is empty.
pub fn generate_traits(
    p: &Pokemon,
    cp: i32,
    rankings: Option<&[RankingEntry]>,
) -> Result<Traits, Error> {
    let r = rankings.and_then(|list| list.iter().rfind(|r| r.species_id == p.species_id));
    let fm = p.mv(p.fast_move.ok_or(Error::NoFastMove)?);
    let (Some(fastest), Some(best)) = (p.fastest_charged_move, p.best_charged_move) else {
        return Err(Error::NilChargedMove);
    };
    let cooldown = f64::from(fm.cooldown());
    let gain = f64::from(fm.energy_gain());
    let mut t = Traits::default();

    // Bulkiness.
    let bulk = p.stats.def * f64::from(p.stats.hp) * p.shadow_def_mult;
    let bulk_scale = cp_table(
        cp,
        [12500.0, 14000.0, 17000.0, 23000.0],
        [4000.0, 6000.0, 8000.0, 12000.0],
        [19000.0, 22000.0, 25000.0, 31000.0],
        [27000.0, 30000.0, 35000.0, 39000.0],
    );
    let mut bulk_rating = 0;
    if bulk <= bulk_scale[0] {
        let glass = libm::pow(p.stats.atk * p.shadow_atk_mult, 2.0) > bulk;
        t.cons.push(if glass { "Glass Cannon" } else { "Glassy" });
        bulk_rating = -2;
    } else if bulk <= bulk_scale[1] {
        t.cons.push("Less Bulky");
        bulk_rating = -1;
    } else if bulk >= bulk_scale[3] {
        t.pros.push("Extremely Bulky");
        bulk_rating = 2;
    } else if bulk >= bulk_scale[2] {
        t.pros.push("Bulky");
        bulk_rating = 1;
    }

    // The charged move activation speed in seconds (the average over two cycles).
    let fastest_energy = f64::from(p.mv(fastest).energy());
    let activation =
        ((fastest_energy * CHARGED_CYCLES) / gain).ceil() * cooldown * (1.0 / MS_PER_SECOND);
    if activation <= SPAMMY_MAX {
        t.pros.push("Spammy");
    } else if activation >= SLOW_MIN {
        t.cons.push("Slow");
    }

    // The fast move duration.
    if fm.cooldown() == AGILE_COOLDOWN {
        t.pros.push("Agile");
    } else if fm.cooldown() >= CLUMSY_COOLDOWN {
        t.cons.push("Clumsy");
    }

    // The power of a charged move per cycle against a typical defense.
    let target_def = cp_table(cp, 120.0, 75.0, 150.0, 170.0);
    let charged_pressure = |m: &Move, eff: f64| {
        let power =
            (f64::from(m.power()) * m.stab * p.shadow_atk_mult * eff) * (p.stats.atk / target_def);
        let speed = (f64::from(m.energy()) / gain).ceil() * (cooldown / TURN_MS);
        power * (CYCLE_TURNS / speed)
    };

    // The charged move coverage.
    let mut average_power = 0.0;
    let (mut resisting, mut super_effective) = (0, 0);
    for defender in &Type::ALL[..NUM_TYPES] {
        let (mut power, mut best_eff) = (0.0f64, 0.0f64);
        for m in p.charged_moves.iter().flatten() {
            let m = p.mv(m);
            let eff = effectiveness(m.move_type(), [*defender, Type::None]);
            power = power.max(charged_pressure(m, eff));
            best_eff = best_eff.max(eff);
        }
        average_power += power;
        if best_eff < 1.0 {
            resisting += 1;
        } else if best_eff > 1.0 {
            super_effective += 1;
        }
    }
    average_power /= NUM_TYPES as f64;

    let mut inflexible = false;
    if resisting == 0 && super_effective >= 5 && average_power >= FLEXIBLE_POWER {
        t.pros.push("Flexible");
    } else if resisting >= 2 && average_power <= INFLEXIBLE_POWER && p.species_id != "mew" {
        t.cons.push("Inflexible");
        inflexible = true;
    }

    // One charged move, or two of the same type.
    let cms = p.charged_moves;
    let mut one_move = cms.len() < 2 || cms.get(1).is_none();
    if !one_move && cms.len() == 2 {
        let (a, b) = (
            cms.get(0).ok_or(Error::NilChargedMove)?,
            cms.get(1).unwrap(),
        );
        one_move = p.mv(a).move_type() == p.mv(b).move_type();
    }
    if one_move && !inflexible {
        t.cons.push("Inflexible");
    }

    let energy_driven = gain / cooldown >= ENERGY_RATE_MIN / TURN_MS;

    // The switch and safety scores.
    if let Some(r) = r {
        let high = |i: usize| r.scores.get(i).is_some_and(|&s| s >= SCORE_HIGH);
        if (high(2) || high(3)) && energy_driven {
            t.pros.push("Dynamic");
        }
    }

    // The fast move pressure.
    let dpt = ((f64::from(fm.power()) * fm.stab * p.shadow_atk_mult) * (p.stats.atk / target_def))
        / (cooldown / TURN_MS);
    if dpt >= FAST_HIGH {
        t.pros.push("Fast Move Pressure");
    } else if dpt <= FAST_LOW {
        t.cons.push("Low Fast Move Pressure");
    }

    // The charged move and shield pressure.
    let shield_pressure = charged_pressure(p.mv(best), 1.0);
    if shield_pressure >= SHIELD_HIGH || p.species_id == "aegislash_shield" {
        t.pros.push("Shield Pressure");
    } else if shield_pressure <= SHIELD_LOW {
        t.cons.push("Low Shield Pressure");
    }

    // The defensive typing.
    let (mut resistances, mut weaknesses, mut double_weaknesses) = (0, 0, 0);
    for &e in &p.type_eff {
        if e < RESIST_MAX {
            resistances += 1;
        } else if e > WEAK_MIN {
            weaknesses += 1;
            if e > DOUBLE_WEAK_MIN {
                double_weaknesses += 1;
            }
        }
    }
    if resistances >= 6 && weaknesses < resistances && bulk_rating >= 0 {
        t.pros.push("Defensive");
    } else if weaknesses >= 5 && weaknesses > resistances {
        t.cons.push("Vulnerable");
    }
    if double_weaknesses > 0 {
        t.cons.push("Volatile");
    }

    // The move archetypes.
    let has_any = |ids: &[&str]| ids.iter().any(|id| p.has_move(id));
    if has_any(&[
        "OCTAZOOKA",
        "LEAF_TORNADO",
        "MIRROR_SHOT",
        "MUDDY_WATER",
        "TRI_ATTACK",
    ]) {
        t.cons.push("Chaotic");
    }
    if has_any(&["POWER_UP_PUNCH", "FLAME_CHARGE", "FELL_STINGER"]) {
        t.pros.push("Momentum");
    }
    let self_debuffing = p
        .charged_moves
        .iter()
        .flatten()
        .any(|m| p.mv(m).self_debuffing);
    // Only energy-driven Pokemon are technical.
    let technical_moves = has_any(&[
        "BUBBLE_BEAM",
        "ICY_WIND",
        "LUNGE",
        "SAND_TOMB",
        "ACID_SPRAY",
    ]);
    if (technical_moves || self_debuffing || p.form_change.is_some()) && energy_driven {
        t.cons.push("Technical");
    }

    // The consistency.
    if let Some(r) = r
        && r.scores.get(5).is_some_and(|&c| c <= CONSISTENCY_LOW)
    {
        t.cons.push("Inconsistent");
    }
    Ok(t)
}

// The similarity points.
/// Per shared type.
const SIM_TYPE: f64 = 400.0;
const SIM_FAST_MOVE: f64 = 350.0;
/// Per shared charged move.
const SIM_CHARGED_MOVE: f64 = 200.0;
/// Per shared pro trait, with extra points for a shared "Bulky" and "Extremely Bulky".
const SIM_PRO: f64 = 100.0;
const SIM_BULKY: f64 = 150.0;
const SIM_EXTREMELY_BULKY: f64 = 350.0;
/// "Bulky" next to "Extremely Bulky", "Less Bulky" next to "Glass Cannon".
const SIM_BULK_NEAR: f64 = 25.0;
/// Per shared con trait.
const SIM_CON: f64 = 50.0;
/// The exponent of the overall ranking score factor.
const SIM_OVERALL_EXP: f64 = 1.5;

/// `Similarity`: how similar two Pokemon are. It stores the traits it generates for each compared Pokemon (by
/// list index), which the caller can pass back to a later comparison.
#[derive(Clone, Debug, Default)]
pub struct Similarity {
    traits: HashMap<usize, Traits>,
}

impl Similarity {
    /// The traits stored for list Pokemon i by an earlier `calculate`.
    pub fn traits(&self, i: usize) -> Option<&Traits> {
        self.traits.get(&i)
    }

    /// `Calculate`: how similar list Pokemon p is to `own` (shared types, fast move, charged moves and traits).
    /// `traits` are the traits that p's traits are compared with; `None` generates the traits of `own`. The
    /// traits of p are stored. It is -1 when p and `own` are the same species (shadow or not). With
    /// `factor_ranking`, a p with an overall ranking score is weighted by score^1.5. `cp` and `rankings` are
    /// those of `generate_traits`.
    #[allow(clippy::too_many_arguments)]
    pub fn calculate(
        &mut self,
        own: &Pokemon,
        pk: &[Pokemon],
        p: usize,
        traits: Option<&Traits>,
        factor_ranking: bool,
        cp: i32,
        rankings: Option<&[RankingEntry]>,
    ) -> Result<f64, Error> {
        let q = &pk[p];
        if q.species_id.replacen("_shadow", "", 1) == own.species_id.replacen("_shadow", "", 1) {
            return Ok(-1.0);
        }
        let mut score = 0.0;
        for &t in &q.types {
            if (own.types[0] == t || own.types[1] == t) && t != Type::None {
                score += SIM_TYPE;
            }
        }
        let (Some(qf), Some(of)) = (q.fast_move, own.fast_move) else {
            return Err(Error::NoFastMove);
        };
        if q.mv(qf).id() == own.mv(of).id() {
            score += SIM_FAST_MOVE;
        }
        for qm in q.charged_moves.iter().flatten() {
            for om in own.charged_moves.iter().flatten() {
                if q.mv(qm).id() == own.mv(om).id() {
                    score += SIM_CHARGED_MOVE;
                }
            }
        }

        let own_traits;
        let traits = match traits {
            Some(t) => t,
            None => {
                own_traits = generate_traits(own, cp, rankings)?;
                &own_traits
            }
        };
        let pt = generate_traits(q, cp, rankings)?;
        for &a in &pt.pros {
            for &b in &traits.pros {
                if a == b {
                    score += SIM_PRO;
                    if a == "Bulky" {
                        score += SIM_BULKY;
                    }
                    if a == "Extremely Bulky" {
                        score += SIM_EXTREMELY_BULKY;
                    }
                }
                if (a, b) == ("Bulky", "Extremely Bulky") || (a, b) == ("Extremely Bulky", "Bulky")
                {
                    score += SIM_BULK_NEAR;
                }
            }
        }
        for &a in &pt.cons {
            for &b in &traits.cons {
                if a == b {
                    score += SIM_CON;
                }
                if (a, b) == ("Less Bulky", "Glass Cannon")
                    || (a, b) == ("Glass Cannon", "Less Bulky")
                {
                    score += SIM_BULK_NEAR;
                }
            }
        }
        self.traits.insert(p, pt);
        if q.overall != 0.0 && factor_ranking {
            score *= libm::pow(q.overall, SIM_OVERALL_EXP);
        }
        Ok(score)
    }
}
