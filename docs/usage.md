# Simulate a battle and rank a cup

Start with the [complete example](../examples/battle.rs).

## Supply the game data

Pass PvPoke game master JSON bytes and `Rules::PvPoke` to `GameMaster::parse`.
Keep the game master alive while the Pokémon and ranking results borrow its data.
Use `cup_by_name` to select a cup.
The example loads the [full game master](../data/gamemaster.json) and selects the `all` cup.
Include the move ID `YAWN` in the game master. The move usage calculation uses it as a baseline.
Give a positive `cooldown` to each move with an `energyGain`. `GameMaster::parse` rejects a fast move without one.

PvPRank uses the same method with two differences.
Pass `Rules::PvPRank` to reproduce the [PvPRank rankings](https://pvprank.win/rankings).
The duplicate Swalot form then enters every cup.
Aegislash Blade Form and Minior Meteor Form also keep the level of the other form, with attack and defense scaled as in the game.

## Play one matchup

1. Create a `Battle` and an `Arena` with the same CP and level limits.
2. Use `Pokemon::new` and `initialize_at_cp` for each species.
3. Call `set_new_pokemon` for slots 0 and 1.
4. Call `simulate` with the mutable list.
5. Read `winner().slot`. A tie returns `None`.

Use `simulate_observed` with a `Timeline` to keep the events.
A battle changes the HP, energy, moves, and forms in your list.

Set `Battle::policy` to replace the shield, charged move, or stat change decisions of PvPoke.

## See what can change a matchup

`alternates::run` plays one matchup with each moveset of both Pokémon, each bait mode, and each play of the charged moves.
A moveset is a fast move with two charged moves of the pools, or with the only charged move.

1. Prepare two Pokémon with their selected moves, bait mode, `play`, shields and start values. Do not play a battle with them.
2. Create a `Battle` with the league and the `policy`.
3. Call `run` with a limit for the number of battles and a rating formula: `|p, opponent| p.battle_rating(Some(opponent))` for the rating of a `Battle`, or `teamranker::rating` for the rating of a matrix. Use the last argument to set a start value that depends on the moves.
4. Read `baits` for the selected moves with each bait mode, and `sides` for the movesets and the plays of each Pokémon.

A `Play` names the charged move to use while the opponent has shields, and the one to use after that.
PvPoke's battle logic does not always select the move that wins. The `plays` of a side show the result of each other choice.
Set `Pokemon::play` to use a play in a battle of your own.

Each rating is the rating of slot 0. Above 500, slot 0 wins. The movesets that change the winner come first.
Read the `winner` of a result, because ratings are rounded down: 499 and 500 do not tell the winner.
When all combinations are more than the limit, the moves of one side change at a time. A row has `beats` only when it met every moveset of the other side.
A Pokémon with too many movesets for that, such as Smeargle, keeps its selected moves. Its `movesets` is then more than its rows.

## Play a team battle

`training::run_ai_battle` plays a battle between two teams of the Training AI.
Read the difficulty levels from PvPoke's `aiArchetypes.json` with `training::parse_archetypes`.
To control the players yourself, implement `battle::PlayerAi` and run a `battle::RealTimeBattle`.

## Build a Pokémon with your own rules

Use these functions in place of a copy of the formula:

- `pokemon::cp_at` and `pokemon::stats_at` give the CP and the stats of base stats, IVs and a CP multiplier.
- `pokemon::iv_spreads` and `pokemon::highest_level` give the IV spreads in PvPoke's order and the highest level below a CP limit. `pokemon::for_each_highest_level` gives both for all spreads in one search.
- `pokemon::select_moveset` selects the fast move and the charged moves of one moveset.
- `pokemon::set_start_hp_fraction` sets the start HP to a part of the maximum HP, at least 1.

## Rank a cup

Create a `ranker::Config` with the CP limit and cup.
The example limits `species` to Venusaur and Charizard and selects the `closers` scenario by name.
The ranker builds the roster and selects moves only for the specified species.
It ignores errors in ranking entries for other species.
The two ratings apply only to this pair.
An override with a move ID that the game master does not have is an error.
Set `ranking_data` to `Some(Vec::new())` to select moves without a previous ranking.
The default mode requires this field. Use `gamemaster::rankings` to read an existing ranking instead.

Call `ranker::run` to get one result per scenario.
The ranker plays the battles on worker threads. By default, it selects their number from the size of the cup and the CPU count.
Set `RunOptions::workers` for a different number. The number does not change the ranking.
Call `ranker::run_observed` to receive the progress of a run or to cancel it.
Set `RunOptions::matrix` to keep the matchup ratings in target order.
For an overall ranking, supply all five scenarios and call `ranker::pipeline`.
The required slugs are `leads`, `closers`, `switches`, `chargers`, and `attackers`.

For a custom cup, call `ranker::custom_config` with the overall rankings of PvPoke's `all` and `mega` cups at the same CP.
The `all` ranking has no Megas. The Megas get their movesets from the `mega` ranking, and all other Pokemon from the `all` ranking.
PvPoke has no `mega` ranking at CP 500: give `None`.

The overall rows of `ranker::pipeline` look up the cup by its name, as PvPoke does.
Thus the level cap of a custom cup changes its battles, but not the stats in its overall rows.

## Read the ranking files

- `gamemaster::ranking_path` and `gamemaster::override_path` name the files of a cup. `Cup::ranking_cup` gives the cup name for the path.
- `ranker::ranking_rows` reads the rows of a file with their matchups, counters and stats.
- `gamemaster::trim_rankings` gives a smaller ranking file with only the fields that a ranking run reads. An entry without a score is an error.
- `RankingEntry::trim` does the same for decoded entries. Write them with `ranker::encode`. A missing score is then 0.
- `roster::exclusions` gives every rule that keeps a species out of a cup.

## Check a team against the rules of a cup

A cup filter reads one Pokémon. The `teamrules` module checks the rules that only a team can break, such as a point budget.

1. Call `teamrules::parse_json` with the name and the JSON of the cup. For a cup of the game master, call `teamrules::parse` with `RuleFields::of_cup`.
2. Fill a `teamrules::Species` for each Pokémon. `teamrules::group_key` gives its species group.
3. Call `Rules::entry` to evaluate the pools for the Pokémon.
4. Call `Rules::check` with the members, the next pick and the size of the team. `None` means that the pick can join.

`Reason::kind` gives the name of the broken rule, and `Reason::message` gives a sentence.

A cup without rules gets two default rules: one Pokémon of each species group, and one Mega or Primal Pokémon.
Write the other rules in the `teamRules` object of the cup:

```json
{"teamRules": {
  "maxMegas": 0,
  "uniqueTypes": true,
  "factions": [{"name": "Water", "pool": [{"filterType": "type", "values": ["water"]}]}],
  "limits": [{"name": "Legendary", "pool": [{"filterType": "tag", "values": ["legendary"]}], "min": 0, "max": 1}],
  "slots": [{"name": "Kanto", "pool": [{"filterType": "dex", "values": [1, 151]}]}],
  "points": {"budget": 10, "floor": 1, "costs": [{"points": 5, "pool": [{"filterType": "id", "values": ["medicham"]}]}]}
}}
```

- A pool has the filters `type`, `tag`, `id` or `dex`. A Pokémon must match each filter. An ID also names the Shadow and XS forms.
- Each member fits one faction, and each member fills its own slot.
- A Pokémon costs the points of the first pool that it is in, or else the `floor`.
- The check looks ahead. Each empty slot of the team keeps the `floor` points, and room for each `min`.
- The older cup fields `tierRules`, `restrictedPokemon`, `restrictedPicks` and `slots` also give rules. Do not give one rule in both forms.
- An error in `teamRules` is a `ParseError`. An older field that is not valid counts as absent.
