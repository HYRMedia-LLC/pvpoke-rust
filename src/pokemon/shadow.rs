//! The shadow and purified forms of a Pokemon.

use std::borrow::Cow;

use super::select::{add_new_move, knows_move, remove_move};
use super::{Arena, Error, MoveSlot, Pokemon, ShadowType, refresh_special, stats_changed};
use crate::damage::{SHADOW_ATK, SHADOW_DEF};

/// `SetShadowType`: shadow as `set_shadow`; normal and purified reset the multipliers and, when the name
/// contains " (Shadow)", strip it and remove FRUSTRATION from the charged pool (`remove_move`). The stats do
/// not change.
pub fn set_shadow_type(p: &mut Pokemon, t: ShadowType, arena: &Arena) -> Result<(), Error> {
    if t == ShadowType::Shadow {
        return set_shadow(p, arena);
    }
    p.shadow_type = t;
    stats_changed(p);
    p.shadow_atk_mult = 1.0;
    p.shadow_def_mult = 1.0;
    if p.species_name.contains(" (Shadow)") {
        p.species_name = Cow::Owned(p.species_name.replacen(" (Shadow)", "", 1));
        refresh_special(p);
        remove_move(p, "FRUSTRATION");
    }
    Ok(())
}

/// `SetShadowType(ShadowTypeShadow)`: the shadow multipliers and, unless the species name already contains
/// "Shadow", " (Shadow)" in the name and FRUSTRATION at the end of the charged pool (not selected). The
/// stats do not change; `effective_stat` applies the multipliers.
pub(super) fn set_shadow(p: &mut Pokemon, arena: &Arena) -> Result<(), Error> {
    p.shadow_type = ShadowType::Shadow;
    stats_changed(p);
    p.shadow_atk_mult = SHADOW_ATK;
    p.shadow_def_mult = SHADOW_DEF;
    if !p.species_name.contains("Shadow") {
        p.species_name = Cow::Owned(format!("{} (Shadow)", p.species_name));
        refresh_special(p);
        if !knows_move(p, "FRUSTRATION") {
            add_new_move(p, "FRUSTRATION", MoveSlot::Charged, false, 0, arena)?;
        }
    }
    Ok(())
}
