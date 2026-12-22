# Simulate a battle and rank a cup

Start with the [complete example](../examples/battle.rs).

## Supply the game data

Pass PvPoke game master JSON bytes to `GameMaster::parse`.
Keep the game master alive while the Pokémon and ranking results borrow its data.
Use `cup_by_name` to select a cup.
The example loads the [full game master](../data/gamemaster.json) and selects the `all` cup.
Include the move ID `YAWN` in the game master. The move usage calculation uses it as a baseline.

PvPRank uses the same method with two differences.
Set `GameMaster::rules` to `Rules::PvPRank` to reproduce the [PvPRank rankings](https://pvprank.win/rankings).
The duplicate Swalot form then enters every cup, and Aegislash Blade Form has a lower level at CP 2500.

## Play one matchup

1. Create a `Battle` and an `Arena` with the same CP and level limits.
2. Use `Pokemon::new` and `initialize_at_cp` for each species.
3. Call `set_new_pokemon` for slots 0 and 1.
4. Call `simulate` with the mutable list.
5. Read `winner().slot`. A tie returns `None`.

Use `simulate_observed` with a `Timeline` to keep the events.
A battle changes the HP, energy, moves, and forms in your list.

## Rank a cup

Create a `ranker::Config` with the CP limit and cup.
The example limits `species` to Venusaur and Charizard and selects the `closers` scenario by name.
The ranker builds the roster and selects moves only for the specified species.
It ignores errors in ranking entries for other species.
The two ratings apply only to this pair.
Set `ranking_data` to `Some(Vec::new())` to select moves without a previous ranking.
The default mode requires this field. Use `gamemaster::rankings` to read an existing ranking instead.

Call `ranker::run` to get one result per scenario.
For large cups, the ranker uses up to 32 worker threads, subject to the available CPU count.
Each worker has a copy of the roster. Battles that can change forms or move properties run in sequence.
Set `RunOptions::matrix` to keep the matchup ratings in target order.
For an overall ranking, supply all five scenarios and call `ranker::pipeline`.
The required slugs are `leads`, `closers`, `switches`, `chargers`, and `attackers`.
