//! `Rank`: each rated Pokemon against each member of a team, in single or average shield mode.

use std::collections::HashSet;
use std::fmt::Write;

use super::matrix::{MatrixPoints, matrix_points};
use super::traits::moveset_string;
use super::{
    CUSTOM_CUP, DEFAULT_LEVEL_CAP, Error, RATING_DIRECTION, SCORE_MID, Settings,
    apply_settings_to_pokemon, average_shield_rating, cmp_f64, cup_level_cap, match_rating,
    matchup_scores, meta_weight,
};
use crate::battle::{Battle, Timeline, TimelineEvent};
use crate::damage::Type;
use crate::gamemaster::{Cup, GameMaster, GroupEntry, RankingEntry};
use crate::pokemon::{Arena, ChargedSlots, MoveId, Pokemon, select_recommended_moveset};
use crate::roster::{self, ListOptions};

/// The purpose of a rank call. It selects the move and settings rules and, through the sticky context of the
/// `Ranker`, the sort order. `None` (multi-battle, partner Pokemon) keeps the sticky context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    None,
    TeamBuilder,
    TeamCounters,
    TeamAlternatives,
    Matrix,
    Battle,
}

/// The shields of the battles of a matchup: each side's own `Settings` (single), or the 0-0 and 1-1 battles
/// combined by `average_shield_rating` (average).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShieldMode {
    Single,
    Average,
}

/// How a matrix shows a rating: as it is (row), or as 1000 - rating (column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixDirection {
    Row,
    Column,
}

/// The moves of a rated Pokemon when its row started (empty charged slots kept).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moveset {
    pub fast_move: MoveId,
    pub charged_moves: ChargedSlots,
}

/// The result of a rated Pokemon against one team member (`opponent`, a list index).
#[derive(Clone, Debug, PartialEq)]
pub struct Matchup {
    pub opponent: usize,
    pub rating: i32,
    pub score: f64,
    /// The matchup score. The candidate averages the alternative scores separately.
    pub alternative_score: f64,
    /// The duration of the last battle of the matchup (ms).
    pub time: i32,
    /// Only in the matrix context.
    pub matrix: Option<MatrixPoints>,
    /// The timeline of the last battle of the matchup, with `Ranker::keep_timeline`.
    pub timeline: Vec<TimelineEvent>,
}

/// One rated Pokemon (`pokemon`, a list index).
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub pokemon: usize,
    pub species_id: String,
    pub species_name: String,
    pub types: [Type; 2],
    /// The floor of the mean rating against the team.
    pub rating: i32,
    /// The rating of the LAST team member against this Pokemon.
    pub op_rating: i32,
    /// The mean matchup score.
    pub score: f64,
    /// The mean matchup alternative score.
    pub matchup_alt_score: f64,
    /// The overall ranking score of the recommended moveset; 0 when none was selected.
    pub overall: f64,
    /// The position in the list of rated Pokemon.
    pub index: usize,
    pub moveset: Moveset,
    pub matchups: Vec<Matchup>,
}

/// The result of `rank`. `team_ratings[n]` are the ratings of team member n against each rated Pokemon,
/// highest first.
#[derive(Clone, Debug, PartialEq)]
pub struct RankResult {
    pub rankings: Vec<Candidate>,
    pub team_ratings: Vec<Vec<i32>>,
    pub csv: String,
}

/// The battles of a `rank` call.
#[derive(Clone, Copy, Debug)]
pub struct League<'c> {
    pub cp: i32,
    /// The level cap of the battles, when the gamemaster cup has none.
    pub level_cap: Option<f64>,
    /// A cup that is not custom must be in the gamemaster.
    pub cup: &'c Cup,
}

/// Rates teams. It holds one page session: the sticky context, the accumulated CSV text and the settings
/// persist across `rank` calls.
#[derive(Clone, Debug)]
pub struct Ranker<'a> {
    pub gm: &'a GameMaster,
    /// The overall ranking file of the format (recommended movesets read it).
    pub rankings: Option<&'a [RankingEntry]>,
    /// The list indexes of the Pokemon to rate; empty = every Pokemon of the cup.
    pub targets: Vec<usize>,
    pub shield_mode: ShieldMode,
    /// Index 0 is the team. Index 1 is the rated Pokemon.
    pub overrides: [Settings; 2],
    /// Give the rated Pokemon their recommended movesets.
    pub recommend_move_usage: bool,
    /// Weight the counter and alternative scores by meta relevance.
    pub prioritize_meta: bool,
    /// The species ids of the meta group.
    pub meta_group: HashSet<String>,
    /// The last context given to `rank`.
    pub sticky_context: Context,
    pub matrix_direction: MatrixDirection,
    /// The CSV text; a rank call with a one-member team starts it again.
    pub csv: String,
    /// Each matchup keeps the timeline of its last battle.
    pub keep_timeline: bool,
}

impl<'a> Ranker<'a> {
    /// `New`: a ranker with the default settings.
    pub fn new(gm: &'a GameMaster, rankings: Option<&'a [RankingEntry]>) -> Ranker<'a> {
        Ranker {
            gm,
            rankings,
            targets: Vec::new(),
            shield_mode: ShieldMode::Single,
            overrides: [Settings::default(); 2],
            recommend_move_usage: true,
            prioritize_meta: true,
            meta_group: HashSet::new(),
            sticky_context: Context::TeamBuilder,
            matrix_direction: MatrixDirection::Row,
            csv: String::new(),
            keep_timeline: false,
        }
    }

    /// `SetMetaGroup`: the meta group from the entries of a group file.
    pub fn set_meta_group(&mut self, entries: &[GroupEntry]) {
        self.meta_group = entries.iter().map(|e| e.species_id.clone()).collect();
    }

    /// `Rank`: each target (`targets`, or every Pokemon of the cup that is not in `exclusion`, added to the
    /// list) against each team member. `ctx` sets the sticky context unless it is `Context::None`; the sticky context selects the sort
    /// order (by score for the team builder and counters, by rating ascending for battle, else the list order).
    pub fn rank(
        &mut self,
        pk: &mut Vec<Pokemon<'a>>,
        team: &[usize],
        league: &League,
        exclusion: &[String],
        ctx: Context,
    ) -> Result<RankResult, Error> {
        if ctx != Context::None {
            self.sticky_context = ctx;
        }
        if team.is_empty() {
            return Err(Error::EmptyTeam);
        }
        let League { cp, cup, .. } = *league;
        let (arena_cup, level_cap) = self.arena_cup(cup, league.level_cap)?;
        let mut battle = Battle::new();
        battle.cp = cp;
        battle.level_cap = level_cap;

        if team.len() == 1 {
            self.csv = "Pokemon,Battle Rating,Energy Remaining,HP Remaining".to_string();
        }
        let mut list = if self.targets.is_empty() && ctx != Context::Matrix {
            let o = ListOptions {
                include: &cup.include,
                exclude: &cup.exclude,
                ..ListOptions::default()
            };
            let arena = Arena::new(cp, level_cap);
            let built = roster::filtered_list(self.gm, &arena, Some(arena_cup), &o)?;
            let start = pk.len();
            pk.extend(built);
            (start..pk.len()).collect()
        } else {
            self.targets.clone()
        };
        list.retain(|&i| !exclusion.contains(&pk[i].species_id));

        let mut run = Run {
            battle,
            team,
            ctx,
            shields: match self.shield_mode {
                ShieldMode::Single => &[[self.overrides[0].shields, self.overrides[1].shields]],
                ShieldMode::Average => &[[0, 0], [1, 1]],
            },
            team_ratings: vec![Vec::with_capacity(list.len()); team.len()],
            csv: std::mem::take(&mut self.csv),
        };
        let mut rankings = Vec::with_capacity(list.len());
        for (index, &p) in list.iter().enumerate() {
            rankings.push(self.candidate(&mut run, pk, index, p)?);
        }
        self.csv = run.csv;

        match self.sticky_context {
            Context::TeamBuilder | Context::TeamCounters => {
                rankings.sort_by(|a: &Candidate, b: &Candidate| cmp_f64(b.score, a.score))
            }
            Context::Battle => rankings.sort_by_key(|c| c.rating),
            _ => {}
        }
        // The team's matchups from best to worst.
        for r in &mut run.team_ratings {
            r.sort_by(|a, b| b.cmp(a));
        }
        Ok(RankResult {
            rankings,
            team_ratings: run.team_ratings,
            csv: self.csv.clone(),
        })
    }

    /// The cup of the arena with its level cap: the gamemaster cup of the name (its level cap applies), or the
    /// custom cup.
    fn arena_cup<'c>(&self, cup: &'c Cup, level_cap: Option<f64>) -> Result<(&'c Cup, f64), Error>
    where
        'a: 'c,
    {
        if cup.name == CUSTOM_CUP {
            return Ok((cup, level_cap.unwrap_or(DEFAULT_LEVEL_CAP)));
        }
        let c = self
            .gm
            .cup_by_name(&cup.name)
            .ok_or_else(|| Error::UnknownCup(cup.name.clone()))?;
        let l = cup_level_cap(c).or(level_cap).unwrap_or(DEFAULT_LEVEL_CAP);
        Ok((c, l))
    }

    /// The row of rated Pokemon p: its battles against each team member.
    fn candidate(
        &self,
        run: &mut Run,
        pk: &mut [Pokemon<'a>],
        index: usize,
        p: usize,
    ) -> Result<Candidate, Error> {
        if self.targets.is_empty() && self.recommend_move_usage {
            let arena = run.battle.arena(pk, p);
            select_recommended_moveset(&mut pk[p], self.rankings, &arena)?;
        }
        let text = moveset_string(&pk[p])?;
        write!(run.csv, "\n{} {text}", pk[p].species_name).unwrap();
        // The battles can change the form, and with it these values.
        let (species_id, types) = (pk[p].species_id.clone(), pk[p].types);
        let moveset = Moveset {
            fast_move: pk[p].fast_move.ok_or(Error::NoFastMove)?,
            charged_moves: pk[p].charged_moves,
        };

        let mut matchups = Vec::with_capacity(run.team.len());
        let (mut rating, mut score, mut alt_score) = (0.0, 0.0, 0.0);
        let mut op_rating = 0;
        for (n, &o) in run.team.iter().enumerate() {
            self.prepare_matchup(run, pk, p, o)?;
            let r = self.battle_ratings(run, pk, p, o)?;
            write!(run.csv, ",{},{},{}", r.opponent, pk[o].energy, pk[o].hp).unwrap();
            run.team_ratings[n].push(r.opponent);
            op_rating = r.opponent;
            rating += f64::from(r.rated);

            let (matchup, alt) = self.matchup(run, pk, p, o, r)?;
            score += matchup.score;
            alt_score += alt;
            matchups.push(matchup);
        }

        let team_len = run.team.len() as f64;
        Ok(Candidate {
            pokemon: p,
            species_id,
            species_name: pk[p].species_name.to_string(),
            types,
            rating: (rating / team_len).floor() as i32,
            op_rating,
            score: score / team_len,
            matchup_alt_score: alt_score / team_len,
            overall: pk[p].overall,
            index,
            moveset,
            matchups,
        })
    }

    /// Puts rated Pokemon p and team member o in the battle, with their recommended moves and settings.
    fn prepare_matchup(
        &self,
        run: &mut Run,
        pk: &mut [Pokemon<'a>],
        p: usize,
        o: usize,
    ) -> Result<(), Error> {
        let b = &mut run.battle;
        pk[o].index = 1;
        b.set_new_pokemon(pk, p, 0)?;
        b.set_new_pokemon(pk, o, 1)?;

        // Force best moves on counters but not on the user's selected Pokemon.
        let selected = matches!(run.ctx, Context::TeamCounters | Context::Matrix);
        if !selected && run.team.len() > 1 && self.recommend_move_usage {
            let arena = b.arena(pk, o);
            select_recommended_moveset(&mut pk[o], self.rankings, &arena)?;
        }
        apply_settings_to_pokemon(&self.overrides[1], &mut pk[p])?;
        if selected {
            apply_settings_to_pokemon(&self.overrides[0], &mut pk[o])?;
        }
        if self.overrides[1].bait != 1 {
            pk[p].is_custom = true;
        }
        if self.overrides[0].bait != 1 {
            pk[o].is_custom = true;
        }
        if pk[p].stats.hp <= 0 || pk[o].stats.hp <= 0 {
            let (a, d) = (pk[p].species_id.clone(), pk[o].species_id.clone());
            return Err(Error::NoMaxHp(a, d));
        }
        Ok(())
    }

    /// Simulates the battles of a matchup, one for each shield test.
    fn battle_ratings(
        &self,
        run: &mut Run,
        pk: &mut [Pokemon<'a>],
        p: usize,
        o: usize,
    ) -> Result<BattleRatings, Error> {
        let mut rated = [0; 2];
        let mut op_sum = 0.0;
        let mut timeline = Timeline::default();
        for (k, shields) in run.shields.iter().enumerate() {
            pk[p].set_shields(shields[1]);
            pk[o].set_shields(shields[0]);
            if self.keep_timeline {
                run.battle.simulate_observed(pk, &mut timeline)?;
            } else {
                run.battle.simulate(pk)?;
            }
            let (x, y) = (&pk[p], &pk[o]);
            rated[k] = match_rating(x.hp, x.stats.hp, y.hp, y.stats.hp);
            op_sum += f64::from(match_rating(y.hp, y.stats.hp, x.hp, x.stats.hp));
        }
        Ok(BattleRatings {
            rated: match self.shield_mode {
                ShieldMode::Single => rated[0],
                ShieldMode::Average => average_shield_rating(rated[0], rated[1]),
            },
            opponent: (op_sum / run.shields.len() as f64).floor() as i32,
            timeline,
        })
    }

    /// The result of a played matchup and its alternative score. It resets both Pokemon.
    fn matchup(
        &self,
        run: &Run,
        pk: &mut [Pokemon<'a>],
        p: usize,
        o: usize,
        r: BattleRatings,
    ) -> Result<(Matchup, f64), Error> {
        let b = &run.battle;
        let (mut score, mut alt) = matchup_scores(f64::from(r.rated));
        // Factor in meta relevance.
        if matches!(run.ctx, Context::TeamCounters | Context::TeamAlternatives)
            && score > SCORE_MID
            && self.prioritize_meta
        {
            let is_meta = self.meta_group.contains(&pk[p].species_id);
            (score, alt) = meta_weight(score, alt, is_meta);
        }
        let mut matrix = None;
        if run.ctx == Context::Matrix {
            reset_pair(b, pk, p, o)?;
            let (ap, ao) = (b.arena(pk, p), b.arena(pk, o));
            matrix = Some(matrix_points(&pk[p], &pk[o], &ap, &ao)?);
        }
        reset_pair(b, pk, p, o)?;
        let matchup = Matchup {
            opponent: o,
            rating: match self.matrix_direction {
                MatrixDirection::Row => r.rated,
                MatrixDirection::Column => RATING_DIRECTION - r.rated,
            },
            score,
            alternative_score: score,
            time: b.duration(),
            matrix,
            timeline: r.timeline.events,
        };
        Ok((matchup, alt))
    }
}

/// One `rank` call: its battle and inputs, and the output that each row adds to.
struct Run<'t> {
    battle: Battle,
    team: &'t [usize],
    ctx: Context,
    /// The shield counts of each battle: [0] the team member, [1] the rated Pokemon.
    shields: &'t [[i32; 2]],
    team_ratings: Vec<Vec<i32>>,
    csv: String,
}

/// The ratings of the battles of one matchup, and the timeline of the last one.
struct BattleRatings {
    rated: i32,
    opponent: i32,
    timeline: Timeline,
}

/// `p.Reset(false)` then `o.Reset(false)`, each against the other as it is then.
fn reset_pair(b: &Battle, pk: &mut [Pokemon], p: usize, o: usize) -> Result<(), Error> {
    let arena = b.arena(pk, p);
    pk[p].reset(false, &arena)?;
    let arena = b.arena(pk, o);
    pk[o].reset(false, &arena)?;
    Ok(())
}
