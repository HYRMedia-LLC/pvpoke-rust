//! Ranking entries and their JSON encoding.

use serde::ser::SerializeSeq;
use serde::{Serialize, Serializer};

use crate::pokemon::MoveUse;

/// One entry of a scenario ranking file.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RankEntry<'gm> {
    pub species_id: String,
    pub species_name: String,
    pub rating: i32,
    /// Up to 5, rating descending.
    pub matchups: Vec<MatchupOut>,
    /// Up to 5, rating ascending.
    pub counters: Vec<MatchupOut>,
    pub moves: MovesOut<'gm>,
    pub moveset: Moveset,
    /// Null when it has no value: in a small custom cup every opponent of a Pokemon can weigh 0.
    pub score: Option<f64>,
}

/// One key matchup or counter. `op_rating` is set on the key matchups that the counter search did not look at.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchupOut {
    pub opponent: String,
    pub rating: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op_rating: Option<i32>,
}

/// The move usage of a ranked Pokemon, each list sorted by uses, high to low. The extra list is written when
/// the Pokemon has an extra charged move pool.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MovesOut<'gm> {
    #[serde(rename = "fastMoves")]
    pub fast: Vec<MoveUse<'gm>>,
    #[serde(rename = "chargedMoves")]
    pub charged: Vec<MoveUse<'gm>>,
    #[serde(rename = "extraChargedMoves", skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<MoveUse<'gm>>,
}

/// The moveset of a ranked Pokemon: fast move, charged moves ("none" for an empty second slot) and the extra
/// charged move. `fast_array` is set when an override gives the fast move as a one-element array; the file
/// then repeats it as an array.
#[derive(Clone, Debug, PartialEq)]
pub struct Moveset {
    pub ids: Vec<String>,
    pub fast_array: bool,
}

impl Serialize for Moveset {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(self.ids.len()))?;
        for (i, id) in self.ids.iter().enumerate() {
            if i == 0 && self.fast_array {
                seq.serialize_element(&[id])?;
            } else {
                seq.serialize_element(id)?;
            }
        }
        seq.end()
    }
}

/// The rating matrix of one scenario: `ratings[i][j]` is the rating of `rows[i]` (the ranked Pokemon, in list
/// order) against `cols[j]` (the targets, in order).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Matrix {
    pub rows: Vec<String>,
    pub cols: Vec<String>,
    pub ratings: Vec<Vec<i32>>,
}

/// The compact JSON of a ranking file (or of any output value).
pub fn encode<T: Serialize + ?Sized>(v: &T) -> Vec<u8> {
    serde_json::to_vec(v).expect("every output value encodes")
}
