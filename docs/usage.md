# Simulate a battle and rank a cup

Start with the [complete example](../examples/battle.rs).

## Supply the game data

Pass PvPoke game master JSON bytes and `Rules::PvPoke` to `GameMaster::parse`.
Keep the game master alive while the Pokémon and ranking results borrow its data.
Use `cup_by_name` to select a cup.
The example loads the [full game master](../data/gamemaster.json) and selects the `all` cup.
Include the move ID `YAWN` in the game master. The move usage calculation uses it as a baseline.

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

## Play a team battle

`training::run_ai_battle` plays a battle between two teams of the Training AI.
Read the difficulty levels from PvPoke's `aiArchetypes.json` with `training::parse_archetypes`.
To control the players yourself, implement `battle::PlayerAi` and run a `battle::RealTimeBattle`.

## Rank a cup

Create a `ranker::Config` with the CP limit and cup.
The example limits `species` to Venusaur and Charizard and selects the `closers` scenario by name.
The ranker builds the roster and selects moves only for the specified species.
It ignores errors in ranking entries for other species.
The two ratings apply only to this pair.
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
