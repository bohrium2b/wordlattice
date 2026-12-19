//! Compile-time cached opening-book guesses and starter rankings.
//!
//! `build.rs` generates the tables once per build. The `Answers` universe uses
//! the official 2,015-answer list with a full cached decision tree and ranked
//! top-two recommendations from a depth-2 expected-value search. The `Accepted`
//! universe uses all 14,855 accepted guesses as possible answers and caches the
//! top two next guesses after each starter feedback pattern.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::dictionary::{official_answers, official_guesses};
use crate::solver::{rank_guesses, score_guess, GuessScore};
use crate::wordle::{score, Pattern};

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

fn pattern_is_solved(pattern: Pattern) -> bool {
    pattern.code() == 3u32.pow(pattern.len() as u32) - 1
}

/// WordleBot-style scores for one played guess.
#[derive(Clone, Debug, PartialEq)]
pub struct WordleBotScore {
    /// 0..99. How close the played guess is to the cached best guess instead of
    /// a no-information guess. A guess that does not reduce the candidates gets 0.
    pub skill: u8,
    /// 0..99. 50 is the expected amount of information; above 50 is luckier.
    pub luck: u8,
    pub expected_guesses: f64,
    pub best_expected_guesses: f64,
    pub worst_expected_guesses: f64,
    pub expected_entropy_bits: f64,
    pub actual_entropy_bits: f64,
    pub candidates_before: usize,
    pub candidates_after: usize,
    pub best_guess: String,
}

fn skill_from_scores(
    played: &GuessScore,
    candidates_before: usize,
    best_expected_guesses: f64,
) -> u8 {
    let worst_expected_guesses =
        1.0 + crate::ranking::expected_after_entropy((candidates_before as f64).log2());
    let zero_info = played.buckets.len() == 1 && !pattern_is_solved(played.buckets[0].0);
    if zero_info {
        0
    } else {
        let range = worst_expected_guesses - best_expected_guesses;
        let raw = if range <= 1e-9 {
            if played.expected_guesses <= best_expected_guesses + 1e-9 {
                1.0
            } else {
                0.0
            }
        } else {
            (worst_expected_guesses - played.expected_guesses) / range
        };
        (raw.clamp(0.0, 1.0) * 99.0).round() as u8
    }
}

/// Skill (0..99) of a played guess against `candidates` compared with `best_guess`.
pub fn score_guess_skill(
    guess: &str,
    pattern: Pattern,
    candidates: &[String],
    best_guess: &str,
) -> Option<u8> {
    let played = score_guess(guess, candidates)?;
    let remaining = played
        .buckets
        .iter()
        .find(|(bucket_pattern, _)| *bucket_pattern == pattern)
        .map(|(_, count)| *count)?;
    if remaining == 0 {
        return None;
    }
    let best = score_guess(best_guess, candidates)?;
    Some(skill_from_scores(
        &played,
        candidates.len(),
        best.expected_guesses,
    ))
}

/// Score a played guess with uniform official answers and the cached answer tree.
///
/// `history_before` contains every guess played before `guess`, including the
/// starter, with its feedback. Pass an empty slice when scoring the opening guess.
pub fn score_played_guess(
    starter: &str,
    history_before: &[(&str, Pattern)],
    guess: &str,
    pattern: Pattern,
) -> Option<WordleBotScore> {
    if guess.len() != 5 || pattern.len() != 5 {
        return None;
    }
    if history_before
        .iter()
        .any(|(history_guess, history_pattern)| {
            history_guess.len() != 5 || history_pattern.len() != 5
        })
    {
        return None;
    }
    let candidates: Vec<String> = official_answers()
        .iter()
        .filter(|answer| {
            history_before
                .iter()
                .all(|(history_guess, history_pattern)| {
                    score(history_guess, answer).ok() == Some(*history_pattern)
                })
        })
        .cloned()
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let played = score_guess(guess, &candidates)?;
    let remaining = played
        .buckets
        .iter()
        .find(|(bucket_pattern, _)| *bucket_pattern == pattern)
        .map(|(_, count)| *count)?;
    if remaining == 0 {
        return None;
    }
    let normalized = starter.to_ascii_lowercase();
    let best_guess = cached_guess(BookUniverse::Answers, normalized.as_str(), history_before)
        .map(str::to_owned)
        .or_else(|| {
            rank_guesses(&candidates, official_guesses(), 1)
                .into_iter()
                .next()
                .map(|score| score.guess)
        })?;
    let best_score = score_guess(&best_guess, &candidates)?;
    let best_expected_guesses = best_score.expected_guesses;
    let candidates_before = candidates.len();
    let worst_expected_guesses =
        1.0 + crate::ranking::expected_after_entropy((candidates_before as f64).log2());
    let skill = skill_from_scores(&played, candidates_before, best_expected_guesses);

    let n_f = candidates_before as f64;
    let info_for_count = |count: usize| (n_f / count as f64).log2();
    let actual_entropy_bits = info_for_count(remaining);
    let min_info = played
        .buckets
        .iter()
        .map(|(_, count)| info_for_count(*count))
        .fold(f64::INFINITY, f64::min);
    let max_info = played
        .buckets
        .iter()
        .map(|(_, count)| info_for_count(*count))
        .fold(f64::NEG_INFINITY, f64::max);
    let expected_entropy_bits = played.entropy_bits;
    let luck = if played.buckets.len() <= 1 || max_info - min_info <= 1e-12 {
        50.0
    } else if actual_entropy_bits >= expected_entropy_bits {
        let span = (max_info - expected_entropy_bits).max(1e-12);
        50.0 + 49.0 * ((actual_entropy_bits - expected_entropy_bits) / span).clamp(0.0, 1.0)
    } else {
        let span = (expected_entropy_bits - min_info).max(1e-12);
        50.0 - 50.0 * ((expected_entropy_bits - actual_entropy_bits) / span).clamp(0.0, 1.0)
    };
    Some(WordleBotScore {
        skill,
        luck: luck.round().clamp(0.0, 99.0) as u8,
        expected_guesses: played.expected_guesses,
        best_expected_guesses,
        worst_expected_guesses,
        expected_entropy_bits,
        actual_entropy_bits,
        candidates_before,
        candidates_after: remaining,
        best_guess,
    })
}
