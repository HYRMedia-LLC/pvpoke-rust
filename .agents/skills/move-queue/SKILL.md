---
name: move-queue
description: Check move search order after changes to turn buckets, ties, deduplication or reset.
---

# Move search order

Run [scripts/verify.sh](../../../scripts/verify.sh) at the root. A tie can change the selected charged move.
The [bounded test](../../../src/battle/dp_queue.rs) covers five operations on selected turns and one deduplication rule. It cannot prove longer traces, other predicates, fractional or nonfinite turns, or complete battles.

## Decode a failure

Read the trace from left to right. Each insertion uses its position as the state ID.

- 0–9 insert at turn `[0, 63, 64, 255, 256][code / 2]` with integer division. Even codes go after ties, odd codes before.
- 10 pops the front. 11 resets the queue.
- 12 removes even IDs from the front group at turn 64. An odd ID there blocks insertion.

Check [ActionLogic.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/actions/ActionLogic.js) before editing the reference. Fix the queue unless the rule changed. If it changed, update both models and retain the failing trace as a regression test.

## Check coverage

Compare the queue and [call sites](../../../src/battle/dp.rs) with `197bbf42ade9c5d0694d8e60b7e57a703d026031`.
In a scratch copy, invert the first `else if strict` in `Queue::insert`. The check must fail on ordering and pass after you restore it.
Advance the revision only when the rules, bounds and callers agree.
