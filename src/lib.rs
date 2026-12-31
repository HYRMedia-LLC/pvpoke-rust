//! PvPoke battle simulation and rankings. The caller supplies the game data as JSON bytes.

pub mod alternates;
pub mod battle;
pub mod damage;
pub mod gamemaster;
mod order;
pub mod pokemon;
pub mod ranker;
pub mod roster;
pub mod teamranker;
pub mod teamrules;
pub mod training;

#[cfg(test)]
mod test_data;
