# Simulate a battle

A caller can read the winner and both HP values after a battle.

## Sub-features

- `battle-winner` identifies the winning slot.
- `battle-hp` checks that only the winner has HP left.

## How to get to it (user POV)

Create Bramblebud and Cinderkin with `Pokemon::new`. Call `initialize_at_cp` and `Battle::set_new_pokemon` for each slot.
Call `Battle::simulate` and read `Battle::winner`.

## Driving it with the battle example

Preconditions:

- Use the supplied species at 1500 CP or less. Give neither species a shield.

- **Play the battle.** Run `"$exe"` in the Drive step. Expect `Cinderkin won with 75 HP`. The example checks that Bramblebud has zero HP before it prints the result.

## Gotchas

The winner identifies a battle slot. The example assigns each species to the slot that matches its array index.
