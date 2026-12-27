//! Scenario and overall rankings for named and custom cups.

use std::collections::HashSet;

use super::output::RankEntry;
use super::overall::{OVERALL_CATEGORIES, OverallResult, build_overall};
use super::{CUSTOM_CUP, Config, Error, MoveSelectMode, RunOptions, RunResult, run};
use crate::gamemaster::{
    self, Cup, GameMaster, MoveUsageBlock, OverrideEntry, OverrideSet, RankingEntry, Scenario,
    override_path, ranking_path,
};
use crate::pokemon::MoveUse;

/// The leagues whose "all" overall ranking PvPoke's ranking reads for every cup.
const ALL_OVERALL_CPS: [i32; 3] = [1500, 2500, 10000];

/// `Pipeline`: `run` (the five scenario rankings), then `build_overall_from` on them.
pub fn pipeline<'gm>(
    gm: &'gm GameMaster,
    cfg: &Config,
    opt: RunOptions,
) -> Result<(RunResult<'gm>, OverallResult<'gm>), Error> {
    let res = run(gm, cfg, opt)?;
    let ov = build_overall_from(gm, cfg, &res)?;
    Ok((res, ov))
}

/// `BuildOverallFrom`: the overall ranking from the five scenario rankings of a result (the last one of each
/// slug), with the cup, CP and override sets of cfg (the editor scores).
pub fn build_overall_from<'gm>(
    gm: &'gm GameMaster,
    cfg: &Config,
    res: &RunResult<'gm>,
) -> Result<OverallResult<'gm>, Error> {
    let mut cats: [Option<&[RankEntry<'gm>]>; 5] = [None; 5];
    for sr in &res.scenarios {
        if let Some(i) = OVERALL_CATEGORIES.iter().position(|c| *c == sr.slug) {
            cats[i] = Some(&sr.entries);
        }
    }
    let [Some(a), Some(b), Some(c), Some(d), Some(e)] = cats else {
        return Err(Error::PipelineScenarios);
    };
    build_overall(gm, &cfg.cup.name, cfg.cp, [a, b, c, d, e], &cfg.overrides)
}

/// `CustomConfig`: the custom cup (name `CUSTOM_CUP`) at cp on the default path of PvPoke's custom rankings
/// page ("use default movesets"): force mode with `all`, the overall ranking of the "all" cup at cp, as the
/// ranking data and as the low-performer list, and one override set of the cup: the entries of `own`, then one
/// entry per entry of the ranking data with its moveset.
/// The "all" cup has no Megas. The ranking data also gets the entries of `mega`, the overall ranking of the
/// "mega" cup at cp, for the species that `all` does not have. `None` leaves the page's own movesets: the
/// ranker selects the moves of each Mega. The low-performer list stays `all`.
pub fn custom_config(
    cup: Cup,
    cp: i32,
    all: Option<Vec<RankingEntry>>,
    mega: Option<Vec<RankingEntry>>,
    own: Vec<OverrideEntry>,
) -> Config {
    let ranking = all.clone().map(|all| add_missing(all, mega));
    let mut entries = own;
    for e in ranking.iter().flatten() {
        let (fast, charged) = match e.moveset.split_first() {
            Some((f, rest)) => (
                Some(f.clone()).filter(|f| !f.is_empty()),
                Some(rest.to_vec()),
            ),
            None => (None, None),
        };
        entries.push(OverrideEntry {
            species_id: e.species_id.clone(),
            fast_move: fast,
            fast_move_array: false,
            charged_moves: charged,
            extra_charged_moves: Vec::new(),
            weight: None,
            editor_score: None,
            editor_notes: None,
        });
    }
    let mut cfg = Config::new(cp, cup);
    cfg.ranking_data = ranking;
    cfg.all_overall = all;
    cfg.overrides = vec![OverrideSet {
        league: cp,
        cup: CUSTOM_CUP.to_string(),
        pokemon: entries,
    }];
    cfg
}

/// The entries of `all`, then the entries of `mega` for the species that `all` does not have.
fn add_missing(mut all: Vec<RankingEntry>, mega: Option<Vec<RankingEntry>>) -> Vec<RankingEntry> {
    let mut missing = mega.unwrap_or_default();
    let known: HashSet<&str> = all.iter().map(|e| e.species_id.as_str()).collect();
    missing.retain(|e| !known.contains(e.species_id.as_str()));
    all.extend(missing);
    all
}

/// The one scenario of PvPoke's custom rankings page: the auto run of its auto path ranks it.
pub fn page_scenario() -> Scenario {
    Scenario {
        slug: "custom".to_string(),
        shields: [1, 1],
        energy: [0, 0],
    }
}

/// The auto run of the auto path of the custom rankings page ("use default movesets" off): auto mode on the
/// page's one scenario, without overrides, with `all` as the low-performer list. `ranking_data` of its
/// result is the ranking data of the force run that follows.
pub fn auto_config(cup: Cup, cp: i32, all: Option<Vec<RankingEntry>>) -> Config {
    let mut cfg = Config::new(cp, cup);
    cfg.all_overall = all;
    cfg.move_select_mode = MoveSelectMode::Auto;
    cfg.scenarios = Some(vec![page_scenario()]);
    cfg
}

/// The force run of the auto path of the custom rankings page: it plays the auto run of `auto_config`, and
/// its entries are the ranking data of the returned config (no overrides, `all` as the low-performer list).
pub fn custom_auto_config(
    gm: &GameMaster,
    cup: Cup,
    cp: i32,
    all: Option<Vec<RankingEntry>>,
    opt: RunOptions,
) -> Result<Config, Error> {
    let res = run(gm, &auto_config(cup.clone(), cp, all.clone()), opt)?;
    let mut cfg = Config::new(cp, cup);
    cfg.ranking_data = Some(ranking_data(&res.scenarios[0].entries));
    cfg.all_overall = all;
    Ok(cfg)
}

/// The entries of a ranking as ranking data (the page passes the results of the auto run to the force run):
/// species, name, score (0 without a value), moveset and move usage.
pub fn ranking_data(entries: &[RankEntry]) -> Vec<RankingEntry> {
    let uses = |l: &[MoveUse]| -> Vec<gamemaster::MoveUse> {
        l.iter()
            .map(|u| gamemaster::MoveUse {
                move_id: u.move_id.to_string(),
                uses: u.uses,
            })
            .collect()
    };
    entries
        .iter()
        .map(|e| RankingEntry {
            species_id: e.species_id.clone(),
            species_name: e.species_name.clone(),
            score: e.score.unwrap_or(0.0),
            scores: Vec::new(),
            moveset: e.moveset.ids.clone(),
            moves: MoveUsageBlock {
                fast_moves: uses(&e.moves.fast),
                charged_moves: uses(&e.moves.charged),
                extra_charged_moves: uses(&e.moves.extra),
            },
        })
        .collect()
}

/// A reader of the data directory: the bytes of a file by its path relative to the directory, `None` when the
/// file does not exist.
pub type Read<'a> = dyn FnMut(&str) -> Result<Option<Vec<u8>>, String> + 'a;

/// Read a cup and its move overrides from PvPoke's data directory.
/// Use the cup alias for the overall rankings. The "all" rankings supply
/// the list of low-scoring Pokemon at CP 1500, 2500 and 10000.
/// A cup that leaves these Pokemon out of its targets gives an error without that list.
pub fn sources_config(
    gm: &GameMaster,
    cup: &str,
    cp: i32,
    read: &mut Read,
) -> Result<Config, Error> {
    let c = gm
        .cup_by_name(cup)
        .ok_or_else(|| Error::UnknownCup(cup.to_string()))?;
    let alias = c.ranking_cup();
    let mut cfg = Config::new(cp, c.clone());
    cfg.exclude_low = Some(c.exclude_low_pokemon);

    let data = overall_file(read, alias, cp)?
        .ok_or_else(|| Error::NoRankingData(overall_path(alias, cp)))?;
    if alias == "all" {
        cfg.all_overall = Some(data.clone());
    } else if ALL_OVERALL_CPS.contains(&cp) {
        cfg.all_overall = overall_file(read, "all", cp)?;
        if cfg.all_overall.is_none() && (c.exclude_low_pokemon || c.filter_targets) {
            return Err(Error::NoRankingData(overall_path("all", cp)));
        }
    }
    cfg.ranking_data = Some(data);

    for (c, p) in [("all", 1500), (cup, cp)] {
        let path = override_path(c, p);
        if let Some(b) = read(&path).map_err(Error::Data)? {
            let pokemon =
                gamemaster::overrides(&b).map_err(|e| Error::Data(format!("{path}: {e}")))?;
            cfg.overrides.push(OverrideSet {
                league: p,
                cup: c.to_string(),
                pokemon,
            });
        }
    }
    Ok(cfg)
}

/// The path of an overall ranking in the data directory.
pub fn overall_path(cup: &str, cp: i32) -> String {
    ranking_path(cup, "overall", cp)
}

/// The entries of an overall ranking file, `None` when it does not exist.
pub fn overall_file(
    read: &mut Read,
    cup: &str,
    cp: i32,
) -> Result<Option<Vec<RankingEntry>>, Error> {
    let path = overall_path(cup, cp);
    let Some(b) = read(&path).map_err(Error::Data)? else {
        return Ok(None);
    };
    gamemaster::rankings(&b)
        .map(Some)
        .map_err(|e| Error::Data(format!("{path}: {e}")))
}
