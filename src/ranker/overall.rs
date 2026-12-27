//! Overall and consistency rankings.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::Error;
use super::output::{MatchupOut, MovesOut, Moveset, RankEntry};
use super::score::max_nan;
use crate::gamemaster::{DEFAULT_LEVEL_CAP, GameMaster, OverrideEntry, OverrideSet};
use crate::order::cmp_f64;
use crate::pokemon::{Arena, MoveSlot, MoveUse, Pokemon, calculate_consistency, select_move};
use crate::roster::first_by_species;

/// The five scenario rankings the overall ranking reads, in its order.
pub const OVERALL_CATEGORIES: [&str; 5] = ["leads", "closers", "switches", "chargers", "attackers"];

/// The weighted geometric mean of the top four scores (12, 6, 4, 2) and consistency (2).
const OVERALL_ROOT: f64 = 26.0;
/// Attackers and consistency at most 75.
const OVERALL_LOW_CUTOFF: f64 = 75.0;
const OVERALL_LOW_EXP: f64 = 14.0;
const OVERALL_LOW_ROOT: f64 = 16.0;
/// With an editor score: 25% the computed score, 75% the editor score.
const OVERALL_EDITOR_OWN: f64 = 0.25;
const OVERALL_EDITOR_WT: f64 = 0.75;

/// One row of the overall or consistency file: the leads entry with the scores, the editor fields and the
/// stats.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverallEntry<'gm> {
    pub species_id: String,
    pub species_name: String,
    pub rating: i32,
    pub matchups: Vec<MatchupOut>,
    pub counters: Vec<MatchupOut>,
    pub moves: MovesOut<'gm>,
    pub moveset: Moveset,
    /// The overall score (the consistency in the consistency file), one decimal.
    pub score: f64,
    /// Leads, closers, switches, chargers, attackers, consistency; the overall file only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scores: Option<[Option<f64>; 6]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor_notes: Option<String>,
    pub stats: OverallStats,
}

/// The stats of a row: the stat product, attack and defense with one decimal, and HP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct OverallStats {
    pub product: i32,
    pub atk: f64,
    pub def: f64,
    pub hp: i32,
}

/// The overall ranking and the consistency ranking.
#[derive(Clone, Debug)]
pub struct OverallResult<'gm> {
    pub overall: Vec<OverallEntry<'gm>>,
    pub consistency: Vec<OverallEntry<'gm>>,
}

/// `BuildOverall`: the overall and consistency rankings of a cup and CP from its five scenario rankings (in
/// `OVERALL_CATEGORIES` order). Each ranking is sorted by species name and the rows are paired by position;
/// the overall score is a weighted geometric mean of the scenario scores and the moveset's consistency,
/// blended with the editor score of the last override set of the cup and CP. The overall file is ordered by
/// the overall score, high first (stable: rows of one score keep their species name order); the consistency
/// file is the same rows ordered by consistency (ties in overall order).
pub fn build_overall<'gm>(
    gm: &'gm GameMaster,
    cup_name: &str,
    cp: i32,
    categories: [&[RankEntry<'gm>]; 5],
    overrides: &[OverrideSet],
) -> Result<OverallResult<'gm>, Error> {
    let cup = gm
        .cup_by_name(cup_name)
        .ok_or_else(|| Error::UnknownCup(cup_name.to_string()))?;
    let arena = Arena::new(cp, cup.own_level_cap().unwrap_or(DEFAULT_LEVEL_CAP));
    let set = (overrides.iter())
        .rfind(|o| o.league == cp && o.cup == cup.name)
        .map_or(&[][..], |o| o.pokemon.as_slice());
    let cup_overrides = first_by_species(set, |e| e.species_id.as_str());

    let (rows, scores) = merge_categories(categories)?;
    let mut built = Vec::with_capacity(rows.len());
    for (row, s) in rows.into_iter().zip(scores) {
        built.push(final_overall(gm, &arena, &cup_overrides, row, s)?);
    }

    // The overall file, best to worst.
    built.sort_by(|a, b| cmp_f64(b.0.score, a.0.score));
    // The consistency file: the same rows, scored and ordered by consistency, without the scores list.
    let mut consistency: Vec<OverallEntry> = built
        .iter()
        .map(|(e, c)| OverallEntry {
            score: *c,
            scores: None,
            ..e.clone()
        })
        .collect();
    consistency.sort_by(|a, b| cmp_f64(b.score, a.score));
    Ok(OverallResult {
        overall: built.into_iter().map(|(e, _)| e).collect(),
        consistency,
    })
}

/// The rows of the overall file and the five scenario scores of each.
type Merged<'gm> = (Vec<OverallEntry<'gm>>, Vec<[Option<f64>; 5]>);

/// `mergeCategories`: sorts each ranking by species name, takes the leads entries as the rows and pairs the
/// five rankings' scores by position. The move usage of each row is sorted by move id (descending), then by
/// uses (high to low, stable; a usage without a value counts as 0).
fn merge_categories<'gm>(cats: [&[RankEntry<'gm>]; 5]) -> Result<Merged<'gm>, Error> {
    let mut rows = Vec::new();
    let mut scores: Vec<[Option<f64>; 5]> = Vec::new();
    for (i, cat) in cats.iter().enumerate() {
        if i > 0 && cat.len() != rows.len() {
            return Err(Error::OverallLength(
                OVERALL_CATEGORIES[i],
                cat.len(),
                rows.len(),
            ));
        }
        let mut sorted: Vec<&RankEntry> = cat.iter().collect();
        sorted.sort_by(|a, b| a.species_name.cmp(&b.species_name));
        if i == 0 {
            rows = sorted.iter().map(|e| row_of(e)).collect();
            scores = vec![[None; 5]; sorted.len()];
        }
        for (n, e) in sorted.iter().enumerate() {
            scores[n][i] = e.score;
        }
    }
    Ok((rows, scores))
}

/// A row of the overall file from a leads entry, before its scores.
fn row_of<'gm>(e: &RankEntry<'gm>) -> OverallEntry<'gm> {
    let sorted = |list: &[MoveUse<'gm>]| {
        let mut l = list.to_vec();
        l.sort_by(|a, b| b.move_id.cmp(a.move_id));
        l.sort_by(|a, b| cmp_f64(b.uses.unwrap_or(0.0), a.uses.unwrap_or(0.0)));
        l
    };
    OverallEntry {
        species_id: e.species_id.clone(),
        species_name: e.species_name.clone(),
        rating: e.rating,
        matchups: e.matchups.clone(),
        counters: e.counters.clone(),
        moves: MovesOut {
            fast: sorted(&e.moves.fast),
            charged: sorted(&e.moves.charged),
            extra: sorted(&e.moves.extra),
        },
        moveset: e.moveset.clone(),
        score: 0.0,
        scores: None,
        editor_score: None,
        editor_notes: None,
        stats: OverallStats::default(),
    }
}

/// `finalOverall`: the overall score, the consistency and the stats of one row (a new Pokemon with the row's
/// moveset, its consistency, the overall formula, the editor blend, the rounding to one decimal). Returns the
/// row and its consistency.
fn final_overall<'gm>(
    gm: &'gm GameMaster,
    arena: &Arena,
    cup_overrides: &HashMap<&str, &OverrideEntry>,
    mut row: OverallEntry<'gm>,
    scores: [Option<f64>; 5],
) -> Result<(OverallEntry<'gm>, f64), Error> {
    let p = overall_pokemon(gm, arena, &row)?;
    let consistency = calculate_consistency(&p);
    // A scenario score without a value counts as 0.
    let mut score = overall_score(scores.map(|s| s.unwrap_or(0.0)), consistency);

    // The editor's score and notes, if any.
    if let Some(o) = cup_overrides.get(p.species_id.as_str()) {
        if let Some(e) = o.editor_score.filter(|&e| e != 0.0) {
            row.editor_score = Some(e);
            score = score * OVERALL_EDITOR_OWN + e * OVERALL_EDITOR_WT;
        }
        row.editor_notes = o.editor_notes.clone().filter(|n| !n.is_empty());
    }

    let st = p.stats;
    row.stats = OverallStats {
        product: (st.atk * st.def * f64::from(st.hp) * (1.0 / 1000.0)).round() as i32,
        atk: (st.atk * 10.0).floor() / 10.0,
        def: (st.def * 10.0).floor() / 10.0,
        hp: st.hp,
    };
    row.score = (score * 10.0).floor() / 10.0;
    let [a, b, c, d, e] = scores;
    row.scores = Some([a, b, c, d, e, Some(consistency)]);
    Ok((row, consistency))
}

/// `overallPokemon`: a new Pokemon of a row with the row's moveset. A move that is in no pool is added to the
/// pool when the gamemaster has it.
fn overall_pokemon<'gm>(
    gm: &'gm GameMaster,
    arena: &Arena,
    row: &OverallEntry,
) -> Result<Pokemon<'gm>, Error> {
    let id = &row.species_id;
    let mut p = Pokemon::new(gm, id, 0, arena).map_err(|_| Error::OverallSpecies(id.clone()))?;
    p.initialize(true, arena)
        .map_err(|e| Error::Pokemon(id.clone(), e))?;
    let slots = [
        (MoveSlot::Fast, 0),
        (MoveSlot::Charged, 0),
        (MoveSlot::Charged, 1),
        (MoveSlot::ExtraCharged, 2),
    ];
    for (m, (slot, index)) in row.moveset.ids.iter().zip(slots) {
        let in_pool = slot.pool(&p).iter().any(|&x| p.mv(x).id() == m);
        if !in_pool && m != "none" && gm.move_data(m).is_none() {
            return Err(Error::OverallMove(format!(
                "{id}: {m} has no gamemaster move"
            )));
        }
        select_move(&mut p, slot, m, index, false, arena)
            .map_err(|e| Error::Pokemon(id.clone(), e))?;
    }
    Ok(p)
}

/// `overallScore`: the overall score before the editor blend and the rounding: the weighted geometric mean of
/// the top four of (leads, closers, max(switches, chargers), attackers) with exponents 12, 6, 4 and 2 and the
/// consistency squared; when attackers and consistency are both at most 75, a mean that weighs them more.
pub(super) fn overall_score(scores: [f64; 5], consistency: f64) -> f64 {
    let mut sorted = [
        scores[0],
        scores[1],
        max_nan(scores[2], scores[3]),
        scores[4],
    ];
    sorted.sort_by(|a, b| cmp_f64(*b, *a));
    let pow = libm::pow;
    let mut score = pow(
        pow(sorted[0], 12.0)
            * pow(sorted[1], 6.0)
            * pow(sorted[2], 4.0)
            * pow(sorted[3], 2.0)
            * pow(consistency, 2.0),
        1.0 / OVERALL_ROOT,
    );
    if scores[4] <= OVERALL_LOW_CUTOFF && consistency <= OVERALL_LOW_CUTOFF {
        score = pow(
            pow(score, OVERALL_LOW_EXP) * scores[4] * consistency,
            1.0 / OVERALL_LOW_ROOT,
        );
    }
    score
}
