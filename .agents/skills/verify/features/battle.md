# Battle without shields

Simulate Venusaur against Charizard in Great League.

## Sub-features

- `battle-winner` identifies the winner.
- `battle-hp` checks the knockout and remaining HP.

## How to get to it (user POV)

Run `cargo run --locked --example battle`. The example calls `Battle::simulate` and reads `winner().slot`.

## Driving it with scripts/verify.sh

Preconditions: Both species load at the 1500 CP limit.

- Run `scripts/verify.sh`. Check line 2 of `stdout` for `Charizard won with 89 HP`.
- Confirm that `exit` contains 0. The example also checks that Venusaur has zero HP.

## Gotchas

Check slot assignments and upstream move changes before you change expected damage.
