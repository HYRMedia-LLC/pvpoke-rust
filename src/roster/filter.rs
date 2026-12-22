//! The cup filters.

use crate::gamemaster::{Filter, FilterType, PokemonData};
use crate::pokemon::{Pokemon, knows_move, knows_move_type};

/// Whether a filter of the lists is a move or move type filter with values: these read the move pools of the
/// built Pokemon (a filter with no values reads nothing and matches nothing).
pub(super) fn reads_move_pools(lists: &[&[Filter]; 2]) -> bool {
    lists.iter().flat_map(|l| l.iter()).any(|f| {
        matches!(f.filter_type, FilterType::Move | FilterType::MoveType) && !f.values.is_empty()
    })
}

/// The include and exclude filters of the cup on the gamemaster entry d of species id. The move and move type
/// filters read the move pools of p, the Pokemon built from d; p can be `None` when no filter reads them.
///
/// The include filters must all match (`filters_matched >= required_filters`); a filter of another league does
/// not count. Tag, move and move type filters add one per matching value; an id match adds len(filters), and
/// an id filter in a list of several include filters lowers `required_filters`. An include by id overrides
/// every exclude filter. A filter of an unknown type never matches.
pub(super) fn passes_filters(
    d: &PokemonData,
    id: &str,
    p: Option<&Pokemon>,
    cp: i32,
    lists: &[&[Filter]; 2],
) -> bool {
    let mut allowed = false;
    let mut include_id_filter = false;
    let pokemon = || p.expect("a move filter needs the built Pokemon");

    for (n, filters) in lists.iter().enumerate() {
        let include = n == 0;
        let mut matched = 0usize;
        let mut required = filters.len() as isize;

        for f in filters.iter() {
            if !f.leagues.is_empty() && !f.leagues.contains(&cp) {
                required -= 1;
                continue;
            }
            let has_value = |v: &str| f.values.iter().any(|s| s == v);
            let has_number = |x: f64| f.numbers.contains(&x);
            match f.filter_type {
                FilterType::Type => {
                    if has_value(d.types[0].as_str()) || has_value(d.types[1].as_str()) {
                        matched += 1;
                    }
                }
                FilterType::Dex => {
                    // Ranges in pairs of values.
                    let dex = f64::from(d.dex);
                    let (ranges, _) = f.numbers.as_chunks::<2>();
                    if ranges.iter().any(|&[lo, hi]| dex >= lo && dex <= hi) {
                        matched += 1;
                    }
                }
                FilterType::Tag => matched += f.values.iter().filter(|v| d.has_tag(v)).count(),
                FilterType::Cost => {
                    if d.third_move_cost
                        .is_some_and(|c| c != 0 && has_number(f64::from(c)))
                    {
                        matched += 1;
                    }
                }
                FilterType::Distance => {
                    if has_number(f64::from(d.buddy_distance)) {
                        matched += 1;
                    }
                }
                FilterType::Evolution => {
                    if has_number(f64::from(d.evolution_stage())) {
                        matched += 1;
                    }
                }
                FilterType::Id => {
                    if include && filters.len() > 1 {
                        required -= 1;
                    }
                    // An exclude (or an include with shadows) also matches the Shadow and XS forms of an id.
                    let test_id = if !include || f.include_shadows {
                        id.replacen("_shadow", "", 1).replacen("_xs", "", 1)
                    } else {
                        id.to_string()
                    };
                    if has_value(&test_id) || has_value(id) {
                        matched += filters.len();
                        if include {
                            include_id_filter = true;
                        }
                    }
                }
                FilterType::Move => {
                    matched += f.values.iter().filter(|v| knows_move(pokemon(), v)).count()
                }
                FilterType::MoveType => {
                    matched += f
                        .values
                        .iter()
                        .filter(|v| knows_move_type(pokemon(), v))
                        .count()
                }
                FilterType::Other => {}
            }
        }

        if include && matched as isize >= required {
            allowed = true;
        }
        if !include && matched > 0 && !include_id_filter {
            allowed = false;
        }
    }
    allowed
}
