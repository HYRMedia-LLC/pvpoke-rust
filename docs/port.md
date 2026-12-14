# What the port covers

[PvPoke](https://pvpoke.com/) created the simulator and ranking methods.
See the [original project](https://github.com/pvpoke/pvpoke) and its [MIT notice](../LICENSE).
The links below identify the JavaScript source files for each part of the Rust library.

| Rust module | PvPoke source | Purpose |
| --- | --- | --- |
| [gamemaster](../src/gamemaster/mod.rs) and [roster](../src/roster/mod.rs) | [GameMaster.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/GameMaster.js) | Decode data, select eligible species, and apply moveset overrides. |
| [pokemon](../src/pokemon/mod.rs) | [Pokemon.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/pokemon/Pokemon.js) | Calculate stats, select moves, and change forms. |
| [damage](../src/damage/mod.rs) | [DamageCalculator.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/DamageCalculator.js) | Calculate type effectiveness and move damage. |
| [battle](../src/battle/mod.rs) | [Battle.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/Battle.js) and [ActionLogic.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/actions/ActionLogic.js) | Select actions and resolve turns, shields, and effects. |
| [ranker](../src/ranker/mod.rs) | [Ranker.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/rankers/Ranker.js) and [RankerOverall.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/rankers/RankerOverall.js) | Score matchups and combine scenario rankings. |
| [teamranker](../src/teamranker/mod.rs) | [TeamRanker.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/battle/rankers/TeamRanker.js) | Rate candidates against a team. |
| [training](../src/training/mod.rs) | [TrainingAI.js](https://github.com/pvpoke/pvpoke/blob/master/src/js/training/TrainingAI.js) | Evaluate matchups and choose actions, shields, and switches. |

The port uses the [JavaScript revision used for comparison](https://github.com/hyrmedia-hector/pvpoke/tree/a9dfd500421cacf2842d54d8adcb15830c1eef2b/src/js).
The original project can change after that revision.

The caller owns the game data and the list of Pokémon. The ranker plays scenarios in sequence.
A matchup can change the moves and forms that a later matchup reads.
The library has no web interface, real-time game loop, or live data feed.
It does not include a current game master or precomputed rankings.
