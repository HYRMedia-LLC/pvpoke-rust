//! The damage values of the matrix context.

use super::Error;
use crate::damage::{self, NUM_TYPES};
use crate::gamemaster::Trigger;
use crate::pokemon::{Arena, Move, MoveId, Pokemon};

/// The damage values of the matrix context, from the start stats of both Pokemon: the damage of the rated
/// Pokemon's moves to the team member (`breakpoint*`) and of the team member's moves to the rated Pokemon
/// (`bulkpoint*`). A charged move value is `None` when the slot does not exist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatrixPoints {
    pub breakpoint: i32,
    pub bulkpoint: i32,
    pub breakpoint_cm1: Option<i32>,
    pub breakpoint_cm2: Option<i32>,
    pub bulkpoint_cm1: Option<i32>,
    pub bulkpoint_cm2: Option<i32>,
    /// The attack of the rated Pokemon minus the attack of the team member.
    pub atk_differential: f64,
}

/// `matrixPoints`: the matrix damage values after both Pokemon were reset. `ap` and `ao` are the arenas of p
/// and o.
pub(super) fn matrix_points(
    p: &Pokemon,
    o: &Pokemon,
    ap: &Arena,
    ao: &Arena,
) -> Result<MatrixPoints, Error> {
    let (Some(pf), Some(of)) = (p.fast_move, o.fast_move) else {
        return Err(Error::NoFastMove);
    };
    let charged = |att: &Pokemon, def: &Pokemon, arena: &Arena, slot: usize| {
        if slot >= att.charged_moves.len() {
            return Ok(None);
        }
        let m = att.charged_moves.get(slot).ok_or(Error::NilChargedMove)?;
        move_damage(att, def, arena, m).map(Some)
    };
    Ok(MatrixPoints {
        atk_differential: p.stats.atk - o.stats.atk,
        breakpoint: move_damage(p, o, ap, pf)?,
        bulkpoint: move_damage(o, p, ao, of)?,
        breakpoint_cm1: charged(p, o, ap, 0)?,
        breakpoint_cm2: charged(p, o, ap, 1)?,
        bulkpoint_cm1: charged(o, p, ao, 0)?,
        bulkpoint_cm2: charged(o, p, ao, 1)?,
    })
}

/// The damage of move m of att to def from their start stats.
fn move_damage(att: &Pokemon, def: &Pokemon, arena: &Arena, m: MoveId) -> Result<i32, Error> {
    let mv = att.mv(m);
    let t = mv
        .move_type()
        .index()
        .filter(|&i| i < NUM_TYPES)
        .ok_or_else(|| Error::MoveType(mv.id().to_string()))?;
    damage_by_stats(
        att,
        def,
        att.effective_stat(0, false),
        def.effective_stat(1, false),
        def.type_eff[t],
        mv,
        arena,
    )
}

/// `DamageByStats`: the damage of move m for explicit attack and defense stats and type effectiveness. A
/// form-changing attacker whose form changes on a charged move uses the attack of its other form (at the
/// arena's league) for charged moves; a mega move of a mega Pokemon gets the mega bonus.
pub fn damage_by_stats(
    attacker: &Pokemon,
    defender: &Pokemon,
    attack: f64,
    defense: f64,
    effectiveness: f64,
    m: &Move,
    arena: &Arena,
) -> Result<i32, Error> {
    let mut attack = attack;
    if let Some(fc) = attacker.form_change
        && fc.trigger == Trigger::ActivateCharged
        && m.charged
    {
        let id = fc.alternative_form_id.as_deref().unwrap_or("");
        let fs = attacker
            .form_stats(id, arena)
            .ok_or(crate::pokemon::Error::NoFormStats)?;
        attack = fs.atk;
    }
    let mega = damage::mega_multiplier(
        attacker.data.has_tag("mega") && m.is_mega_move(),
        attacker.mega_level,
    );
    if m.percent_max_hp {
        return Ok(damage::percent_max_hp(m.power(), defender.stats.hp));
    }
    Ok(damage::by_stats(
        m.power(),
        m.stab,
        attack,
        defense,
        mega,
        effectiveness,
    ))
}
