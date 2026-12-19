//! The Pokemon list and targets for one cup.

use std::collections::HashMap;

use super::{Config, Error, Lists, MoveSelectMode, Setup};
use crate::gamemaster::GameMaster;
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
    let mut list = roster::filtered_species(gm, &arena, Some(cup), &opts, cfg.species.as_deref())?;
    let mut targets = Vec::with_capacity(list.len());
    if !force || !(cup.filter_targets || cup.exclude_low_pokemon) || all.is_none() {
        targets.extend(0..list.len());
        return Ok(Lists { list, targets });
    }

    // Each low score removes the first remaining occurrence of that ID. A
    // target filter removes all occurrences, including duplicate IDs.
    let mut low = HashMap::new();
    for entry in all
        .unwrap_or_default()
        .iter()
        .filter(|e| e.score < LOW_SCORE_CUTOFF)
    {
        *low.entry(entry.species_id.as_str()).or_insert(0usize) += 1;
    }
    let mut index = 0;
    list.retain(|p| {
        if let Some(count) = low.get_mut(p.species_id.as_str()) {
            let exclude = cup.exclude_low_pokemon && *count > 0;
            if exclude {
                *count -= 1;
                if setup.is_custom() {
                    return false;
                }
            }
            if exclude || cup.filter_targets {
                index += 1;
                return true;
            }
        }
        targets.push(index);
        index += 1;
        true
    });
    Ok(Lists { list, targets })
}
