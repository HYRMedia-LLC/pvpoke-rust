//! The alternate results of one matchup: every moveset of both Pokemon with every bait mode.
//!
//! PvPoke has no such page, so this module is not a port. It adds no battle rule: each result is the result of
//! `Battle::simulate` for that moveset and bait. Only the moves and the baits change. The level, the start values,
//! the shields and the `Policy` stay as the caller set them.

use crate::battle::{Battle, Error};
use crate::pokemon::{Arena, Move, MoveId, Pokemon, select_moveset};

/// The bait modes of `Pokemon::bait_shields`: 0 is off, 1 is selective and 2 is always. A Pokemon that always
/// baits also makes the opponent shield (`would_shield`), so 2 shows the result when each bait works.
pub const BAIT_MODES: usize = 3;

/// The battles of one pair of movesets: each bait mode of one side with each of the other.
const BAIT_PAIRS: usize = BAIT_MODES * BAIT_MODES;

/// The result of one battle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The rating of slot 0.
    pub rating: i32,
    /// The slot that wins. `None` is a tie. Ratings are rounded down, so 499 and 500 do not tell the winner.
    pub winner: Option<usize>,
}

/// The results of one pair of movesets: [bait mode of slot 0][bait mode of slot 1].
pub type BaitOutcomes = [[Outcome; BAIT_MODES]; BAIT_MODES];

/// The fast move and the charged moves, by id. The extra charged move of a Mega is not here: it does not change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moveset<'gm> {
    pub fast: &'gm str,
    pub charged: Vec<&'gm str>,
}

/// One moveset of a side. Each rating is the one of slot 0, also in the rows of slot 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<'gm> {
    pub moveset: Moveset<'gm>,
    /// The moveset that the Pokemon had before the run.
    pub selected: bool,
    /// Against the selected moveset of the other side, at the selected baits.
    pub outcome: Outcome,
    /// The lowest and the highest rating over all baits, against the selected moveset of the other side.
    pub lowest: i32,
    pub highest: i32,
    /// The movesets of the other side that this one beats at the selected baits. `None` when it did not play all of
    /// them.
    pub beats: Option<usize>,
}

/// The movesets of one Pokemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side<'gm> {
    /// First the movesets that change the winner, then the others; in each part the best one for this side first.
    pub rows: Vec<Row<'gm>>,
    /// The number of movesets that the Pokemon can have, with the selected one. With more movesets than rows, only
    /// the selected one ran.
    pub movesets: usize,
}

/// The result of `run`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternates<'gm> {
    /// The results with the selected movesets.
    pub baits: BaitOutcomes,
    pub sides: [Side<'gm>; 2],
    /// The number of battles of the run.
    pub battles: usize,
}

/// Plays `pair` with the movesets and the bait modes of both sides, in at most `limit` battles, but always with the
/// baits of the selected movesets. The selected moves and baits are the ones that `pair` has. The caller sets the
/// start values and the shields of `pair`, and the league, the policy and the random source of `battle`.
/// `prepare` gets the slot and the Pokemon of each battle, for a start value that depends on the moves, such as the
/// energy of some turns of fast moves. The Pokemon has the form and the moves with which it starts the battle.
///
/// `rate` gives the rating of the first Pokemon against the second one after a battle:
/// `|p, opponent| p.battle_rating(Some(opponent))` for the one of `Battle`, or `teamranker::rating` for the one of a
/// matrix. They round in a different order, so some ratings differ by 1.
///
/// Above the limit, the moves of one side change at a time. A side with too many movesets for that keeps its moves
/// (Smeargle).
pub fn run<'gm>(
    battle: &Battle,
    pair: &[Pokemon<'gm>; 2],
    limit: usize,
    rate: fn(&Pokemon, &Pokemon) -> i32,
    prepare: impl Fn(usize, &mut Pokemon<'gm>) -> Result<(), Error>,
) -> Result<Alternates<'gm>, Error> {
    let movesets = [count(&pair[0]), count(&pair[1])];
    let plan = Plan::new(movesets, limit);
    let league = Arena::new(battle.cp, battle.level_cap);
    let sides = [
        Builds::new(&pair[0], plan.varies[0], &league)?,
        Builds::new(&pair[1], plan.varies[1], &league)?,
    ];
    let baits = [selected_bait(&pair[0]), selected_bait(&pair[1])];
    let mut tallies = sides.each_ref().map(|s| vec![Tally::default(); s.len()]);
    let mut selected = BaitOutcomes::default();
    let mut battles = 0;
    let mut battle = battle.clone();

    for i in 0..sides[0].len() {
        for j in 0..sides[1].len() {
            let at_selected = [i == sides[0].selected, j == sides[1].selected];
            if !plan.crossed && at_selected == [false, false] {
                continue;
            }
            let pokemon = [&sides[0].pokemon[i], &sides[1].pokemon[j]];
            let played = play(&mut battle, pokemon, rate, &prepare)?;
            battles += BAIT_PAIRS;
            let winner = played[baits[0]][baits[1]].winner;
            tallies[0][i].beats += usize::from(winner == Some(0));
            tallies[1][j].beats += usize::from(winner == Some(1));
            if at_selected[1] {
                tallies[0][i].played = played;
            }
            if at_selected[0] {
                tallies[1][j].played = played;
            }
            if at_selected == [true, true] {
                selected = played;
            }
        }
    }

    let winner = selected[baits[0]][baits[1]].winner;
    let side = |k: usize| {
        let all = sides[1 - k].len() == movesets[1 - k];
        let mut rows: Vec<Row> = (sides[k].pokemon.iter().zip(&tallies[k]).enumerate())
            .map(|(i, (p, t))| {
                let selected = i == sides[k].selected;
                row(p, t, baits, selected, all && (plan.crossed || selected))
            })
            .collect();
        rows.sort_by_key(|row| {
            let Outcome { rating, winner: w } = row.outcome;
            (w == winner, if k == 0 { -rating } else { rating })
        });
        Side {
            rows,
            movesets: movesets[k],
        }
    };
    Ok(Alternates {
        baits: selected,
        sides: [side(0), side(1)],
        battles,
    })
}

/// Which movesets a run plays.
struct Plan {
    /// Whether the moves of each side change.
    varies: [bool; 2],
    /// Whether each moveset of one side plays each one of the other.
    crossed: bool,
}

impl Plan {
    fn new(movesets: [usize; 2], limit: usize) -> Plan {
        // The selected movesets always play.
        let pairs = (limit / BAIT_PAIRS).max(1);
        let mut varies = [true; 2];
        loop {
            let [a, b] = [0, 1].map(|k| if varies[k] { movesets[k] } else { 1 });
            // A side that does not vary makes the cross the same battles as one side at a time.
            let crossed = a.saturating_mul(b) <= pairs;
            if crossed || a + b - 1 <= pairs {
                return Plan { varies, crossed };
            }
            varies[usize::from(b > a)] = false;
        }
    }
}

/// The Pokemon of a side, one for each of its movesets.
struct Builds<'gm> {
    pokemon: Vec<Pokemon<'gm>>,
    /// The index of the moveset that the caller selected.
    selected: usize,
}

impl<'gm> Builds<'gm> {
    fn new(p: &Pokemon<'gm>, varies: bool, league: &Arena) -> Result<Builds<'gm>, Error> {
        let own = moveset(p);
        let mut pokemon = Vec::new();
        let mut selected = None;
        for m in varies.then(|| movesets(p)).into_iter().flatten() {
            if same(&m, &own) {
                selected = Some(pokemon.len());
                pokemon.push(p.clone());
                continue;
            }
            let mut build = p.clone();
            // An empty slot refuses the selection of the other one, so the pair goes into no slots, and the extra
            // charged move of a Mega comes back after it.
            let extra = std::mem::take(&mut build.charged_moves).get(2);
            select_moveset(&mut build, Some(m.fast), Some(&m.charged), league)?;
            if extra.is_some() {
                build.charged_moves.set(2, extra);
            }
            pokemon.push(build);
        }
        let selected = selected.unwrap_or_else(|| {
            pokemon.push(p.clone());
            pokemon.len() - 1
        });
        Ok(Builds { pokemon, selected })
    }

    fn len(&self) -> usize {
        self.pokemon.len()
    }
}

/// The results of one moveset.
#[derive(Clone, Copy, Default)]
struct Tally {
    /// Against the selected moveset of the other side.
    played: BaitOutcomes,
    beats: usize,
}

/// Plays one pair of movesets with all baits. Each battle starts from a copy of both Pokemon and an empty
/// battle, because a battle can change their form and their moves for the next one.
fn play<'gm>(
    battle: &mut Battle,
    pair: [&Pokemon<'gm>; 2],
    rate: fn(&Pokemon, &Pokemon) -> i32,
    prepare: &impl Fn(usize, &mut Pokemon<'gm>) -> Result<(), Error>,
) -> Result<BaitOutcomes, Error> {
    let rng = battle.rng;
    let mut played = BaitOutcomes::default();
    for (own, row) in played.iter_mut().enumerate() {
        for (other, outcome) in row.iter_mut().enumerate() {
            let mut pk = pair.map(Pokemon::clone);
            battle.clear_pokemon();
            battle.rng = rng;
            for (slot, bait) in [own, other].into_iter().enumerate() {
                battle.set_new_pokemon(&mut pk, slot, slot)?;
                prepare(slot, &mut pk[slot])?;
                pk[slot].bait_shields = bait as i32;
            }
            battle.simulate(&mut pk)?;
            *outcome = Outcome {
                rating: rate(&pk[0], &pk[1]),
                winner: battle.winner().slot,
            };
        }
    }
    battle.rng = rng;
    Ok(played)
}

/// The row of one moveset. `complete` tells if it played all movesets of the other side.
fn row<'gm>(
    p: &Pokemon<'gm>,
    t: &Tally,
    baits: [usize; 2],
    selected: bool,
    complete: bool,
) -> Row<'gm> {
    let ratings = || t.played.as_flattened().iter().map(|o| o.rating);
    Row {
        moveset: moveset(p),
        selected,
        outcome: t.played[baits[0]][baits[1]],
        lowest: ratings().min().unwrap_or_default(),
        highest: ratings().max().unwrap_or_default(),
        beats: complete.then_some(t.beats),
    }
}

fn selected_bait(p: &Pokemon) -> usize {
    p.bait_shields.clamp(0, BAIT_MODES as i32 - 1) as usize
}

/// The selected moves of p.
fn moveset<'gm>(p: &Pokemon<'gm>) -> Moveset<'gm> {
    let id = |m: MoveId| p.mv(m).id();
    Moveset {
        fast: p.fast_move.map_or("", id),
        charged: p.charged_moves.iter().take(2).flatten().map(id).collect(),
    }
}

/// Whether both have the same moves. The order of the charged moves does not make another moveset.
fn same(a: &Moveset, b: &Moveset) -> bool {
    a.fast == b.fast
        && a.charged.len() == b.charged.len()
        && a.charged.iter().all(|m| b.charged.contains(m))
}

/// Each fast move with each two charged moves of the pools, or with the only charged move.
pub fn movesets<'gm>(p: &Pokemon<'gm>) -> impl Iterator<Item = Moveset<'gm>> {
    let charged = charged_ids(p);
    let pairs: Vec<Vec<&str>> = match charged[..] {
        [only] => vec![vec![only]],
        _ => (charged.iter().enumerate())
            .flat_map(|(i, &a)| charged[i + 1..].iter().map(move |&b| vec![a, b]))
            .collect(),
    };
    fast_ids(p).into_iter().flat_map(move |fast| {
        (pairs.clone().into_iter()).map(move |charged| Moveset { fast, charged })
    })
}

/// The number of `movesets`, and the selected moveset when it is not one of them.
fn count(p: &Pokemon) -> usize {
    let (fast, charged) = (fast_ids(p), charged_ids(p));
    let pairs = if charged.len() == 1 {
        1
    } else {
        charged.len() * charged.len().saturating_sub(1) / 2
    };
    let own = moveset(p);
    let picked = charged.iter().filter(|m| own.charged.contains(m)).count();
    let listed = pairs > 0
        && fast.contains(&own.fast)
        && picked == charged.len().min(2)
        && picked == own.charged.len();
    fast.len() * pairs + usize::from(!listed)
}

/// The ids of the fast moves that a battle can use. `check_moves` refuses the others, such as Transform (Ditto).
fn fast_ids<'gm>(p: &Pokemon<'gm>) -> Vec<&'gm str> {
    ids(p, &p.fast_move_pool, |m| m.energy_gain() != 0)
}

/// The ids of the charged moves that a battle can use.
fn charged_ids<'gm>(p: &Pokemon<'gm>) -> Vec<&'gm str> {
    ids(p, &p.charged_move_pool, |m| m.energy() != 0)
}

/// The ids of the usable moves of a pool, each one time.
fn ids<'gm>(p: &Pokemon<'gm>, pool: &[MoveId], usable: fn(&Move) -> bool) -> Vec<&'gm str> {
    let mut ids: Vec<&str> = Vec::with_capacity(pool.len());
    for m in pool.iter().map(|&m| p.mv(m)) {
        if usable(m) && !ids.contains(&m.id()) {
            ids.push(m.id());
        }
    }
    ids
}
