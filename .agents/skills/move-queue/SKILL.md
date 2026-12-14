---
name: move-queue
description: Check PvPoke move search order after changes to the turn queue, tie handling, deduplication, or reset.
---

# Check move search order

The queue must return the same states in the same order as a sorted list.
An out-of-order state can make the search select the wrong charged move.

## Run

Use the Rust 1.100.1 toolchain in `rust-toolchain.toml`. Run this command at the repository root.

```sh
cargo test --locked --lib battle::dp_queue::tests::bounded_queue_order -- --exact
```

Require one passing test. Zero tests is a failure.
The check calls the production queue directly and compares it to `RefQueue`, a sorted `VecDeque`.
It enumerates all 371,293 five-operation sequences, checks each pop and deduplication decision, then drains both queues.
The position of each insertion identifies the state, including ties.

## Read a failure

Read the operation numbers in the assertion in order.

- For codes 0 through 9, divide the code by two and discard the remainder.
  Use that index into `[0, 63, 64, 255, 256]` for the turn.
  Even codes append after ties. Odd codes insert before ties.
- Code 10 removes the first state. Code 11 clears the queue.
- Code 12 checks the front group at turn 64. It removes even insertion positions.
  Any remaining odd position in that group blocks a new insertion.

For example, codes 0 and 1 insert two states at turn zero. The second must come out first.
Check the rule in [ActionLogic.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/actions/ActionLogic.js) before changing the reference.
If the rule still holds, fix the production queue. If the rule changed, update both implementations and add the counterexample to the tests.
This bound excludes longer sequences, other predicates, fractional and nonfinite turns, and the rest of the battle.

## Coverage

At `197bbf42ade9c5d0694d8e60b7e57a703d026031`, [dp_queue.rs](../../../src/battle/dp_queue.rs) contains
`Queue::insert`, `pop_front`, `dedup_front_turn`, `reset`, `RefQueue`, and `bounded_queue_order`.
Review the diff since that commit and the calls in [dp.rs](../../../src/battle/dp.rs).
In a scratch checkout, change the first `else if strict` in `Queue::insert` to `else if !strict`.
Require an order failure. Undo only that change and rerun the command.
Advance the recorded commit only after the rules, bounds, and call sites agree.
