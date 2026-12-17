//! Compile-time cached opening-book guesses and starter rankings.
//!
//! `build.rs` generates the tables once per build. The `Answers` universe uses
//! the official 2,015-answer list with a full cached decision tree and ranked
//! top-two recommendations from a depth-2 expected-value search. The `Accepted`
//! universe uses all 14,855 accepted guesses as possible answers and caches the
//! top two next guesses after each starter feedback pattern.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::wordle::Pattern;

const BOOK_DATA: &str = include_str!(concat!(env!("OUT_DIR"), "/opening_book.tsv"));
const RANKINGS_DATA: &str = include_str!(concat!(env!("OUT_DIR"), "/starter_rankings.tsv"));

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BookUniverse {
    Answers,
    Accepted,
}

#[derive(Clone, Copy, Default)]
struct RankedEntry {
    first: Option<&'static str>,
    second: Option<&'static str>,
}

type StarterBook = HashMap<Vec<u8>, RankedEntry>;

struct Book {
    answers: HashMap<&'static str, StarterBook>,
    accepted: HashMap<&'static str, StarterBook>,
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut answers: HashMap<&'static str, StarterBook> = HashMap::new();
    let mut accepted: HashMap<&'static str, StarterBook> = HashMap::new();
    for line in BOOK_DATA.lines() {
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split('\t');
        let universe = fields.next().unwrap_or_default();
        let starter = fields.next().unwrap_or_default();
        let path = fields.next().unwrap_or_default();
        let rank = fields.next().unwrap_or("1").parse::<u8>().unwrap_or(1);
        let guess = fields.next().unwrap_or_default();
        let path_bytes = decode_path(path);
        let target = match universe {
            "answers" => &mut answers,
            "accepted" => &mut accepted,
            _ => continue,
        };
        let entry = target
            .entry(starter)
            .or_default()
            .entry(path_bytes)
            .or_default();
        match rank {
            1 => entry.first = Some(guess),
            2 => entry.second = Some(guess),
            _ => {}
        }
    }
    Book { answers, accepted }
});

fn decode_path(hex: &str) -> Vec<u8> {
    let (pairs, _) = hex.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|pair| {
            let text = std::str::from_utf8(pair.as_slice()).unwrap_or("00");
            u8::from_str_radix(text, 16).unwrap_or(0)
        })
        .collect()
}

fn books_for(universe: BookUniverse) -> &'static HashMap<&'static str, StarterBook> {
    match universe {
        BookUniverse::Answers => &BOOK.answers,
        BookUniverse::Accepted => &BOOK.accepted,
    }
}

/// Starters that have cached guesses in a universe.
pub fn starters(universe: BookUniverse) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = books_for(universe).keys().copied().collect();
    names.sort_unstable();
    names
}

fn lookup_entry(
    universe: BookUniverse,
    starter: &str,
    history: &[(&str, Pattern)],
) -> Option<&'static RankedEntry> {
    let normalized = starter.to_ascii_lowercase();
    let book = books_for(universe).get(normalized.as_str())?;
    let mut path: Vec<u8> = Vec::new();
    let mut entry = book.get(&path)?;
    let mut expected = entry.first?;
    for (guess, pattern) in history {
        if !guess.eq_ignore_ascii_case(expected) || pattern.len() != 5 {
            return None;
        }
        let code = pattern.code();
        if code > u8::MAX as u32 {
            return None;
        }
        path.push(code as u8);
        entry = book.get(&path)?;
        expected = entry.first?;
    }
    Some(entry)
}

/// Follow cached rank-1 guesses from `starter` and return the next guess.
///
/// `history` contains the guesses played after (and including) the starter and
/// their feedback. The cache only replies when the played guesses match the
/// cached path. A missing path returns `None`, so callers can fall back to the
/// regular ranker.
pub fn cached_guess(
    universe: BookUniverse,
    starter: &str,
    history: &[(&str, Pattern)],
) -> Option<&'static str> {
    lookup_entry(universe, starter, history).and_then(|entry| entry.first)
}

/// Return cached top recommendations for the state after `history`.
///
/// Rank 1 is the guess used to build the full tree. Rank 2 is the next best
/// cached guess for the same path. A missing path returns an empty vector.
pub fn cached_recommendations(
    universe: BookUniverse,
    starter: &str,
    history: &[(&str, Pattern)],
    limit: usize,
) -> Vec<&'static str> {
    if limit == 0 {
        return Vec::new();
    }
    let Some(entry) = lookup_entry(universe, starter, history) else {
        return Vec::new();
    };
    let mut recommendations = Vec::with_capacity(limit.min(2));
    if let Some(first) = entry.first {
        recommendations.push(first);
    }
    if limit >= 2 {
        if let Some(second) = entry.second {
            recommendations.push(second);
        }
    }
    recommendations
}

/// Full-tree statistics for one starter word over the official answer list.
#[derive(Clone, Debug, PartialEq)]
pub struct StarterRanking {
    /// Rank by expected guesses, then failure risk and worst case.
    pub rank: u32,
    pub starter: &'static str,
    pub answers: u32,
    pub total_guesses: u64,
    /// Average guesses per answer, including the opening guess.
    pub expected_guesses: f64,
    /// Average future guesses after the opening guess (WordleBot-style expected steps).
    pub expected_after_opening: f64,
    pub max_guesses: u8,
    /// Number of answers that need more than six guesses.
    pub failures_over_six: u32,
    /// Counts indexed by total guess count minus one.
    pub histogram: Vec<u32>,
}

static RANKINGS: LazyLock<Vec<StarterRanking>> = LazyLock::new(|| {
    let mut rankings = Vec::new();
    for line in RANKINGS_DATA.lines() {
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split('\t');
        let rank = fields
            .next()
            .unwrap_or_default()
            .parse::<u32>()
            .unwrap_or(0);
        let starter = fields.next().unwrap_or_default();
        let answers = fields
            .next()
            .unwrap_or_default()
            .parse::<u32>()
            .unwrap_or(0);
        let total_guesses = fields
            .next()
            .unwrap_or_default()
            .parse::<u64>()
            .unwrap_or(0);
        let max_guesses = fields.next().unwrap_or_default().parse::<u8>().unwrap_or(0);
        let failures_over_six = fields
            .next()
            .unwrap_or_default()
            .parse::<u32>()
            .unwrap_or(0);
        let histogram_text = fields.next().unwrap_or_default();
        let histogram = if histogram_text.is_empty() {
            Vec::new()
        } else {
            histogram_text
                .split(',')
                .map(|count| count.parse::<u32>().unwrap_or(0))
                .collect()
        };
        let expected_guesses = if answers == 0 {
            0.0
        } else {
            total_guesses as f64 / answers as f64
        };
        rankings.push(StarterRanking {
            rank,
            starter,
            answers,
            total_guesses,
            expected_guesses,
            expected_after_opening: expected_guesses - 1.0,
            max_guesses,
            failures_over_six,
            histogram,
        });
    }
    rankings
});

/// Starter words ranked by expected guesses over the full cached tree.
pub fn starter_rankings() -> &'static [StarterRanking] {
    &RANKINGS
}

/// Look up one starter's full-tree ranking.
pub fn starter_ranking(starter: &str) -> Option<&'static StarterRanking> {
    let normalized = starter.to_ascii_lowercase();
    RANKINGS
        .iter()
        .find(|ranking| ranking.starter == normalized.as_str())
}
