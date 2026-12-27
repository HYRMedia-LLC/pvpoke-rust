//! The ranking files.

use pvpoke_rust::gamemaster::*;
use pvpoke_rust::pokemon::Arena;
use pvpoke_rust::ranker::*;
use pvpoke_rust::roster::{ListOptions, filtered_list};
use serde_json::{Value, json};

use crate::GM;
use crate::draws::{Draws, check};

/// A row of a random species with more moves than a run reads.
fn row(d: &mut Draws) -> Value {
    let data = d.pick(&GM.pokemon);
    let mut uses = |ids: &[String]| -> Vec<Value> {
        let count = 1 + d.below(3);
        (0..count)
            .map(|_| json!({"moveId": d.pick(ids), "uses": d.below(1000)}))
            .collect()
    };
    let (fast, charged) = (uses(&data.fast_moves), uses(&data.charged_moves));
    let moveset = [&fast[0]["moveId"], &charged[0]["moveId"]];
    let (moveset, score) = (json!(moveset), d.below(1000) as f64 / 10.0);
    json!({
        "speciesId": data.species_id, "speciesName": data.species_name, "score": score,
        "scores": [1.5, 2], "moveset": moveset, "moves": {"fastMoves": fast, "chargedMoves": charged},
    })
}

fn entries(d: &mut Draws) -> Vec<RankingEntry> {
    let rows: Vec<_> = (0..d.below(12)).map(|_| row(d)).collect();
    rankings(&encode(&rows)).expect("ranking")
}

/// A trimmed ranking gives the same Pokemon list and movesets, and a second trim changes nothing.
#[test]
fn a_trimmed_ranking_selects_the_same_movesets() {
    let arena = Arena::new(1500, 50.0);
    let movesets = |ranking: &[RankingEntry]| -> Result<Vec<String>, String> {
        let o = ListOptions {
            ranking_data: Some(ranking),
            exclude_by_stat_product: false,
            ..ListOptions::default()
        };
        let list = filtered_list(&GM, &arena, None, &o).map_err(|e| e.to_string())?;
        let known = |id: &str| ranking.iter().any(|r| r.species_id == id);
        let slots = list.iter().filter(|p| known(&p.species_id)).map(|p| {
            let charged = p.charged_moves.iter().flatten().map(|m| p.mv(m).id());
            let charged: Vec<_> = charged.collect();
            let fast = p.fast_move.map(|m| p.mv(m).id());
            format!("{} {fast:?} {charged:?}", p.species_id)
        });
        Ok(slots.collect())
    };
    check(0x7213, 12, |d| {
        let full = entries(d);
        let mut trimmed = full.clone();
        trimmed.iter_mut().for_each(RankingEntry::trim);
        let file = encode(&trimmed);
        let mut again = rankings(&file).map_err(|e| e.to_string())?;
        again.iter_mut().for_each(RankingEntry::trim);
        if again != trimmed {
            return Err(format!("{again:?} is not {trimmed:?}"));
        }
        let score = |l: &[RankingEntry]| l.iter().map(|r| r.score).collect::<Vec<_>>();
        if score(&full) != score(&again) || movesets(&full)? != movesets(&again)? {
            return Err(format!("{full:?}"));
        }
        Ok(())
    });
}

/// The trimmed file has the bytes of JSON.stringify: a whole score has no decimal point.
#[test]
fn a_trimmed_ranking_file() {
    let file = br#"[{"speciesId":"a","speciesName":"A","rating":5,"score":90.0,"scores":[1],"moveset":["F","C","D"],
        "moves":{"fastMoves":[{"moveId":"F","uses":2},{"moveId":"G","uses":1}],
        "chargedMoves":[{"moveId":"C","uses":3},{"moveId":"D","uses":null},{"moveId":"E","uses":0}]}},
        {"speciesId":"b","score":89.9}]"#;
    let mut list = rankings(file).unwrap();
    list.iter_mut().for_each(RankingEntry::trim);
    assert_eq!(
        String::from_utf8(encode(&list)).unwrap(),
        r#"[{"speciesId":"a","score":90,"moveset":["F","C","D"],"moves":{"fastMoves":[{"moveId":"F"}],"chargedMoves":[{"moveId":"C"},{"moveId":"D"}]}},{"speciesId":"b","score":89.9,"moveset":[],"moves":{}}]"#
    );
}

/// The trim of a file and the trim of its decoded entries give a run the same input.
#[test]
fn a_trimmed_file_reads_as_the_trimmed_entries() {
    check(0x7214, 200, |d| {
        let mut rows: Vec<_> = (0..d.below(12)).map(|_| row(d)).collect();
        for row in &mut rows {
            if d.flag() {
                // An override can write the fast move as a list.
                row["moveset"][0] = json!([row["moveset"][0]]);
            }
            if d.flag() {
                row["moves"]["extraChargedMoves"] = row["moves"]["chargedMoves"].clone();
            }
        }
        let mark = ["", "\u{feff}"][d.below(2)];
        let file = format!("{mark}{}", json!(rows));
        let mut want = rankings(file.as_bytes()).map_err(|e| e.to_string())?;
        want.iter_mut().for_each(RankingEntry::trim);
        let trimmed = trim_rankings(file.as_bytes()).map_err(|e| e.to_string())?;
        let got = rankings(&trimmed).map_err(|e| e.to_string())?;
        if got == want {
            Ok(())
        } else {
            Err(format!("{got:?} is not {want:?}"))
        }
    });
}

#[test]
fn a_trimmed_file_needs_a_score() {
    let error = trim_rankings(br#"[{"speciesId":"a","moveset":[],"moves":{}}]"#).unwrap_err();
    assert!(error.to_string().contains("missing field `score`"));
}

/// The trimmed file has the text of the input for the fast move in a list and for the whole score.
#[test]
fn a_trimmed_file_keeps_the_form_of_the_values() {
    for text in [
        r#"[{"speciesId":"a","score":1,"moveset":[["X"],"Y"],"moves":{}}]"#,
        r#"[{"speciesId":"a","score":99.0,"moveset":["X","Y"],"moves":{}}]"#,
    ] {
        let trimmed = trim_rankings(text.as_bytes()).unwrap();
        assert_eq!(String::from_utf8(trimmed).unwrap(), text);
    }
}

#[test]
fn a_trimmed_file_reads_an_escaped_id() {
    let trimmed = trim_rankings(br#"[{"speciesId":"\u0061","score":1}]"#).unwrap();
    assert_eq!(rankings(&trimmed).unwrap()[0].species_id, "a");
}

/// A run does not use `scores` and `uses`, so their values are not checked.
#[test]
fn a_trimmed_file_does_not_read_the_unused_fields() {
    let file = br#"[{"speciesId":"a","score":1,"scores":[null],"moves":{"fastMoves":[{"moveId":"F","uses":"x"}]}}]"#;
    let trimmed = trim_rankings(file).unwrap();
    assert_eq!(
        String::from_utf8(trimmed).unwrap(),
        r#"[{"speciesId":"a","score":1,"moveset":[],"moves":{"fastMoves":[{"moveId":"F"}]}}]"#
    );
}

/// The Megas of a custom cup: the ranking data has every row of the "all" ranking, then the rows of the "mega"
/// ranking for the species that "all" does not have. The low performers come from "all" only.
#[test]
fn a_custom_cup_adds_only_the_missing_megas() {
    let cup = GM.cup_by_name(CUSTOM_CUP).expect("custom cup");
    check(0x58AF, 200, |d| {
        let (all, mut mega) = (entries(d), entries(d));
        if d.flag() {
            // A species in both rankings.
            mega.extend(all.first().cloned());
        }
        let cfg = custom_config(
            cup.clone(),
            1500,
            Some(all.clone()),
            Some(mega.clone()),
            vec![],
        );
        let ids =
            |l: &[RankingEntry]| -> Vec<_> { l.iter().map(|e| e.species_id.clone()).collect() };
        let data = cfg.ranking_data.unwrap_or_default();
        let missing: Vec<_> = (mega.into_iter())
            .filter(|m| !ids(&all).contains(&m.species_id))
            .collect();
        let moves: Vec<_> = cfg.overrides[0]
            .pokemon
            .iter()
            .map(|o| &o.species_id)
            .collect();
        if cfg.all_overall.as_ref() != Some(&all)
            || data != [all.clone(), missing].concat()
            || !moves.into_iter().eq(&ids(&data))
        {
            return Err(format!("{:?} for {:?}", ids(&data), ids(&all)));
        }
        Ok(())
    });
}

/// `ranking_rows` reads what the ranker writes, and it accepts a file with fewer fields.
#[test]
fn ranking_rows_read_the_written_files() {
    let matchup = |opponent: &str, op_rating| MatchupOut {
        opponent: opponent.to_string(),
        rating: 700,
        op_rating,
    };
    let row = OverallEntry {
        species_id: "medicham".into(),
        species_name: "Medicham".into(),
        rating: 612,
        matchups: vec![matchup("registeel", Some(300))],
        counters: vec![matchup("azumarill", None)],
        moves: MovesOut::default(),
        moveset: Moveset {
            ids: ["COUNTER", "PSYCHIC", "none"].map(String::from).to_vec(),
            fast_array: true,
        },
        score: 90.1,
        scores: Some([Some(1.0), None, Some(3.0), Some(4.0), Some(5.0), Some(6.0)]),
        editor_score: None,
        editor_notes: None,
        stats: OverallStats {
            product: 2103,
            atk: 106.9,
            def: 139.4,
            hp: 141,
        },
    };
    let read = ranking_rows(&encode(&[&row])).unwrap();
    let want = RankingRow {
        species_id: row.species_id,
        species_name: row.species_name,
        rating: row.rating,
        matchups: row.matchups,
        counters: row.counters,
        moveset: row.moveset,
        score: Some(row.score),
        scores: row.scores.unwrap().to_vec(),
        stats: Some(row.stats),
    };
    assert_eq!(read, [want]);
    let short = ranking_rows(b"\xEF\xBB\xBF[{\"speciesId\":\"a\",\"score\":null}]").unwrap();
    assert_eq!((short[0].score, short[0].stats), (None, None));
}
