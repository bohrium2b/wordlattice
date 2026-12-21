//! English word-frequency data and priors for likely-answer ranking.
//!
//! Frequencies come from Peter Norvig's `count_1w.txt` (Google Web Trillion
//! Word Corpus, MIT License), filtered to the bundled Wordle accepted guesses.
//! The prior follows the 3b1b Wordle approach: sort words by frequency and map
//! their rank through a sigmoid, so the most common words get a high
//! probability of being the answer and rare words get a very low one.

use std::collections::HashMap;
use std::sync::LazyLock;

const WORD_FREQUENCIES: &str = include_str!("../../../assets/words/word_frequencies.txt");

/// Share of ranked words that the sigmoid prior treats as common.
/// Matches 3b1b's `n_common = 3000` over 12,972 words.
const COMMON_FRACTION: f64 = 3000.0 / 12_972.0;
/// Width of the sigmoid ramp in logit units (3b1b's `width_under_sigmoid`).
const PRIOR_WIDTH: f64 = 10.0;
/// Prior for words with no corpus frequency entry.
const UNKNOWN_PRIOR: f64 = 0.0001;
/// Prior at or above which a word counts as a likely answer.
/// This is roughly the 3,000 most common words in the table.
pub const LIKELY_PRIOR: f64 = 0.25;

struct FrequencyTable {
    counts: HashMap<&'static str, u64>,
    priors: HashMap<&'static str, f64>,
    ranks: HashMap<&'static str, usize>,
    ranked_words: usize,
}

static TABLE: LazyLock<FrequencyTable> = LazyLock::new(|| {
    let mut entries: Vec<(&'static str, u64)> = Vec::new();
    for line in WORD_FREQUENCIES.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(word) = fields.next() else {
            continue;
        };
        let Some(count) = fields.next().and_then(|text| text.parse::<u64>().ok()) else {
            continue;
        };
        if count > 0 {
            entries.push((word, count));
        }
    }

    let mut counts = HashMap::with_capacity(entries.len());
    for &(word, count) in &entries {
        counts.insert(word, count);
    }

    // Most frequent first; ties break alphabetically for a stable rank.
    entries.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    let ranked_words = entries.len();
    let mut priors = HashMap::with_capacity(ranked_words);
    let mut ranks = HashMap::with_capacity(ranked_words);
    let span = ranked_words.saturating_sub(1).max(1) as f64;
    // Ramp runs from PRIOR_WIDTH / 2 above the bottom rank to the same distance
    // below the top, shifted so COMMON_FRACTION of words sit in the upper half.
    let center = PRIOR_WIDTH * (-0.5 + COMMON_FRACTION);
    for (index, (word, _)) in entries.into_iter().enumerate() {
        // Rarest word gets the lowest x, most frequent the highest.
        let ascending = (ranked_words - 1 - index) as f64 / span;
        let x = center - PRIOR_WIDTH / 2.0 + ascending * PRIOR_WIDTH;
        priors.insert(word, sigmoid(x));
        ranks.insert(word, index + 1);
    }

    FrequencyTable {
        counts,
        priors,
        ranks,
        ranked_words,
    }
});

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Raw corpus occurrence count for a word, if the frequency table has it.
pub fn frequency(word: &str) -> Option<u64> {
    let normalized = word.to_ascii_lowercase();
    TABLE.counts.get(normalized.as_str()).copied()
}

/// 1-based frequency rank among bundled words (1 = most common).
pub fn rank(word: &str) -> Option<usize> {
    let normalized = word.to_ascii_lowercase();
    TABLE.ranks.get(normalized.as_str()).copied()
}

/// Number of words in the frequency table.
pub fn ranked_word_count() -> usize {
    TABLE.ranked_words
}

/// Likelihood prior in `(0, 1)` that a word is the answer, based on corpus frequency.
///
/// Common words get values close to 1, rare words close to 0, and words with no
/// frequency entry get a small constant prior.
pub fn prior(word: &str) -> f64 {
    let normalized = word.to_ascii_lowercase();
    TABLE
        .priors
        .get(normalized.as_str())
        .copied()
        .unwrap_or(UNKNOWN_PRIOR)
}

/// Whether a word is common enough to count as a likely answer.
pub fn is_likely(word: &str) -> bool {
    prior(word) >= LIKELY_PRIOR
}

/// Accepted guesses that are likely answers and fit `constraints`.
///
/// Results are ordered by prior, most likely first, then alphabetically.
pub fn likely_words_matching(constraints: &crate::constraints::Constraints) -> Vec<String> {
    if constraints.len() != 5 || !constraints.is_possible() {
        return Vec::new();
    }
    let mut words: Vec<String> = crate::dictionary::official_guesses()
        .iter()
        .filter(|word| is_likely(word) && constraints.matches(word))
        .cloned()
        .collect();
    words.sort_by(|left, right| {
        prior(right)
            .total_cmp(&prior(left))
            .then_with(|| left.cmp(right))
    });
    words
}

/// Likely words inside `words`, most likely first, then alphabetically.
///
/// This follows the WordleBot 2.0 split of remaining answers into likely and
/// other words: the likely set is the common words that still fit.
pub fn likely_words(words: &[String]) -> Vec<String> {
    let mut likely: Vec<String> = words
        .iter()
        .filter(|word| is_likely(word))
        .cloned()
        .collect();
    likely.sort_by(|left, right| {
        prior(right)
            .total_cmp(&prior(left))
            .then_with(|| left.cmp(right))
    });
    likely
}

/// Normalize non-negative weights so they sum to 1. Returns `None` if the sum is zero.
pub fn normalize(weights: &[f64]) -> Option<Vec<f64>> {
    let total: f64 = weights.iter().filter(|weight| **weight > 0.0).sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    Some(weights.iter().map(|weight| weight / total).collect())
}

/// Parse a plain-text frequency table with `word count` or `word<TAB>count` lines.
/// Blank lines and `#` comments are ignored. Non-positive counts are skipped.
pub fn parse_frequencies(text: &str) -> Vec<(String, u64)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut fields = line.split_whitespace();
            let word = fields.next()?.to_ascii_lowercase();
            let count = fields.next()?.parse::<u64>().ok()?;
            if word.is_empty() || !word.bytes().all(|byte| byte.is_ascii_lowercase()) || count == 0
            {
                return None;
            }
            Some((word, count))
        })
        .collect()
}
