# pvpoke-rust

A Rust library for simulating POGO battles and ranking Pokémon in a cup.
It ports the JavaScript engine by [PvPoke and its contributors](https://github.com/pvpoke/pvpoke).

Run a Great League battle between Venusaur and Charizard with the included [PvPoke game master](data/gamemaster.json).
The example ranks these two Pokémon without shields.

```sh
cargo run --locked --example battle
```

- [Build the library and run the checks](docs/build.md)
- [Update the game master from PvPoke](docs/build.md#update-the-game-master)
- [Use the Rust API with your own game data](docs/usage.md)
- [Compare the port with the original JavaScript](docs/port.md)

This independent port uses the [MIT license](LICENSE). Copyright © 2019 pvpoke.
