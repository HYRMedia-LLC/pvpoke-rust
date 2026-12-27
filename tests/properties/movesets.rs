//! The selection of a whole moveset.

use pvpoke_rust::gamemaster::{LEAGUES, MoveUsageBlock, RankingEntry};
use pvpoke_rust::pokemon::*;

use crate::draws::{Draws, check};
use crate::{GM, built};

type Slots = (Option<&'static str>, Vec<Option<&'static str>>);

fn slots(p: &Pokemon<'static>) -> Slots {
    let id = |m: MoveId| p.mv(m).id();
    let charged = p.charged_moves.iter().map(|m| m.map(id)).collect();
    (p.fast_move.map(id), charged)
}

/// A move of the pool, now and then "none" or a move of the game master.
fn charged_move(d: &mut Draws, p: &Pokemon) -> String {
    match d.below(8) {
        0 => "none".to_string(),
        1 => d.pick(&GM.moves).move_id.clone(),
        2 if !p.extra_charged_move_pool.is_empty() => {
            p.mv(*d.pick(&p.extra_charged_move_pool)).id().to_string()
        }
        _ => p.mv(*d.pick(&p.charged_move_pool)).id().to_string(),
    }
}

/// The calls that `select_moveset` and the recommended moveset stand for.
fn one_by_one(
    p: &mut Pokemon,
    fast: Option<&str>,
    charged: &[String],
    a: &Arena,
) -> Result<(), Error> {
    if let Some(fast) = fast {
        select_move(p, MoveSlot::Fast, fast, 0, false, a)?;
    }
    let slots = [MoveSlot::Charged, MoveSlot::Charged, MoveSlot::ExtraCharged];
    for (i, (slot, id)) in slots.into_iter().zip(charged).enumerate() {
        select_move(p, slot, id, i, false, a)?;
    }
    if charged.len() < 2 {
        select_move(p, MoveSlot::Charged, "none", 1, false, a)?;
    }
    Ok(())
}

#[test]
fn a_moveset_is_selected_slot_by_slot() {
    check(0x3035, 600, |d| {
        let a = Arena::new(*d.pick(&LEAGUES), 50.0);
        let start = built(&d.pick(&GM.pokemon).species_id, &a);
        let fast = d
            .flag()
            .then(|| start.mv(*d.pick(&start.fast_move_pool)).id());
        let charged: Vec<_> = (0..d.below(4)).map(|_| charged_move(d, &start)).collect();
        let run = |select: &dyn Fn(&mut Pokemon<'static>) -> Result<(), Error>| {
            let mut p = start.clone();
            let result = select(&mut p);
            (result, slots(&p))
        };
        let case = || format!("{} {fast:?} {charged:?}", start.species_id);

        let want = run(&|p| one_by_one(p, fast, &charged, &a));
        let got = run(&|p| select_moveset(p, fast, Some(&charged), &a));
        if got != want {
            return Err(format!("{}: {got:?} is not {want:?}", case()));
        }
        // Without a list, the charged moves stay.
        let (result, (_, kept)) = run(&|p| select_moveset::<String>(p, fast, None, &a));
        if (result, kept) != (Ok(()), slots(&start).1) {
            return Err(format!("{}: no list", case()));
        }

        // The recommended moveset leaves out a third move that the species cannot use.
        let Some(fast) = fast else { return Ok(()) };
        let entry = RankingEntry {
            species_id: start.species_id.clone(),
            species_name: String::new(),
            score: 90.0,
            scores: Vec::new(),
            moveset: [&[fast.to_string()], charged.as_slice()].concat(),
            moves: MoveUsageBlock::default(),
        };
        let usable = if start.data.has_third_charged_move() {
            3
        } else {
            2
        };
        let usable = &charged[..charged.len().min(usable)];
        let want = run(&|p| one_by_one(p, Some(fast), usable, &a));
        let got = run(&|p| select_recommended_moveset(p, Some(std::slice::from_ref(&entry)), &a));
        if got != want {
            return Err(format!("{} recommended: {got:?} is not {want:?}", case()));
        }
        Ok(())
    });
}
