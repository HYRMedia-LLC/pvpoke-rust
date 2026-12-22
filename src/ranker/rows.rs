//! The matchups of a scenario: each Pokemon of the list (a row) against each target, the symmetric shortcut, and
//! the move usage totals.
//!
//! The battle of a cell gives the ratings and the move usage of both sides, aligned to the pools of each Pokemon
//! (`Add`). The commit (`Commit::row`) adds the usage to the row's totals in target order and keeps the opponent's
//! usage for the row that reuses the cell. Only the commit depends on the order.

use std::cmp::Ordering;

use super::Error;
use super::commit::Recorded;
use crate::battle::{Battle, scenario_energy, set_pair, simulate_cached};
use crate::gamemaster::Scenario;
use crate::pokemon::{
    AlignedUse, MoveUsage, Pokemon, generate_aligned_usage, generate_move_usage_into,
};

pub(super) type Add = AlignedUse;

/// The ratings of a battle and the win/loss line.
const NEUTRAL_RATING: i32 = 500;
/// floor((health + damage) * 500).
const RATING_SCALE: f64 = 500.0;
/// The adjusted ratings: 100 per shield burned or kept.
const SHIELD_BONUS: i32 = 100;

/// The ratings of one battle: the rating and adjusted rating of the ranked Pokemon, then of its opponent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ratings {
    pub rating: i32,
    pub adj: f64,
    pub op: i32,
    pub adj_op: f64,
}

/// One match of a row: the ratings against target `target` and the scores of the last scoring pass.
/// `keep_op_rating` marks the key matchups that keep their opponent rating in the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Match {
    pub target: usize,
    pub rating: i32,
    pub adj_rating: f64,
    pub op_rating: i32,
    pub adj_op_rating: f64,
    pub score: Option<f64>,
    pub op_score: Option<f64>,
    pub keep_op_rating: bool,
}

impl Match {
    pub fn new(target: usize, r: Ratings) -> Match {
        Match {
            target,
            rating: r.rating,
            adj_rating: r.adj,
            op_rating: r.op,
            adj_op_rating: r.adj_op,
            score: None,
            op_score: None,
            keep_op_rating: false,
        }
    }
}

/// The ranking of one Pokemon in a scenario after the matchup loop.
pub(super) struct Row {
    /// The species name when the row started (it can carry a form name left by an earlier battle).
    pub species_name: String,
    /// floor(sum of adjusted ratings / list length), the score of the matchup loop.
    pub rating: i32,
    pub matches: Vec<Match>,
    /// The move usage totals, aligned to the pools: fast, charged, then extra charged.
    pub totals: Vec<Option<f64>>,
}

/// What the final pass reads of a Pokemon after the matchup loop: the state that its last battle left.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Readout<'gm> {
    /// The fast move: id, power, STAB and cooldown.
    pub fast: Option<(&'gm str, f64, f64, f64)>,
    /// The charged slots, `None` for an empty slot.
    pub charged: Vec<Option<&'gm str>>,
    /// The energy of each active charged move.
    pub active_energies: Vec<i32>,
    pub shadow_atk_mult: f64,
    pub atk: f64,
}

impl<'gm> Readout<'gm> {
    /// The readout of p as it is now.
    pub fn of(p: &Pokemon<'gm>) -> Readout<'gm> {
        Readout {
            fast: p.fast_move.map(|m| {
                let m = p.mv(m);
                (
                    m.id(),
                    f64::from(m.power()),
                    m.stab,
                    f64::from(m.cooldown()),
                )
            }),
            charged: p
                .charged_moves
                .iter()
                .map(|m| m.map(|m| p.mv(m).id()))
                .collect(),
            active_energies: p
                .active_charged_moves
                .iter()
                .map(|m| p.mv(m).energy())
                .collect(),
            shadow_atk_mult: p.shadow_atk_mult,
            atk: p.stats.atk,
        }
    }
}

/// The reused buffers of the battle of a cell: the move usage of both sides, the usage aligned to the pools of
/// each side, whether a side with an extra charged pool got a usage without extra charged moves (an error when
/// the usage is added to a row), and the 1-entry cross-scenario usage cache of each side for the current `(i, t)` pair.
#[derive(Default)]
pub(super) struct CellScratch<'gm> {
    usage: [MoveUsage<'gm>; 2],
    pub aligned: [Vec<Add>; 2],
    pub no_extra: [bool; 2],
    pub cached: [Vec<Add>; 2],
}

impl CellScratch<'_> {
    /// The aligned usage of a side: of the cell just played, or the cached one.
    pub fn side(&self, k: usize, from_cache: bool) -> &[Add] {
        if from_cache {
            &self.cached[k]
        } else {
            &self.aligned[k]
        }
    }
}

/// The battle of a force-mode cell in scenario `sc` and its ratings. `clear_table` and `cached` are the ones of
/// `set_pair` and `simulate_cached`.
pub(super) fn simulate_force<'gm>(
    b: &mut Battle,
    pk: &mut [Pokemon<'gm>],
    (i, t): (usize, usize),
    sc: &Scenario,
    clear_table: bool,
    cached: [bool; 2],
) -> Result<Ratings, Error> {
    set_pair(b, pk, (i, t), clear_table)?;
    pk[i].set_shields(sc.shields[0]);
    pk[t].set_shields(sc.shields[1]);
    if pk[i].fast_move.is_none() || pk[t].fast_move.is_none() {
        return Err(Error::MissingMove(format!(
            "{} or {}",
            pk[i].species_id, pk[t].species_id
        )));
    }
    let (pe, oe) = scenario_energy(&pk[i], &pk[t], sc.energy);
    pk[i].start_energy = pe;
    pk[t].start_energy = oe;
    simulate_cached(b, pk, cached)?;
    Ok(rate(&pk[i], &pk[t]))
}

/// The cell of an auto-mode run: no battle runs, and every rating is 500. Both Pokemon are set into the battle and
/// reset, then the move usage of i is aligned to its pools into `s.aligned[0]`.
pub(super) fn play_auto<'gm>(
    b: &mut Battle,
    pk: &mut [Pokemon<'gm>],
    (i, t): (usize, usize),
    s: &mut CellScratch<'gm>,
) -> Result<Ratings, Error> {
    b.set_new_pokemon(pk, i, 0)?;
    b.set_new_pokemon(pk, t, 1)?;
    for k in [i, t] {
        let arena = b.arena(pk, k);
        pk[k]
            .reset(false, &arena)
            .map_err(|e| Error::Pokemon(pk[k].species_id.clone(), e))?;
    }
    side_usage(b, pk, (i, t), 0, false, s)?;
    Ok(Ratings {
        rating: NEUTRAL_RATING,
        adj: f64::from(NEUTRAL_RATING),
        op: NEUTRAL_RATING,
        adj_op: f64::from(NEUTRAL_RATING),
    })
}

/// The move usage of side k of the cell just played: p's usage, weighed by o's weight modifier, aligned to p's
/// pools into `s.aligned[k]`. `unique` says that no pool of p has the same move id twice (`has_unique_pool_ids`).
pub(super) fn side_usage<'gm>(
    b: &Battle,
    pk: &mut [Pokemon<'gm>],
    (p, o): (usize, usize),
    k: usize,
    unique: bool,
    s: &mut CellScratch<'gm>,
) -> Result<(), Error> {
    let w = pk[o].weight_modifier;
    let arena = b.arena(pk, p);
    let p = &mut pk[p];
    let computed = if unique {
        s.no_extra[k] = false;
        generate_aligned_usage(p, w, &arena, &mut s.aligned[k])
    } else {
        generate_move_usage_into(p, w, &arena, &mut s.usage[k])
            .map(|()| s.no_extra[k] = !align(p, &s.usage[k], &mut s.aligned[k]))
    };
    computed.map_err(|e| Error::Pokemon(p.species_id.clone(), e))
}

/// The ratings of the battle that p (slot 0) and o (slot 1) just played, adjusted by the shields burned and
/// kept of the winner.
fn rate(p: &Pokemon, o: &Pokemon) -> Ratings {
    let (p_hp, p_max) = (f64::from(p.hp), f64::from(p.stats.hp));
    let (o_hp, o_max) = (f64::from(o.hp), f64::from(o.stats.hp));
    let health = p_hp / p_max;
    let damage = (o_max - o_hp) / o_max;
    let op_health = o_hp / o_max;
    let op_damage = (p_max - p_hp) / p_max;
    let rating = ((health + damage) * RATING_SCALE).floor();
    let op_rating = ((op_health + op_damage) * RATING_SCALE).floor();

    let (mut win, mut op_win) = (1.0, 1.0);
    if rating > op_rating {
        op_win = 0.0;
    } else {
        win = 0.0;
    }
    if rating == f64::from(NEUTRAL_RATING) {
        win = 0.0;
        op_win = 0.0;
    }
    let bonus = |n: i32| f64::from(SHIELD_BONUS * n);
    Ratings {
        rating: whole(rating),
        adj: rating + (bonus(o.starting_shields - o.shields) * win + bonus(p.shields) * win),
        op: whole(op_rating),
        adj_op: op_rating
            + (bonus(p.starting_shields - p.shields) * op_win + bonus(o.shields) * op_win),
    }
}

/// A rating, a whole number.
pub(super) fn whole(x: f64) -> i32 {
    debug_assert!(x.fract() == 0.0, "a rating is whole: {x}");
    x as i32
}

/// The move usage u of p aligned to p's pools (`addUses` of each pool move): fast, charged, then extra charged
/// (only for a Pokemon with an extra pool). False when p has an extra pool and u has no extra moves.
fn align(p: &Pokemon, u: &MoveUsage, out: &mut Vec<Add>) -> bool {
    out.clear();
    let first = |list: &[crate::pokemon::MoveUse], id: &str| {
        list.iter()
            .find(|e| e.move_id == id)
            .map_or(Add::Nothing, |e| e.uses.map_or(Add::NoValue, Add::Uses))
    };
    out.extend(
        p.fast_move_pool
            .iter()
            .map(|&m| first(&u.fast, p.mv(m).id())),
    );
    out.extend(
        p.charged_move_pool
            .iter()
            .map(|&m| first(&u.charged, p.mv(m).id())),
    );
    if !p.extra_charged_move_pool.is_empty() {
        if !u.has_extra() {
            return false;
        }
        out.extend(
            p.extra_charged_move_pool
                .iter()
                .map(|&m| first(&u.extra, p.mv(m).id())),
        );
    }
    true
}

/// Adds aligned usage to the totals of its pools.
fn add(totals: &mut [Option<f64>], aligned: &[Add]) {
    debug_assert_eq!(totals.len(), aligned.len());
    for (t, a) in totals.iter_mut().zip(aligned) {
        match a {
            Add::Nothing => {}
            Add::NoValue => *t = None,
            Add::Uses(v) => {
                if let Some(x) = t {
                    *x += v;
                }
            }
        }
    }
}

/// The number of pool moves of p (the length of its aligned usage).
fn pool_len(p: &Pokemon) -> usize {
    p.fast_move_pool.len() + p.charged_move_pool.len() + p.extra_charged_move_pool.len()
}

/// `compareSpeciesIDs`: the order of the symmetric shortcut, byte order with '_' before every other byte.
pub(super) fn compare_species_ids(a: &str, b: &str) -> Ordering {
    let rank = |c: u8| if c == b'_' { -1 } else { i32::from(c) };
    a.bytes().map(rank).cmp(b.bytes().map(rank))
}

/// Whether a scenario is symmetric (equal shields and equal start energy): its cells can take the symmetric
/// shortcut.
pub(super) fn symmetric(sc: &Scenario) -> bool {
    sc.shields[0] == sc.shields[1] && sc.energy[0] == sc.energy[1]
}

/// The static shape of the matchups of a run, read by the commit and by every worker: the targets (list
/// indexes), the target index of each list Pokemon, the species ids and the pool size of each list Pokemon.
/// None of it changes after the list build.
pub(super) struct Shape {
    pub targets: Vec<usize>,
    /// The target index of each list Pokemon, `None` when it is not a target.
    target_pos: Vec<Option<usize>>,
    pub ids: Vec<String>,
    /// The number of pool moves of each list Pokemon (the length of its aligned usage).
    pools: Vec<usize>,
}

impl Shape {
    pub fn new(list: &[Pokemon], targets: Vec<usize>) -> Shape {
        let mut target_pos = vec![None; list.len()];
        for (j, &t) in targets.iter().enumerate() {
            target_pos[t] = Some(j);
        }
        Shape {
            targets,
            target_pos,
            ids: list.iter().map(|p| p.species_id.clone()).collect(),
            pools: list.iter().map(pool_len).collect(),
        }
    }

    /// The number of rows (list Pokemon).
    pub fn rows(&self) -> usize {
        self.ids.len()
    }

    /// A shape from ids and pool sizes, for a test that needs no Pokemon.
    #[cfg(test)]
    pub fn for_test(ids: &[&str], pools: &[usize], targets: Vec<usize>) -> Shape {
        let mut target_pos = vec![None; ids.len()];
        for (j, &t) in targets.iter().enumerate() {
            target_pos[t] = Some(j);
        }
        Shape {
            targets,
            target_pos,
            ids: ids.iter().map(|s| s.to_string()).collect(),
            pools: pools.to_vec(),
        }
    }

    /// The number of pool moves of list Pokemon x.
    pub fn pool(&self, x: usize) -> usize {
        self.pools[x]
    }

    /// Whether the cell of row `row` against list Pokemon `col` reuses the battle of row `col` against `row`
    /// with the sides swapped: a symmetric scenario, an earlier row, both Pokemon targets, and `row` after
    /// `col` in species id order.
    pub fn mirrored(&self, symmetric: bool, row: usize, col: usize) -> bool {
        symmetric
            && col < row
            && self.target_pos[row].is_some()
            && self.target_pos[col].is_some()
            && compare_species_ids(&self.ids[row], &self.ids[col]) == Ordering::Greater
    }
}

/// A real cell as the commit reads it: the ratings, the aligned usage of the row Pokemon (`usage[0]`) and of
/// the target (`usage[1]`), and whether each side lacked the extra charged moves its pool needs.
pub(super) struct Cell<'a> {
    pub ratings: Ratings,
    pub usage: [&'a [Add]; 2],
    pub no_extra: [bool; 2],
}

/// The commit of the matchups of one scenario in the reference order: row after row, target
/// after target, the matches, the row rating and the move usage totals. A mirrored cell takes the ratings of
/// the earlier cell with the sides swapped and the usage that cell gave the target.
pub(super) struct Commit<'s> {
    shape: &'s Shape,
    symmetric: bool,
    /// The aligned usage of each list Pokemon from the cells of earlier rows that a later row reuses, in the
    /// order that row reads it (row order is target order).
    reused: Vec<Vec<Add>>,
    pub rows: Vec<Row>,
}

impl<'s> Commit<'s> {
    pub fn new(shape: &'s Shape, sc: &Scenario) -> Commit<'s> {
        Commit {
            shape,
            symmetric: symmetric(sc),
            reused: vec![Vec::new(); shape.rows()],
            rows: Vec::with_capacity(shape.rows()),
        }
    }

    /// Commits the next row, with the species name of its Pokemon when the row starts; its real cells come
    /// from `cells`, in target order.
    pub fn row(&mut self, species_name: String, cells: &mut Recorded) -> Result<(), Error> {
        let shape = self.shape;
        let (i, n) = (self.rows.len(), shape.rows());
        let mut matches = Vec::with_capacity(shape.targets.len());
        let mut totals = vec![Some(0.0); shape.pool(i)];
        let mine = std::mem::take(&mut self.reused[i]);
        let mut read = 0;
        let mut sum = 0.0;
        let no_extra =
            |p: usize, o: usize| Error::NoExtraUsage(shape.ids[p].clone(), shape.ids[o].clone());

        for (j, &t) in shape.targets.iter().enumerate() {
            if shape.mirrored(self.symmetric, i, t) {
                let pos = shape.target_pos[i].expect("a mirrored row is a target");
                let m = self.rows[t].matches[pos];
                let r = Ratings {
                    rating: m.op_rating,
                    adj: m.adj_op_rating,
                    op: m.rating,
                    adj_op: m.adj_rating,
                };
                matches.push(Match::new(j, r));
                sum += r.adj;
                let len = totals.len();
                add(&mut totals, &mine[read..read + len]);
                read += len;
                continue;
            }
            let c = cells.next(i, t)?;
            matches.push(Match::new(j, c.ratings));
            sum += c.ratings.adj;
            if c.no_extra[0] {
                return Err(no_extra(i, t));
            }
            add(&mut totals, c.usage[0]);
            if shape.mirrored(self.symmetric, t, i) {
                if c.no_extra[1] {
                    return Err(no_extra(t, i));
                }
                self.reused[t].extend_from_slice(c.usage[1]);
            }
        }
        assert_eq!(read, mine.len(), "row {i} reads every reused usage");

        self.rows.push(Row {
            species_name,
            rating: whole((sum / n as f64).floor()),
            matches,
            totals,
        });
        Ok(())
    }
}
