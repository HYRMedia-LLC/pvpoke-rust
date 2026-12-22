//! Weighted scoring passes and final ranking entries.

use super::matchups::select_key_matchups;
use super::output::{MatchupOut, MovesOut, Moveset, RankEntry};
use super::rows::{Match, Readout, Row};
use super::{Error, ScenarioResult, Setup};
use crate::gamemaster::Scenario;
use crate::pokemon::{MoveUse, Pokemon, sort_move_uses};

const RANK_CUTOFF_INCREASE: f64 = 0.06;
const RANK_WEIGHT_EXPONENT: f64 = 1.65;
const RANK_BASE_CUTOFF: f64 = 0.1;
/// The scoring passes of a custom cup.
pub(super) const CUSTOM_ITERATIONS: usize = 7;

/// Wins over 700 are compressed.
const SOFT_CAP_RATING: f64 = 700.0;
const SOFT_CAP_EXPONENT: f64 = 0.5;
/// Losses under 300 are stretched.
const CURVE_RATING: f64 = 300.0;
const CURVE_ADJUSTMENT: f64 = 300.0;
const CURVE_BASE: f64 = 300.0;

/// Switches punish losses under 500.
const SWITCHES_RATING: f64 = 500.0;
const SWITCHES_SQUARE: f64 = 2.0;
const SWITCHES_DIVISOR: f64 = 20000.0;
/// 4^weight.
const OP_SCORE_BASE: f64 = 4.0;

/// The most energy left after the cheapest charged move.
const CHARGERS_ENERGY: i32 = 100;
const CHARGERS_ATK: f64 = 100.0;
const CHARGERS_DPT: f64 = 5.0;
const CHARGERS_COOLDOWN: f64 = 500.0;

/// floor((score / highest) * 1000) / 10.
const SCORE_SCALE: f64 = 1000.0;
const SCORE_DIVISOR: f64 = 10.0;

/// A row's score of a scoring pass. A row whose weighed opponents were all cut after they scored has a
/// positive score over no weight: it is unbounded, above every score (PvPoke's +Infinity, written as null). A
/// row with neither score nor weight, or whose weights need a best score without a value, has no value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RowScore {
    NoValue,
    Value(f64),
    Unbounded,
}

impl RowScore {
    /// The sort key, high first: unbounded above every value. A score without a value (or NaN) has none: it
    /// compares equal to every score, so it keeps its place.
    pub fn key(self) -> Option<(u8, f64)> {
        match self {
            RowScore::Unbounded => Some((1, 0.0)),
            RowScore::Value(v) if !v.is_nan() => Some((0, v)),
            _ => None,
        }
    }
}

/// The shape of the scoring: the number of rows, the list index of each target and its weight modifier.
pub(super) struct Board<'a> {
    pub rows: usize,
    pub targets: &'a [usize],
    pub weights: &'a [f64],
}

/// Sorts s stably by key, high to low. An element without a key keeps its place and no element moves past
/// it: the order of a stable insertion sort with a comparison under which it equals every element.
pub(super) fn sort_desc_by_key<T, K: PartialOrd>(s: &mut [T], key: impl Fn(&T) -> Option<K>) {
    let mut start = 0;
    while start < s.len() {
        let len = s[start..].iter().take_while(|x| key(x).is_some()).count();
        s[start..start + len].sort_by(|a, b| {
            key(b)
                .partial_cmp(&key(a))
                .expect("the keys of a run compare")
        });
        start += len + 1;
    }
}

/// The larger of two scores; NaN when either is NaN.
pub(super) fn max_nan(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if b > a {
        b
    } else {
        a
    }
}

/// `bestOf`: the best score of a pass. It has no value when a score of the pass has none, or when every score
/// is 0 (each ratio to it would be 0/0).
pub(super) fn best_of(scores: &[RowScore]) -> RowScore {
    let (mut v, mut unbounded) = (0.0, false);
    for s in scores {
        match *s {
            RowScore::NoValue => return RowScore::NoValue,
            RowScore::Unbounded => unbounded = true,
            RowScore::Value(x) => v = max_nan(v, x),
        }
    }
    if unbounded {
        RowScore::Unbounded
    } else if v == 0.0 {
        RowScore::NoValue
    } else {
        RowScore::Value(v)
    }
}

/// `ratioTo`: s / best; `None` when it has no value (best has none, or s is unbounded). A score under an
/// unbounded best is 0.
fn ratio_to(s: RowScore, best: RowScore) -> Option<f64> {
    match (s, best) {
        (_, RowScore::NoValue) | (RowScore::Unbounded, _) => None,
        (_, RowScore::Unbounded) => Some(0.0),
        (RowScore::Value(v), RowScore::Value(b)) => Some(v / b),
        (RowScore::NoValue, RowScore::Value(b)) => Some(0.0 / b),
    }
}

/// `scoreRow`: row i in pass n. It updates the row's matches (the soft cap and the curve of the adjusted
/// rating, cumulative over the passes; the score and opponent score) and returns the row's score. The weight
/// of target j comes from the score of the row at index j; when the targets are not the whole list every
/// target weighs 1 and that score only cuts.
pub(super) fn score_row(
    board: &Board,
    i: usize,
    matches: &mut [Match],
    prev: &[RowScore],
    n: usize,
    best: RowScore,
    switches: bool,
) -> Result<RowScore, Error> {
    let (mut score, mut weights, mut defined) = (0.0, 0.0, true);
    let cutoff = RANK_BASE_CUTOFF + RANK_CUTOFF_INCREASE * n as f64;
    let whole_list = board.rows == board.targets.len();

    for (j, m) in matches.iter_mut().enumerate() {
        if j >= prev.len() {
            return Err(Error::TargetIndex(j, prev.len()));
        }
        let ratio = ratio_to(prev[j], best);
        let mut weight = 1.0;
        let mut has_weight = true;
        if whole_list {
            let r = ratio.unwrap_or(0.0);
            weight = libm::pow(max_nan(r - cutoff, 0.0), RANK_WEIGHT_EXPONENT);
            has_weight = ratio.is_some();
        }
        // Don't score Pokemon in the mirror match.
        if board.targets[j] == i {
            weight = 0.0;
            has_weight = true;
        }
        weight *= board.weights[j];

        // The soft cap (wins over 700), then the curve for losses under 300, on the updated value.
        if m.adj_rating > SOFT_CAP_RATING {
            m.adj_rating =
                SOFT_CAP_RATING + libm::pow(m.adj_rating - SOFT_CAP_RATING, SOFT_CAP_EXPONENT);
        }
        if m.adj_rating < CURVE_RATING {
            m.adj_rating = libm::pow(
                CURVE_BASE,
                (CURVE_ADJUSTMENT + m.adj_rating) / (CURVE_BASE + CURVE_ADJUSTMENT),
            );
        }
        // For switches, punish hard losses more.
        if switches && m.adj_rating < SWITCHES_RATING {
            weight *=
                1.0 + libm::pow(SWITCHES_RATING - m.adj_rating, SWITCHES_SQUARE) / SWITCHES_DIVISOR;
        }

        if !has_weight {
            defined = false;
            m.score = None;
            m.op_score = None;
            continue;
        }
        let s = m.adj_rating * weight;
        m.score = Some(s);
        // A large weight can overflow to +Inf, as a sort key.
        m.op_score = Some(m.adj_op_rating * libm::pow(OP_SCORE_BASE, weight));

        // The cutoff zeroes the weight after the score and the opponent score are taken.
        if ratio.is_some_and(|r| r < cutoff) {
            weight = 0.0;
        }
        weights += weight;
        score += s;
    }

    Ok(if !defined {
        RowScore::NoValue
    } else if weights == 0.0 && score > 0.0 {
        RowScore::Unbounded // every weighed opponent was cut after it scored
    } else if weights == 0.0 {
        RowScore::NoValue
    } else {
        RowScore::Value((score / weights).floor())
    })
}

/// The scoring passes of a cup: 7 for a custom cup, else 1.
pub(super) fn iterations(cup_name: &str) -> usize {
    if cup_name == super::CUSTOM_CUP {
        CUSTOM_ITERATIONS
    } else {
        1
    }
}

/// `scorePasses`: the weighted passes (7 for a custom cup, else 1). Each pass weighs every match by the
/// opponent's score of the previous pass. Returns the score of each row after the last pass.
pub(super) fn score_passes(
    board: &Board,
    rows: &mut [Row],
    iterations: usize,
    switches: bool,
    threads: usize,
) -> Result<Vec<RowScore>, Error> {
    let mut scores: Vec<RowScore> = rows
        .iter()
        .map(|r| RowScore::Value(f64::from(r.rating)))
        .collect();
    for n in 0..iterations {
        let best = best_of(&scores);
        // Each row reads the scores of the pass and writes only its own matches.
        let next = map_rows(rows, threads, |i, r| {
            score_row(board, i, &mut r.matches, &scores, n, best, switches)
        });
        scores = next.into_iter().collect::<Result<Vec<_>, _>>()?;
    }
    Ok(scores)
}

/// `f(i, &mut rows[i])` of each row, in row order: on this thread for `threads` 1, else on that many scoped
/// threads, each with a run of rows. `f` touches only its own row, so the results do not depend on `threads`.
fn map_rows<R: Send, T: Send>(
    rows: &mut [R],
    threads: usize,
    f: impl Fn(usize, &mut R) -> T + Sync,
) -> Vec<T> {
    if threads <= 1 || rows.len() < 2 {
        return rows.iter_mut().enumerate().map(|(i, r)| f(i, r)).collect();
    }
    let run = rows.len().div_ceil(threads);
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> = rows
            .chunks_mut(run)
            .enumerate()
            .map(|(c, part)| {
                s.spawn(move || {
                    let at = c * run;
                    part.iter_mut()
                        .enumerate()
                        .map(|(k, r)| f(at + k, r))
                        .collect::<Vec<T>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// `scaleScore`: score as a share of the first score after the sort, floor(score / highest * 1000) / 10. It has
/// no value when either has none, when the share has none (any score over a first score of 0), or when it is
/// unbounded. A score under an unbounded first score is 0.
pub(super) fn scale_score(score: RowScore, highest: RowScore) -> Option<f64> {
    match (score, highest) {
        (RowScore::NoValue | RowScore::Unbounded, _) | (_, RowScore::NoValue) => None,
        (_, RowScore::Unbounded) => Some(0.0),
        (RowScore::Value(_), RowScore::Value(0.0)) => None,
        (RowScore::Value(v), RowScore::Value(h)) => {
            Some(((v / h) * SCORE_SCALE).floor() / SCORE_DIVISOR)
        }
    }
}

/// The chargers factor: fast move pressure and the most carryover energy.
fn chargers_factor(rd: &Readout) -> f64 {
    let (_, power, stab, cooldown) = rd.fast.expect("the final pass checked the fast move");
    let fast_move_dpt = ((power * stab * rd.shadow_atk_mult) * (rd.atk / CHARGERS_ATK))
        / (cooldown / CHARGERS_COOLDOWN);
    let min_energy = *rd
        .active_energies
        .iter()
        .min()
        .expect("a Pokemon with a charged move has an active charged move");
    let maximum_energy_remaining = f64::from(CHARGERS_ENERGY - min_energy);
    let sixth = 1.0 / 6.0;
    libm::pow(
        (maximum_energy_remaining / f64::from(CHARGERS_ENERGY)).sqrt()
            * libm::pow(fast_move_dpt / CHARGERS_DPT, sixth),
        sixth,
    )
}

/// The moveset of a row from its readout, patched by the cup's override entry (as the file gives it) and two
/// special cases.
fn moveset(setup: &Setup, species_id: &str, rd: &Readout) -> Result<Moveset, Error> {
    let missing = || Error::MissingMove(species_id.to_string());
    let fast = rd.fast.ok_or_else(missing)?.0;
    let first = rd.charged.first().copied().flatten().ok_or_else(missing)?;
    let mut ids = vec![fast.to_string(), first.to_string()];
    ids.push(
        rd.charged
            .get(1)
            .copied()
            .flatten()
            .unwrap_or("none")
            .to_string(),
    );
    if let Some(Some(third)) = rd.charged.get(2) {
        ids.push(third.to_string());
    }

    let mut fast_array = false;
    if let Some(ov) = setup.cup_overrides().and_then(|s| s.find(species_id)) {
        if let Some(f) = &ov.fast_move {
            ids[0].clone_from(f);
            fast_array = ov.fast_move_array;
        }
        for (j, id) in ov.charged_moves.iter().flatten().enumerate() {
            match ids.get_mut(j + 1) {
                Some(slot) => slot.clone_from(id),
                None => ids.push(id.clone()),
            }
        }
    }
    match species_id {
        "morpeko_full_belly" => ids[1] = "AURA_WHEEL_ELECTRIC".to_string(),
        "aegislash_shield" => {
            ids[0] = "AEGISLASH_CHARGE_PSYCHO_CUT".to_string();
            fast_array = false;
        }
        _ => {}
    }
    Ok(Moveset { ids, fast_array })
}

/// The move usage totals of a row as the file lists them, each list sorted by uses, high to low.
fn moves_out<'gm>(p: &Pokemon<'gm>, totals: &[Option<f64>]) -> MovesOut<'gm> {
    let mut totals = totals.iter().copied();
    let mut list = |pool: &[crate::pokemon::MoveId]| {
        let mut out: Vec<MoveUse<'gm>> = pool
            .iter()
            .map(|&m| MoveUse {
                move_id: p.mv(m).id(),
                uses: totals.next().expect("one total per pool move"),
            })
            .collect();
        sort_move_uses(&mut out);
        out
    };
    MovesOut {
        fast: list(&p.fast_move_pool),
        charged: list(&p.charged_move_pool),
        extra: list(&p.extra_charged_move_pool),
    }
}

/// The scoring passes, the final pass (the moveset from the readouts, the final score with the
/// chargers factor, the key matchups and counters), the sort and the scaling of the scores to 100. The work of
/// each row runs on `threads` threads (`map_rows`).
pub(super) fn finish<'gm>(
    setup: &Setup,
    board: &Board,
    list: &[Pokemon<'gm>],
    mut rows: Vec<Row>,
    reads: &[Readout],
    sc: &Scenario,
    threads: usize,
) -> Result<ScenarioResult<'gm>, Error> {
    let passes = iterations(&setup.cup.name);
    let switches = sc.slug == "switches";
    let scores = score_passes(board, &mut rows, passes, switches, threads)?;
    let bidoof = setup.cup.name == "bidoof";
    let opponent = |m: &Match| list[board.targets[m.target]].species_id.clone();
    let out_of = |ms: &[Match]| -> Vec<MatchupOut> {
        ms.iter()
            .map(|m| MatchupOut {
                opponent: opponent(m),
                rating: m.rating,
                op_rating: m.keep_op_rating.then_some(m.op_rating),
            })
            .collect()
    };

    let ranked = map_rows(&mut rows, threads, |i, row| {
        let p = &list[i];
        let moveset = moveset(setup, &p.species_id, &reads[i])?;
        let mut score = scores[i];
        if sc.slug == "chargers" {
            let factor = chargers_factor(&reads[i]);
            score = match score {
                RowScore::Unbounded if factor == 0.0 => RowScore::NoValue, // unbounded times 0
                RowScore::Value(v) => RowScore::Value(v * factor),
                s => s,
            };
        }
        let (matchups, counters) = select_key_matchups(&mut row.matches, bidoof);
        Ok((
            score,
            RankEntry {
                species_id: p.species_id.clone(),
                species_name: std::mem::take(&mut row.species_name),
                rating: row.rating,
                matchups: out_of(&matchups),
                counters: out_of(&counters),
                moves: moves_out(p, &row.totals),
                moveset,
                score: None,
            },
        ))
    });
    let mut ranked = ranked.into_iter().collect::<Result<Vec<_>, Error>>()?;

    // Sort the rankings from best to worst, then scale the scores to 100.
    sort_desc_by_key(&mut ranked, |(s, _)| s.key());
    let highest = ranked.first().ok_or(Error::EmptyRanking)?.0;
    let entries = ranked
        .into_iter()
        .map(|(s, mut e)| {
            e.score = scale_score(s, highest);
            e
        })
        .collect();
    Ok(ScenarioResult {
        slug: sc.slug.clone(),
        entries,
        matrix: None,
    })
}
