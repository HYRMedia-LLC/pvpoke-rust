# What the port covers

[PvPoke](https://pvpoke.com/) created the simulator and ranking methods.
See the [original project](https://github.com/pvpoke/pvpoke) and its [MIT notice](../LICENSE).

| Rust module | PvPoke source | Purpose |
| --- | --- | --- |
| [gamemaster](../src/gamemaster/mod.rs) and [roster](../src/roster/mod.rs) | [GameMaster.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/GameMaster.js) | Decode data, select eligible species, and apply moveset overrides. |
| [pokemon](../src/pokemon/mod.rs) | [Pokemon.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/pokemon/Pokemon.js) | Calculate stats, select moves, and change forms. |
| [damage](../src/damage/mod.rs) | [DamageCalculator.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/DamageCalculator.js) | Calculate type effectiveness and move damage. |
| [battle](../src/battle/mod.rs) | [Battle.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/Battle.js) and [ActionLogic.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/actions/ActionLogic.js) | Select actions and resolve turns, shields, and effects. |
| [ranker](../src/ranker/mod.rs) | [Ranker.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/rankers/Ranker.js) and [RankerOverall.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/rankers/RankerOverall.js) | Score matchups and combine scenario rankings. |
| [teamranker](../src/teamranker/mod.rs) | [TeamRanker.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/rankers/TeamRanker.js) | Rate candidates against a team. |
| [training](../src/training/mod.rs) | [TrainingAI.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/training/TrainingAI.js) | Evaluate matchups, choose actions, shields, and switches, and play team battles. |

The [teamrules](../src/teamrules/mod.rs) module is not a port. It checks a team against the team rules of a cup, such as a point budget.
The [alternates](../src/alternates.rs) module is not a port. It plays one matchup with other moves, baits and orders of the charged moves, by the battle rules of the port.

The original port used [this JavaScript revision](https://github.com/pvpoke/pvpoke/tree/a977965d47354ab67c060e4c5941a56e5d13c4f6/src/js) for comparison.
The roster also uses the [updated rules for duplicate entries](https://github.com/pvpoke/pvpoke/blob/e19c05632673bfa9b5f4ea6e4516fb76e1c5297e/src/js/GameMaster.js#L1234-L1240).
Multi-Attack has the [first type of its Pokémon](https://github.com/pvpoke/pvpoke/blob/0af1aa7832c1ac5b26343037ade2a4fbe7194fbb/src/js/pokemon/Pokemon.js#L219-L222).
The Training AI differs from PvPoke for Mimikyu in Busted Form. PvPoke adds the defense drop of the form again in each scenario. The port counts it one time.
`ranker::encode` writes a whole number of an `f64` field as `11127.0`, and PvPoke writes `11127`. The values are equal. The form stays, because programs compare hashes of these files.
The [game master](../data/gamemaster.json) has a separate [source commit and Git blob ID](../data/SOURCE.json).
The [sync workflow](build.md#update-the-game-master) updates only these two data files.

The caller owns the game data and the list of Pokémon.
A matchup can change the moves and forms that a later matchup reads. The ranker keeps this order of PvPoke with any number of worker threads.
The library has no web interface, clock, live data feed, or precomputed rankings. The caller advances a real-time battle turn by turn.
