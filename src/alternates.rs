//! The alternate results of one matchup: every moveset of both Pokemon, every bait mode, and every order in which
//! they can use their charged moves.
//!
//! PvPoke has no such page, so this module is not a port. It adds no battle rule: each result is the result of
//! `Battle::simulate` for that moveset, bait and `Play`. Only these change. The level, the start values, the shields
//! and the `Policy` stay as the caller set them.

use crate::battle::{Battle, Error};
use crate::pokemon::{Arena, Move, MoveId, Play, Pokemon, select_moveset};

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
    /// The lowest and the highest rating over all baits and over all plays of both sides, against the selected
    /// moveset of the other side.
    pub lowest: i32,
    pub highest: i32,
    /// The movesets of the other side that this one beats at the selected baits. `None` when it did not play all of
    /// them.
    pub beats: Option<usize>,
}

/// The result of one way to use the selected charged moves, against the selected play and at the selected baits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayRow<'gm> {
    /// The ids of the moves to use while the other side has shields and after that. `None` is the choice of the
    /// battle logic.
    pub moves: Option<[&'gm str; 2]>,
    /// The play that the Pokemon had before the run.
    pub selected: bool,
    pub outcome: Outcome,
}

/// The movesets and the plays of one Pokemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side<'gm> {
    /// First the movesets that change the winner, then the others; in each part the best one for this side first.
    pub rows: Vec<Row<'gm>>,
    /// First the choice of the battle logic, then the best play for this side first. With one charged move, or with
    /// another side that has no shields, some plays are the same battle, so they are not here.
    pub plays: Vec<PlayRow<'gm>>,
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

/// Plays `pair` with the movesets, the bait modes and the plays of both sides, in at most `limit` battles, but always
/// with the baits and the plays of the selected movesets. The selected moves, baits and plays are the ones that
/// `pair` has. The other movesets of a side with a selected play use the choice of the battle logic. The caller sets the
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
    let shields = [pair[1].starting_shields, pair[0].starting_shields];
    let pair = &[0, 1].map(|k| with_play(&pair[k], pair[k].play, shields[k]));
    let plan = Plan::new(movesets, most_plays(pair, shields), limit);
    let league = Arena::new(battle.cp, battle.level_cap);
    let sides = [
        Builds::new(&pair[0], plan.varies[0], &league)?,
        Builds::new(&pair[1], plan.varies[1], &league)?,
    ];
    let baits = [selected_bait(&pair[0]), selected_bait(&pair[1])];
    let mut tallies = sides.each_ref().map(|s| vec![Tally::default(); s.len()]);
    let mut selected = BaitOutcomes::default();
    let mut ways = [Vec::new(), Vec::new()];
    let mut runner = Runner {
        battle: battle.clone(),
        rate,
        prepare,
        battles: 0,
    };

    for i in 0..sides[0].len() {
        for j in 0..sides[1].len() {
            let at_selected = [i == sides[0].selected, j == sides[1].selected];
            if !plan.crossed && at_selected == [false, false] {
                continue;
            }
            let pokemon = [&sides[0].pokemon[i], &sides[1].pokemon[j]];
            let played = runner.play_baits(pokemon)?;
            let winner = played[baits[0]][baits[1]].winner;
            tallies[0][i].beats += usize::from(winner == Some(0));
            tallies[1][j].beats += usize::from(winner == Some(1));
            if at_selected == [false, false] {
                continue;
            }
            let outcome = played[baits[0]][baits[1]];
            let plays = runner.play_plays(pokemon, baits, shields, outcome)?;
            let result = Tally::new(outcome, &played, &plays);
            for (k, at) in [(0, i), (1, j)] {
                if at_selected[1 - k] {
                    let tally = &mut tallies[k][at];
                    *tally = Tally {
                        beats: tally.beats,
                        ..result
                    };
                }
            }
            if at_selected == [true, true] {
                selected = played;
                ways = plays;
            }
        }
    }

    let winner = selected[baits[0]][baits[1]].winner;
    let mut ways = ways.into_iter();
    let sides = [0, 1].map(|k| {
        let all = sides[1 - k].len() == movesets[1 - k];
        let mut rows: Vec<Row> = (sides[k].pokemon.iter().zip(&tallies[k]).enumerate())
            .map(|(i, (p, t))| {
                let selected = i == sides[k].selected;
                row(p, t, selected, all && (plan.crossed || selected))
            })
            .collect();
        rows.sort_by_key(|row| (row.outcome.winner == winner, best_first(k, row.outcome)));
        Side {
            rows,
            plays: ways.next().unwrap_or_default(),
            movesets: movesets[k],
        }
    });
    Ok(Alternates {
        baits: selected,
        sides,
        battles: runner.battles,
    })
}

/// The sort key that puts the best result for side k first.
fn best_first(k: usize, o: Outcome) -> i32 {
    if k == 0 { -o.rating } else { o.rating }
}

/// Which movesets a run plays.
struct Plan {
    /// Whether the moves of each side change.
    varies: [bool; 2],
    /// Whether each moveset of one side plays each one of the other.
    crossed: bool,
}

impl Plan {
    /// `plays` is the most battles for the plays of one pair of movesets.
    fn new(movesets: [usize; 2], plays: usize, limit: usize) -> Plan {
        let mut varies = [true; 2];
        loop {
            let [a, b] = [0, 1].map(|k| if varies[k] { movesets[k] } else { 1 });
            // The pairs with a selected moveset. Only these play the plays.
            let lines = a + b - 1;
            let fits = |pairs: usize| {
                pairs
                    .saturating_mul(BAIT_PAIRS)
                    .saturating_add(lines * plays)
                    <= limit
            };
            // A side that does not vary makes the cross the same battles as one side at a time. The selected
            // movesets always play.
            let crossed = lines == 1 || fits(a.saturating_mul(b));
            if crossed || fits(lines) {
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
            build.play = None;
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

/// The results of one moveset. All but `beats` are against the selected moveset of the other side.
#[derive(Clone, Copy, Default)]
struct Tally {
    outcome: Outcome,
    lowest: i32,
    highest: i32,
    beats: usize,
}

impl Tally {
    fn new(outcome: Outcome, baits: &BaitOutcomes, plays: &[Vec<PlayRow>; 2]) -> Tally {
        let plays = || plays.iter().flatten().map(|p| p.outcome.rating);
        let ratings = || baits.as_flattened().iter().map(|o| o.rating).chain(plays());
        Tally {
            outcome,
            lowest: ratings().min().unwrap_or_default(),
            highest: ratings().max().unwrap_or_default(),
            beats: 0,
        }
    }
}

/// Plays the battles of a run and counts them.
struct Runner<F> {
    battle: Battle,
    rate: fn(&Pokemon, &Pokemon) -> i32,
    prepare: F,
    battles: usize,
}

impl<F> Runner<F> {
    /// Plays one battle. It starts from a copy of both Pokemon and an empty battle, because a battle can change their
    /// form and their moves for the next one.
    fn play<'gm>(
        &mut self,
        pair: [&Pokemon<'gm>; 2],
        baits: [usize; 2],
        plays: [Option<Play>; 2],
    ) -> Result<Outcome, Error>
    where
        F: Fn(usize, &mut Pokemon<'gm>) -> Result<(), Error>,
    {
        let rng = self.battle.rng;
        let mut pk = pair.map(Pokemon::clone);
        self.battle.clear_pokemon();
        for slot in 0..2 {
            self.battle.set_new_pokemon(&mut pk, slot, slot)?;
            (self.prepare)(slot, &mut pk[slot])?;
            pk[slot].bait_shields = baits[slot] as i32;
            pk[slot].play = plays[slot];
        }
        self.battle.simulate(&mut pk)?;
        self.battle.rng = rng;
        self.battles += 1;
        Ok(Outcome {
            rating: (self.rate)(&pk[0], &pk[1]),
            winner: self.battle.winner().slot,
        })
    }

    /// Plays one pair of movesets with all baits.
    fn play_baits<'gm>(&mut self, pair: [&Pokemon<'gm>; 2]) -> Result<BaitOutcomes, Error>
    where
        F: Fn(usize, &mut Pokemon<'gm>) -> Result<(), Error>,
    {
        let mut played = BaitOutcomes::default();
        for (own, row) in played.iter_mut().enumerate() {
            for (other, outcome) in row.iter_mut().enumerate() {
                *outcome = self.play(pair, [own, other], pair.map(|p| p.play))?;
            }
        }
        Ok(played)
    }

    /// Plays one pair of movesets with all plays of each side against the selected play of the other. `shields` are
    /// the ones that each side attacks, and `selected` is the result with the selected plays.
    fn play_plays<'gm>(
        &mut self,
        pair: [&Pokemon<'gm>; 2],
        baits: [usize; 2],
        shields: [i32; 2],
        selected: Outcome,
    ) -> Result<[Vec<PlayRow<'gm>>; 2], Error>
    where
        F: Fn(usize, &mut Pokemon<'gm>) -> Result<(), Error>,
    {
        let mut found = [Vec::new(), Vec::new()];
        for (k, rows) in found.iter_mut().enumerate() {
            let p = pair[k];
            for play in plays(p, shields[k]) {
                let mut both = pair.map(|p| p.play);
                both[k] = play;
                rows.push(PlayRow {
                    moves: play.map(|play| [play.shielded, play.open].map(|slot| slot_id(p, slot))),
                    selected: play == p.play,
                    outcome: if play == p.play {
                        selected
                    } else {
                        self.play(pair, baits, both)?
                    },
                });
            }
            rows.sort_by_key(|row| (row.moves.is_some(), best_first(k, row.outcome)));
        }
        Ok(found)
    }
}

/// The plays of p against a side with `shields`: the choice of the battle logic, and with two or more charged moves
/// each one while the shields are up with each one after that.
fn plays(p: &Pokemon, shields: i32) -> Vec<Option<Play>> {
    let slots: Vec<usize> = (p.charged_moves.iter().enumerate())
        .filter(|&(slot, m)| {
            m.is_some() && p.charged_moves.iter().position(|other| other == m) == Some(slot)
        })
        .map(|(slot, _)| slot)
        .collect();
    let mut plays = vec![None];
    if slots.len() > 1 {
        for &open in &slots {
            let before = if shields > 0 { &slots[..] } else { &[open] };
            plays.extend(before.iter().map(|&shielded| Some(Play { shielded, open })));
        }
    }
    plays
}

/// p with this play. Against no shields, only the second move of a play counts.
fn with_play<'gm>(p: &Pokemon<'gm>, play: Option<Play>, shields: i32) -> Pokemon<'gm> {
    let mut p = p.clone();
    p.play = play.map(|play| Play {
        shielded: if shields > 0 {
            play.shielded
        } else {
            play.open
        },
        ..play
    });
    p
}

/// The most battles for the plays of one pair of movesets. The result of the selected play is known.
fn most_plays(pair: &[Pokemon; 2], shields: [i32; 2]) -> usize {
    let most = |k: usize| {
        let extra = usize::from(pair[k].charged_moves.get(2).is_some());
        let own = pair[k].charged_moves.count();
        match own.max(charged_ids(&pair[k]).len().min(2) + extra) {
            0 | 1 => 0,
            moves if shields[k] > 0 => moves * moves,
            moves => moves,
        }
    };
    most(0) + most(1)
}

/// The id of the charged move in a slot of `plays`.
fn slot_id<'gm>(p: &Pokemon<'gm>, slot: usize) -> &'gm str {
    p.charged_moves.get(slot).map_or("", |m| p.mv(m).id())
}

/// The row of one moveset. `complete` tells if it played all movesets of the other side.
fn row<'gm>(p: &Pokemon<'gm>, t: &Tally, selected: bool, complete: bool) -> Row<'gm> {
    Row {
        moveset: moveset(p),
        selected,
        outcome: t.outcome,
        lowest: t.lowest,
        highest: t.highest,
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
