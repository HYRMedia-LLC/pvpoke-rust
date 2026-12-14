//! Key matchups and counters.

use super::rows::Match;
use super::score::sort_desc_by_key;

/// Counters and key matchups kept per Pokemon.
const KEY_MATCHUP_MAX: usize = 5;
/// A rating above it is a win, below it a loss.
const WIN_LINE: i32 = 500;

/// `selectKeyMatchups`: the key matchups and the counters of a row, from its matches (which it reorders).
/// `bidoof` is the "bidoof" cup: every visited match qualifies, and one match can be both.
///
/// Counters are the first losses in opponent score order (the most dangerous opponents first). Key matchups are
/// the first wins in score order, except that the matches the counter search looked at come first, in that
/// order: PvPoke clears their score before it sorts by score. Only the key matchups the counter search did not
/// look at keep their opponent rating in the file. A score without a value compares equal to every score, so
/// it keeps its place.
pub(super) fn select_key_matchups(matches: &mut [Match], bidoof: bool) -> (Vec<Match>, Vec<Match>) {
    let no_nan = |x: Option<f64>| x.filter(|v| !v.is_nan());
    sort_desc_by_key(matches, |m| no_nan(m.op_score));
    let count = KEY_MATCHUP_MAX.min(matches.len());

    // The worst matchups for counters.
    let mut visited = matches.len();
    let mut counters = Vec::with_capacity(count);
    for (i, m) in matches.iter().enumerate() {
        if m.rating < WIN_LINE || bidoof {
            counters.push(*m);
            if counters.len() >= count {
                visited = i + 1;
                break;
            }
        }
    }
    counters.sort_by_key(|m| m.rating);
    for (i, m) in matches.iter_mut().enumerate() {
        m.keep_op_rating = i >= visited;
    }

    // The best matchups, weighted by opponent rank.
    sort_desc_by_key(&mut matches[visited..], |m| no_nan(m.score));
    let mut matchups = Vec::with_capacity(count);
    for m in matches.iter() {
        if m.rating > WIN_LINE || bidoof {
            matchups.push(*m);
            if matchups.len() >= count {
                break;
            }
        }
    }
    matchups.sort_by_key(|m| std::cmp::Reverse(m.rating));
    (matchups, counters)
}
