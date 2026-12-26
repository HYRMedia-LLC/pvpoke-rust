//! Behavior tests of the real-time battle and of its random source (switches, AI against AI, the player and the
//! choice of an option), with a scripted AI.

use super::{gm, great};
use crate::battle::*;

/// A scripted AI: each side uses charged move 0 as soon as it has the energy (`charged`), switches to a team
/// index at a turn (`switch_at`), answers the shield decision with `shield`, picks `pick` after a faint, and
/// records when the battle called it.
#[derive(Default)]
struct Script {
    charged: [bool; 2],
    shield: [bool; 2],
    switch_at: [Option<(i32, usize)>; 2],
    pick: [usize; 2],
    wait_clock: [bool; 2],
    evals: [Vec<i32>; 2],
    shields: [Vec<i32>; 2],
    picks: [Vec<i32>; 2],
}

impl<'gm> PlayerAi<'gm> for Script {
    type Error = Error;

    fn evaluate_matchup(
        &mut self,
        b: &mut RealTimeBattle,
        _: &mut [Pokemon<'gm>],
        side: usize,
    ) -> Result<(), Error> {
        self.evals[side].push(b.now());
        Ok(())
    }

    fn decide_action(
        &mut self,
        b: &mut RealTimeBattle,
        pk: &mut [Pokemon<'gm>],
        side: usize,
        turn: i32,
    ) -> Result<Option<ActionKind>, Error> {
        if let Some((t, n)) = self.switch_at[side]
            && t == turn
        {
            return Ok(Some(ActionKind::Switch(n)));
        }
        let p = &pk[b.battle.slot(side)];
        let m = p.charged_moves.get(0).expect("a charged move");
        if self.charged[side] && p.energy >= p.mv(m).energy() {
            return Ok(Some(ActionKind::Charged(ChargedMove::Slot(0))));
        }
        Ok(None)
    }

    fn decide_switch(
        &mut self,
        b: &mut RealTimeBattle,
        _: &mut [Pokemon<'gm>],
        side: usize,
    ) -> Result<usize, Error> {
        self.picks[side].push(b.now());
        Ok(self.pick[side])
    }

    fn decide_shield(
        &mut self,
        b: &mut RealTimeBattle,
        _: &mut [Pokemon<'gm>],
        side: usize,
        _: usize,
        _: usize,
    ) -> Result<bool, Error> {
        self.shields[side].push(b.now());
        Ok(self.shield[side])
    }

    fn wait_clock(&self, side: usize) -> bool {
        self.wait_clock[side]
    }
}

fn member(id: &str, side: usize) -> Pokemon<'static> {
    let a = great();
    let mut p = Pokemon::new(gm(), id, side, &a).expect("new");
    p.initialize(true, &a).expect("initialize");
    p
}

/// A real-time battle of the teams (list Pokemon in team order, side 0 first), set up and started: the players,
/// turn 1, the teams, both leads, the start.
fn start(teams: [&[&str]; 2], ai: &mut Script) -> (RealTimeBattle, Vec<Pokemon<'static>>) {
    let mut pk = Vec::new();
    let mut idx = [Vec::new(), Vec::new()];
    for (side, team) in teams.iter().enumerate() {
        for id in *team {
            idx[side].push(pk.len());
            pk.push(member(id, side));
        }
    }
    let mut b = RealTimeBattle::default();
    b.set_up(
        [Player::new(0), Player::new(1)],
        pk.len(),
        Mulberry32::new(7),
    )
    .expect("set up");
    for (side, team) in idx.iter().enumerate() {
        for &i in team {
            let arena = b.battle.arena(&pk, i);
            pk[i].full_reset(&arena).expect("full reset");
        }
        b.set_team(&mut pk, side, team.clone());
    }
    for (side, team) in idx.iter().enumerate() {
        b.set_new_pokemon(&mut pk, team[0], side, ai).expect("lead");
    }
    b.start(&mut pk, ai).expect("start");
    (b, pk)
}

/// The 5 s countdown, then a charged move: the defender's AI decides the shield at once, the animation starts
/// after 6 s, the move resolves after 8 s (a shield: 1 damage, one shield of the Pokemon and of the player, the
/// shields used), both AIs evaluate the rest of the matchup, and the phase ends after 10 s; the turn goes on.
#[test]
fn charged_move_timers() {
    let mut ai = Script {
        charged: [true, false],
        shield: [false, true],
        ..Script::default()
    };
    let (mut b, mut pk) = start([&["medicham"], &["azumarill"]], &mut ai);
    assert_eq!(b.phase(), Phase::Countdown);
    pk[0].energy = 100;
    pk[0].start_energy = 100;

    b.run_until(&mut pk, 4999, &mut ai).unwrap();
    assert_eq!(b.phase(), Phase::Countdown);
    b.run_until(&mut pk, 5000, &mut ai).unwrap();
    assert_eq!(b.phase(), Phase::SuspendCharged);
    assert_eq!(ai.shields[1], vec![5000]);
    let hp = pk[1].hp;

    b.run_until(&mut pk, 10999, &mut ai).unwrap();
    assert_eq!(b.phase(), Phase::SuspendCharged);
    b.run_until(&mut pk, 11000, &mut ai).unwrap();
    assert_eq!((b.phase(), pk[1].hp), (Phase::Animating, hp));

    b.run_until(&mut pk, 13000, &mut ai).unwrap();
    assert_eq!(pk[1].hp, hp - 1);
    assert_eq!((pk[1].shields, b.battle.players()[1].shields), (1, 1));
    assert_eq!(pk[1].shields_used, 1);
    assert_eq!(ai.evals[0].last(), Some(&13000));
    assert_eq!(ai.evals[1].last(), Some(&13000));

    let turns = b.battle.turns();
    b.run_until(&mut pk, 15000, &mut ai).unwrap();
    assert_eq!((b.phase(), b.battle.turns()), (Phase::Neutral, turns));
    b.run_until(&mut pk, 15500, &mut ai).unwrap();
    assert!(b.battle.turns() > turns, "a turn after the charged move");
}

/// Without a shield decision of the AI the defender does not shield, even with shields left.
#[test]
fn shield_needs_the_ai() {
    let mut ai = Script {
        charged: [true, false],
        ..Script::default()
    };
    let (mut b, mut pk) = start([&["medicham"], &["azumarill"]], &mut ai);
    pk[0].energy = 100;
    b.run_until(&mut pk, 13000, &mut ai).unwrap();
    assert_eq!(
        (
            pk[1].shields,
            b.battle.players()[1].shields,
            pk[1].shields_used
        ),
        (2, 2, 0)
    );
    assert!(pk[1].hp < pk[1].stats.hp - 1);
}

/// One Pokemon per side: the battle ends in game over, the clock empties, and the result is a win for player 0
/// when it has more Pokemon left, else a loss.
#[test]
fn game_over() {
    let mut ai = Script {
        charged: [true, true],
        ..Script::default()
    };
    let (mut b, mut pk) = start([&["medicham"], &["lanturn"]], &mut ai);
    let mut now = 0;
    while b.pending() {
        now += 500;
        assert!(now < 600_000, "the battle ends");
        b.run_until(&mut pk, now, &mut ai).unwrap();
    }
    assert_eq!(b.phase(), Phase::GameOver);
    let left = [pk[0].hp > 0, pk[1].hp > 0];
    let want = if left == [true, false] {
        BattleResult::Win
    } else {
        BattleResult::Loss
    };
    assert_eq!(b.result(), Some(want));
}

/// A faint with Pokemon left: suspend_switch, the cooldowns end, the fainted side's AI picks at once and the switch
/// comes 500 ms later; the battle goes on with the picked Pokemon, and the opponent's switch timer does not run.
#[test]
fn faint_pick() {
    let mut ai = Script {
        charged: [true, true],
        pick: [1, 1],
        ..Script::default()
    };
    let (mut b, mut pk) = start(
        [&["medicham", "registeel"], &["lanturn", "azumarill"]],
        &mut ai,
    );
    let mut now = 0;
    while b.phase() != Phase::SuspendSwitch {
        now += 500;
        assert!(now < 600_000, "a faint");
        b.run_until(&mut pk, now, &mut ai).unwrap();
    }
    let fainted = if pk[0].hp <= 0 { 0 } else { 1 };
    assert_eq!(ai.picks[fainted], vec![now]);
    assert_eq!(
        (pk[b.battle.slot(0)].cooldown, pk[b.battle.slot(1)].cooldown),
        (0, 0)
    );
    b.run_until(&mut pk, now + 1000, &mut ai).unwrap();
    assert_eq!(b.phase(), Phase::Neutral);
    assert_eq!(b.battle.slot(fainted), b.battle.players()[fainted].team[1]);
    assert_eq!(b.battle.players()[1 - fainted].switch_timer, 0);
}

/// WAIT_CLOCK: a fainted side with its switch timer running and more than one Pokemon left waits
/// floor(r * min(timer - 1000, 5000)) + 2000 ms (one draw) before its pick enters.
#[test]
fn faint_wait_clock() {
    let mut ai = Script {
        charged: [true, true],
        pick: [1, 1],
        wait_clock: [true, true],
        ..Script::default()
    };
    let (mut b, mut pk) = start(
        [
            &["medicham", "registeel", "skarmory"],
            &["lanturn", "azumarill", "umbreon"],
        ],
        &mut ai,
    );
    let mut now = 0;
    while b.phase() != Phase::SuspendSwitch {
        // The switch timers keep running.
        b.battle.players[0].switch_timer = 40000;
        b.battle.players[1].switch_timer = 40000;
        now += 500;
        assert!(now < 600_000, "a faint");
        b.run_until(&mut pk, now, &mut ai).unwrap();
    }
    let fainted = if pk[b.battle.slot(0)].hp <= 0 { 0 } else { 1 };
    b.run_until(&mut pk, now + 1999, &mut ai).unwrap();
    assert_eq!(b.phase(), Phase::SuspendSwitch, "no pick before 2000 ms");
    b.run_until(&mut pk, now + 7000, &mut ai).unwrap();
    assert_eq!(b.phase(), Phase::Neutral);
    assert_eq!(b.battle.slot(fainted), b.battle.players()[fainted].team[1]);
}

/// A switch of a living Pokemon starts its player's 45 s switch timer, clears its stat stages and keeps its HP
/// and energy for its return; the new Pokemon has the player's shields and priority.
#[test]
fn switch_out() {
    let mut ai = Script {
        switch_at: [Some((3, 1)), None],
        ..Script::default()
    };
    let (mut b, mut pk) = start([&["medicham", "registeel"], &["lanturn"]], &mut ai);
    b.run_until(&mut pk, 5000, &mut ai).unwrap();
    pk[0].stat_buffs = [1, -1];
    b.run_until(&mut pk, 7000, &mut ai).unwrap();
    assert_eq!(b.battle.slot(0), 1);
    assert!(b.battle.players()[0].switch_timer > 40000);
    assert_eq!((pk[0].stat_buffs, pk[0].start_stat_buffs), ([0, 0], [0, 0]));
    assert_eq!(
        (pk[0].start_hp, pk[0].start_energy),
        (pk[0].hp, pk[0].energy)
    );
    assert_eq!(
        (pk[1].shields, pk[1].priority),
        (2, b.battle.players()[0].priority)
    );
    // The switch timer ends: the AI evaluates the matchup.
    let evals = ai.evals[0].len();
    b.run_until(&mut pk, 60000, &mut ai).unwrap();
    assert_eq!(b.battle.players()[0].switch_timer, 0);
    assert!(ai.evals[0].len() > evals);
}

/// A switch loses 40 priority on the turn after a charged move
/// (PvPoke fork a977965d, Battle.js), so a floating fast move resolves first and hits the outgoing Pokemon.
/// Medicham uses a charged move at turn 1 while Azumarill's Bubble floats; at turn 2 Medicham switches out.
#[test]
fn floating_fast_move_before_zero_turn_switch() {
    let mut ai = Script {
        charged: [true, false],
        switch_at: [Some((2, 1)), None],
        ..Script::default()
    };
    let (mut b, mut pk) = start([&["medicham", "registeel"], &["azumarill"]], &mut ai);
    pk[0].energy = 100;
    assert_eq!(pk[2].mv(fast_of(&pk[2])).id(), "BUBBLE");

    let mut now = b.now();
    let mut run_to = |b: &mut RealTimeBattle,
                      pk: &mut Vec<Pokemon<'static>>,
                      done: &dyn Fn(&RealTimeBattle) -> bool| {
        while !done(b) {
            now += 500;
            assert!(now <= 30000, "not reached");
            b.run_until(pk, now, &mut ai).unwrap();
        }
    };
    run_to(&mut b, &mut pk, &|b| b.phase() == Phase::SuspendCharged);
    run_to(&mut b, &mut pk, &|b| b.phase() == Phase::Neutral);
    let (out_hp, in_hp) = (pk[0].hp, pk[1].hp);
    run_to(&mut b, &mut pk, &|b| b.battle.slot(0) == 1);
    assert!(pk[0].hp < out_hp, "outgoing HP {} (was {out_hp})", pk[0].hp);
    assert_eq!(pk[1].hp, in_hp, "the incoming Pokemon takes no damage");
}

/// The set-up of a real-time battle needs a new battle.
#[test]
fn set_up_errors() {
    let mut ai = Script::default();
    let (mut b, _) = start([&["medicham"], &["lanturn"]], &mut ai);
    let players = [Player::new(0), Player::new(1)];
    assert!(matches!(
        b.set_up(players, 2, Mulberry32::new(1)),
        Err(Error::RealTime(_))
    ));
    let mut pk = vec![member("medicham", 0), member("lanturn", 1)];
    let mut fresh = RealTimeBattle::default();
    assert!(fresh.start(&mut pk, &mut ai).is_err());
}

/// mulberry32: the values of the JavaScript function for seed 42, a counted draw each.
#[test]
fn mulberry32() {
    let mut r = Mulberry32::new(42);
    let v: Vec<f64> = (0..3).map(|_| r.next_f64()).collect();
    assert_eq!(
        v,
        [0.6011037519201636, 0.44829055899754167, 0.8524657934904099]
    );
    assert_eq!(r.draws(), 3);
    for _ in 0..1000 {
        let x = r.next_f64();
        assert!((0.0..1.0).contains(&x));
    }
}

/// ChooseOption: ceil(weight) slots for each option (none for 0 or less), the slot of the draw names the
/// option, no slots pick the first option, and a later option with the same name counts for the first.
#[test]
fn choose_option_rules() {
    fn w<T>(name: T, weight: f64) -> Weighted<T> {
        Weighted { name, weight }
    }
    let opts = [w(0, 1.5), w(1, 3.0), w(2, 0.0)];
    // 2 + 3 slots: [0, 0.4) is option 0, [0.4, 1) option 1.
    assert_eq!(choose_option(0.0, &opts).name, 0);
    assert_eq!(choose_option(0.39, &opts).name, 0);
    assert_eq!(choose_option(0.4, &opts).name, 1);
    assert_eq!(choose_option(0.99, &opts).name, 1);
    assert_eq!(choose_option(0.5, &[w(7, 0.0), w(8, -1.0)]).name, 7);
    let same = [w(true, 1.0), w(false, 1.0), w(true, 2.0)];
    assert_eq!(choose_option(0.9, &same), w(true, 1.0));
}

/// A player: 2 shields, a 45 s switch time, priority = index; a shield is used only while one is left.
#[test]
fn player() {
    let mut p = Player::new(1);
    assert_eq!((p.shields, p.switch_time, p.priority), (2, 45000, 1));
    assert!(p.use_shield() && p.use_shield() && !p.use_shield());
    p.start_switch_timer();
    assert_eq!(p.switch_timer, 45000);
    p.reset();
    assert_eq!((p.shields, p.switch_timer), (2, 0));
    let mut pk = vec![member("medicham", 1), member("lanturn", 1)];
    pk[1].shields_used = 2;
    p.set_team(&mut pk, vec![0, 1]);
    assert_eq!(pk[1].shields_used, 0);
    pk[0].hp = 0;
    assert_eq!(p.remaining_pokemon(&pk), 1);
}

/// A busted Mimikyu keeps the native stat stages of its form on the bench, and it returns with them one time.
#[test]
fn a_busted_mimikyu_keeps_its_native_stages_on_the_bench() {
    let mut ai = Script {
        switch_at: [Some((4, 1)), None],
        ..Script::default()
    };
    let (mut b, mut pk) = start([&["mimikyu", "registeel"], &["lanturn"]], &mut ai);
    b.run_until(&mut pk, 5000, &mut ai).unwrap();
    let arena = b.battle.arena(&pk, 0);
    pk[0].change_form("mimikyu_busted", &arena).unwrap();
    pk[0].apply_stat_buffs([2, -2]);
    b.run_until(&mut pk, 7000, &mut ai).unwrap();
    assert_eq!(b.battle.slot(0), 1);
    assert_eq!(
        (pk[0].stat_buffs, pk[0].start_stat_buffs),
        ([0, -1], [0, 0])
    );
    b.set_new_pokemon(&mut pk, 0, 0, &mut ai).unwrap();
    assert_eq!(pk[0].stat_buffs, [0, -1]);
}
