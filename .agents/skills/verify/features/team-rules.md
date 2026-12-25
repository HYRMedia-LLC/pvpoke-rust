# Check a team against the rules of a cup

Find out if a Pokémon can join a team, and which rule blocks it.

## Sub-features

- `team-default` permits one Pokémon of each species group and one Mega or Primal Pokémon in a cup without rules.
- `team-parse` reads the `teamRules` object of a cup and refuses an unknown rule.
- `team-check` gives the first rule that a pick breaks, with its name and a sentence.
- `team-points` lets a team spend exactly a decimal budget.

## How to get to it (user POV)

- Call `teamrules::parse_json` or `teamrules::parse` for the rules, and `Rules::entry` for each Pokémon.
- Call `Rules::check` with the members, the pick and the size of the team.

## Driving it with drive-api.sh

Preconditions: The doctor check passes.

- **Check the default rules.** Run `.agents/skills/verify/drive-api.sh`. Below `== Team rules` in `shared.txt`, the Shadow
  Charizard has `duplicateSpeciesGroup` and the second Mega has `secondMega`. The other picks join.
- **Break each rule.** `shared.txt` has a line for `factionMismatch`, `limitMinimum`, `slotTaken` and
  `pointLimitExceeded`, each after the sentence of the reason.
- **Spend the budget.** The costs 0.1, 0.1 and 0.4 have the result `joins` with the budget 0.6.
- **Read the error.** `an unknown rule is an error` is `true`.

## Gotchas

- The check looks ahead. A pick can be blocked before the team is full, because each empty slot keeps the floor points
  and room for each minimum.
- A pick that costs less than the floor does not give its points back to the slots that are empty now.
