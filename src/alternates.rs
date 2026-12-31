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

/// The ratings of slot 0 with one pair of movesets: [bait mode of slot 0][bait mode of slot 1].
pub type BaitRatings = [[i32; BAIT_MODES]; BAIT_MODES];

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
    pub rating: i32,
    /// The lowest and the highest rating over all baits, against the selected moveset of the other side.
    pub lowest: i32,
    pub highest: i32,
    /// The slot that wins at the selected baits. `None` is a tie, which can have a rating other than 500.
    pub winner: Option<usize>,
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
    /// The ratings with the selected movesets.
    pub baits: BaitRatings,
    pub sides: [Side<'gm>; 2],
    /// The number of battles of the run.
    pub battles: usize,
}

/// Plays `pair` with the movesets and the bait modes of both sides, in at most `limit` battles, but always with the
/// baits of the selected movesets. The selected moves and baits are the ones that `pair` has. The caller sets the
/// start values and the shields of `pair`, and the league, the policy and the random source of `battle`.
/// `prepare` gets the slot and the Pokemon of each moveset before its battles, for a start value that depends on
/// the moves, such as the energy of some turns of fast moves.
///
/// Above the limit, the moves of one side change at a time. A side with too many movesets for that keeps its moves
/// (Smeargle).
pub fn run<'gm>(
    battle: &Battle,
    pair: &[Pokemon<'gm>; 2],
    limit: usize,
    prepare: impl Fn(usize, &mut Pokemon<'gm>) -> Result<(), Error>,
) -> Result<Alternates<'gm>, Error> {
    let movesets = [count(&pair[0]), count(&pair[1])];
    let plan = Plan::new(movesets, limit);
    let league = Arena::new(battle.cp, battle.level_cap);
    let mut sides = [
        Builds::new(&pair[0], plan.varies[0], &league)?,
        Builds::new(&pair[1], plan.varies[1], &league)?,
    ];
    for (slot, side) in sides.iter_mut().enumerate() {
        for p in &mut side.pokemon {
            prepare(slot, p)?;
        }
    }
    let baits = [selected_bait(&pair[0]), selected_bait(&pair[1])];
    let mut tallies = sides.each_ref().map(|s| vec![Tally::default(); s.len()]);
    let mut selected = Played::default();
    let mut battles = 0;
    let mut battle = battle.clone();

    for i in 0..sides[0].len() {
        for j in 0..sides[1].len() {
            let at_selected = [i == sides[0].selected, j == sides[1].selected];
            if !plan.crossed && at_selected == [false, false] {
                continue;
            }
            let pokemon = [&sides[0].pokemon[i], &sides[1].pokemon[j]];
            let played = play(&mut battle, pokemon, baits)?;
            battles += BAIT_PAIRS;
            tallies[0][i].beats += usize::from(played.winner == Some(0));
            tallies[1][j].beats += usize::from(played.winner == Some(1));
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

    let side = |k: usize| {
        let complete = plan.crossed && sides[1 - k].len() == movesets[1 - k];
        Side {
            rows: rows(&sides[k], &tallies[k], baits, selected.winner, k, complete),
            movesets: movesets[k],
        }
    };
    Ok(Alternates {
        baits: selected.ratings,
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
        let pairs = limit / BAIT_PAIRS;
        let mut varies = [true; 2];
        loop {
            let [a, b] = [0, 1].map(|k| if varies[k] { movesets[k] } else { 1 });
            // A side that does not vary makes the cross the same battles as one side at a time.
            let crossed = a.saturating_mul(b) <= pairs || varies == [false; 2];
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
    played: Played,
    beats: usize,
}

/// The results of one pair of movesets.
#[derive(Clone, Copy, Default)]
struct Played {
    ratings: BaitRatings,
    /// The slot that wins at the selected baits.
    winner: Option<usize>,
}

/// Plays one pair of movesets with all baits. Each battle starts from a copy of both Pokemon and an empty
/// battle, because a battle can change their form and their moves for the next one.
fn play(battle: &mut Battle, pair: [&Pokemon; 2], selected: [usize; 2]) -> Result<Played, Error> {
    let rng = battle.rng;
    let mut played = Played::default();
    for (own, row) in played.ratings.iter_mut().enumerate() {
        for (other, rating) in row.iter_mut().enumerate() {
            let mut pk = pair.map(Pokemon::clone);
            battle.clear_pokemon();
            battle.rng = rng;
            for (slot, bait) in [own, other].into_iter().enumerate() {
                pk[slot].bait_shields = bait as i32;
                battle.set_new_pokemon(&mut pk, slot, slot)?;
            }
            battle.simulate(&mut pk)?;
            *rating = battle.battle_ratings()[0];
            if [own, other] == selected {
                played.winner = battle.winner().slot;
            }
        }
    }
    battle.rng = rng;
    Ok(played)
}

/// The rows of side k in their order. `winner` is the one of the selected movesets. `complete` tells if each row
/// played all movesets of the other side.
fn rows<'gm>(
    builds: &Builds<'gm>,
    tallies: &[Tally],
    baits: [usize; 2],
    winner: Option<usize>,
    k: usize,
    complete: bool,
) -> Vec<Row<'gm>> {
    let mut rows: Vec<Row> = (builds.pokemon.iter().zip(tallies).enumerate())
        .map(|(i, (p, t))| {
            let all = t.played.ratings.as_flattened().iter().copied();
            Row {
                moveset: moveset(p),
                selected: i == builds.selected,
                rating: t.played.ratings[baits[0]][baits[1]],
                lowest: all.clone().min().unwrap_or_default(),
                highest: all.max().unwrap_or_default(),
                winner: t.played.winner,
                beats: complete.then_some(t.beats),
            }
        })
        .collect();
    rows.sort_by_key(|row| {
        (
            row.winner == winner,
            if k == 0 { -row.rating } else { row.rating },
        )
    });
    rows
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
    let listed = own.charged.len() == charged.len().min(2)
        && fast.contains(&own.fast)
        && own.charged.iter().all(|m| charged.contains(m));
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
