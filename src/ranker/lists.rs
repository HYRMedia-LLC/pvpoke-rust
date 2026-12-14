//! The Pokemon list and targets for one cup.

use super::{Config, Error, Lists, MoveSelectMode, Setup};
use crate::gamemaster::{GameMaster, RankingEntry};
use crate::roster::{self, ListOptions};

/// An overall score below this marks a low performer.
const LOW_SCORE_CUTOFF: f64 = 70.0;

/// `buildLists`: the eligible Pokemon of the cup in gamemaster order and the targets.
///
/// Force mode selects the moves from the ranking data and the override sets. Its targets leave out the low
/// performers of the "all" overall file when the cup filters its targets, and every low performer when the
/// cup excludes low Pokemon; a custom cup leaves them out of the Pokemon list too. Auto mode keeps the default
/// moves and ranks every Pokemon against every Pokemon. `Config::species` keeps only its species in both.
pub(super) fn build<'gm>(
    gm: &'gm GameMaster,
    setup: &Setup,
    cfg: &Config,
) -> Result<Lists<'gm>, Error> {
    let cup = &setup.cup;
    let arena = setup.arena();
    let all = cfg.all_overall.as_deref();
    let force = setup.mode == MoveSelectMode::Force;

    let opts = ListOptions {
        include: &cup.include,
        exclude: &cup.exclude,
        ranking_data: if force { setup.ranking_data } else { None },
        overrides: force.then_some(setup.overrides.as_slice()),
        ..ListOptions::default()
    };
    let built = roster::filtered_list(gm, &arena, Some(cup), &opts)?;
    let ids: Vec<String> = built.iter().map(|p| p.species_id.clone()).collect();

    // Indexes into `built`.
    let mut list: Vec<usize> = (0..built.len()).collect();
    let mut targets: Vec<usize> = list.clone();
    if force {
        let low = low_pokemon(all.unwrap_or_default());
        if cup.filter_targets {
            targets.retain(|&k| !low.contains(&ids[k].as_str()));
        }
        if cup.exclude_low_pokemon && all.is_some() {
            for lp in &low {
                if setup.is_custom() {
                    remove_first(&mut list, |k| ids[k] == *lp);
                }
                remove_first(&mut targets, |k| ids[k] == *lp);
            }
        }
    }
    if let Some(species) = &cfg.species {
        let keep = |k: &usize| species.contains(&ids[*k]);
        list.retain(keep);
        if force {
            targets.retain(keep);
        } else {
            targets.clone_from(&list);
        }
    }

    // The targets are a subset of the list: each one becomes a list index.
    let targets = targets
        .iter()
        .map(|t| {
            list.iter()
                .position(|k| k == t)
                .expect("every target is in the Pokemon list")
        })
        .collect();
    let mut keep = vec![false; built.len()];
    for &k in &list {
        keep[k] = true;
    }
    let list = built
        .into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect();
    Ok(Lists { list, targets })
}

/// `lowPokemon`: the species of the entries with a score below 70, in file order.
fn low_pokemon(entries: &[RankingEntry]) -> Vec<&str> {
    entries
        .iter()
        .filter(|e| e.score < LOW_SCORE_CUTOFF)
        .map(|e| e.species_id.as_str())
        .collect()
}

/// Removes the first element that matches.
fn remove_first(v: &mut Vec<usize>, matches: impl Fn(usize) -> bool) {
    if let Some(i) = v.iter().position(|&k| matches(k)) {
        v.remove(i);
    }
}
