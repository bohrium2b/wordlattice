//! Shared pattern scoring and ranking math.
//!
//! This module uses only the standard library, so `build.rs` can include it to
//! generate the compile-time opening book with the same scoring and lookahead
//! rules that the runtime solver uses.

#![allow(dead_code)]

use std::cmp::Ordering;
use std::collections::HashMap;

/// Number of top greedy guesses evaluated by the deeper lookahead ranking.
pub const LOOKAHEAD_WINDOW: usize = 25;

const MAX_WORD_LEN: usize = 15;

const POW3: [u32; MAX_WORD_LEN + 1] = [
    1, 3, 9, 27, 81, 243, 729, 2187, 6561, 19_683, 59_049, 177_147, 531_441, 1_594_323, 4_782_969,
    14_348_907,
];

/// Wordle pattern for pre-validated lowercase ASCII words of equal length.
///
/// Each cell is a base-3 digit with the first cell least significant:
/// 0 = gray, 1 = yellow, 2 = green.
pub fn score_code(guess: &[u8], answer: &[u8]) -> u32 {
    debug_assert_eq!(guess.len(), answer.len());
    debug_assert!(guess.len() <= MAX_WORD_LEN);

    let mut remaining = [0u8; 26];
    let mut digits = [0u8; MAX_WORD_LEN];

    for index in 0..guess.len() {
        if guess[index] == answer[index] {
            digits[index] = 2;
        } else {
            remaining[(answer[index] - b'a') as usize] += 1;
        }
    }

    let mut code = 0u32;
    for index in 0..guess.len() {
        if digits[index] != 2 {
            let letter = (guess[index] - b'a') as usize;
            if remaining[letter] > 0 {
                remaining[letter] -= 1;
                digits[index] = 1;
            }
        }
        code += (digits[index] as u32) * POW3[index];
    }

    code
}

#[derive(Clone, Debug, PartialEq)]
pub struct GreedySummary {
    pub entropy_bits: f64,
    pub expected_remaining: f64,
    pub worst_case: usize,
    /// Non-empty `(pattern code, count)` groups, ordered by pattern code.
    pub buckets: Vec<(u32, usize)>,
}

const FIVE_LETTER_PATTERNS: usize = 243;

/// Compute entropy, worst case, expected remaining words, and bucket counts.
pub fn greedy_summary(guess: &str, answers: &[String]) -> GreedySummary {
    let guess_bytes = guess.as_bytes();
    let len = guess_bytes.len();
    if answers.is_empty() {
        return GreedySummary {
            entropy_bits: 0.0,
            expected_remaining: 0.0,
            worst_case: 0,
            buckets: Vec::new(),
        };
    }

    let pattern_count = POW3[len] as usize;
    if pattern_count == FIVE_LETTER_PATTERNS {
        let mut counts = [0usize; FIVE_LETTER_PATTERNS];
        for answer in answers {
            counts[score_code(guess_bytes, answer.as_bytes()) as usize] += 1;
        }
        summarize_slice(&counts, answers.len())
    } else if len <= 7 {
        let mut counts = vec![0usize; pattern_count];
        for answer in answers {
            counts[score_code(guess_bytes, answer.as_bytes()) as usize] += 1;
        }
        summarize_slice(&counts, answers.len())
    } else {
        let mut map: HashMap<u32, usize> = HashMap::new();
        for answer in answers {
            *map.entry(score_code(guess_bytes, answer.as_bytes()))
                .or_insert(0) += 1;
        }
        let mut buckets: Vec<(u32, usize)> = map.into_iter().collect();
        buckets.sort_unstable_by_key(|(code, _)| *code);
        summarize_buckets(&buckets, answers.len())
    }
}

fn summarize_slice(counts: &[usize], total: usize) -> GreedySummary {
    let mut buckets = Vec::new();
    for (code, &count) in counts.iter().enumerate() {
        if count != 0 {
            buckets.push((code as u32, count));
        }
    }
    summarize_buckets(&buckets, total)
}

fn summarize_buckets(buckets: &[(u32, usize)], total: usize) -> GreedySummary {
    let total_f = total as f64;
    let mut entropy_bits = 0.0f64;
    let mut expected_remaining = 0.0f64;
    let mut worst_case = 0usize;
    for &(_, count) in buckets {
        let count_f = count as f64;
        let probability = count_f / total_f;
        entropy_bits -= probability * probability.log2();
        expected_remaining += probability * count_f;
        worst_case = worst_case.max(count);
    }
    GreedySummary {
        entropy_bits: entropy_bits + 0.0,
        expected_remaining,
        worst_case,
        buckets: buckets.to_vec(),
    }
}

/// Map remaining entropy in bits to an expected guess count, following 3b1b's
/// regression: `2 - 2^-H + 1.5 H / 11.5`.
pub fn expected_after_entropy(bits: f64) -> f64 {
    let solved_next = (-bits).exp2();
    solved_next + 2.0 * (1.0 - solved_next) + 1.5 * bits / 11.5
}

/// Two-step expected-guess cost for a guess.
///
/// Each feedback bucket estimates the next guess by trying every candidate
/// answer in the bucket and scoring its real feedback buckets. Each resulting
/// sub-bucket uses the entropy-to-expected-guesses regression from 3b1b's
/// Wordle solver. Lower values are better.
pub fn lookahead_cost(guess: &str, answers: &[String]) -> f64 {
    if answers.is_empty() {
        return 0.0;
    }
    let guess_bytes = guess.as_bytes();
    let len = guess_bytes.len();
    let n = answers.len() as f64;
    let pattern_count = POW3[len] as usize;
    let green_code = POW3[len] - 1;
    let small = pattern_count <= 59_049;

    let mut total = 0.0f64;
    if small {
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); pattern_count];
        for (index, answer) in answers.iter().enumerate() {
            let code = score_code(guess_bytes, answer.as_bytes()) as usize;
            buckets[code].push(index);
        }
        let mut counts = vec![0usize; pattern_count];
        let mut touched: Vec<u32> = Vec::new();
        for (code, bucket) in buckets.iter().enumerate() {
            if bucket.is_empty() {
                continue;
            }
            let c = bucket.len();
            let probability = c as f64 / n;
            if code as u32 == green_code {
                total += probability;
                continue;
            }
            if c == 1 {
                total += probability * 2.0;
                continue;
            }

            let c_f = c as f64;
            let mut best_remaining = f64::INFINITY;
            for &answer_index in bucket {
                let second = answers[answer_index].as_bytes();
                let remaining = remaining_after_second(
                    second,
                    bucket,
                    answers,
                    &mut counts,
                    &mut touched,
                    c_f,
                    green_code,
                );
                if remaining < best_remaining {
                    best_remaining = remaining;
                }
            }

            total += probability * (2.0 + best_remaining);
        }
    } else {
        let mut map: HashMap<u32, Vec<usize>> = HashMap::new();
        for (index, answer) in answers.iter().enumerate() {
            let code = score_code(guess_bytes, answer.as_bytes());
            map.entry(code).or_default().push(index);
        }
        let mut groups: Vec<(u32, Vec<usize>)> = map.into_iter().collect();
        groups.sort_unstable_by_key(|(code, _)| *code);
        for (code, bucket) in groups {
            let c = bucket.len();
            let probability = c as f64 / n;
            if code == green_code {
                total += probability;
                continue;
            }
            if c == 1 {
                total += probability * 2.0;
                continue;
            }

            let c_f = c as f64;
            let mut best_remaining = f64::INFINITY;
            for &answer_index in &bucket {
                let second = answers[answer_index].as_bytes();
                let remaining =
                    remaining_after_second_map(second, &bucket, answers, c_f, green_code);
                if remaining < best_remaining {
                    best_remaining = remaining;
                }
            }

            total += probability * (2.0 + best_remaining);
        }
    }
    total
}

#[allow(clippy::too_many_arguments)]
fn remaining_after_second(
    second: &[u8],
    bucket: &[usize],
    answers: &[String],
    counts: &mut [usize],
    touched: &mut Vec<u32>,
    c_f: f64,
    green_code: u32,
) -> f64 {
    touched.clear();
    for &other_index in bucket {
        let code = score_code(second, answers[other_index].as_bytes()) as usize;
        if counts[code] == 0 {
            touched.push(code as u32);
        }
        counts[code] += 1;
    }
    let mut remaining = 0.0f64;
    for &pattern in touched.iter() {
        let count = counts[pattern as usize];
        counts[pattern as usize] = 0;
        if pattern == green_code {
            continue;
        }
        let count_f = count as f64;
        remaining += (count_f / c_f) * expected_after_entropy(count_f.log2());
    }
    remaining
}

fn remaining_after_second_map(
    second: &[u8],
    bucket: &[usize],
    answers: &[String],
    c_f: f64,
    green_code: u32,
) -> f64 {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for &other_index in bucket {
        let second_code = score_code(second, answers[other_index].as_bytes());
        *counts.entry(second_code).or_insert(0) += 1;
    }
    let mut remaining = 0.0f64;
    for (pattern, count) in counts {
        if pattern == green_code {
            continue;
        }
        let count_f = count as f64;
        remaining += (count_f / c_f) * expected_after_entropy(count_f.log2());
    }
    remaining
}

/// Weighted feedback summary for likely-answer ranking.
#[derive(Clone, Debug, PartialEq)]
pub struct WeightedSummary {
    pub entropy_bits: f64,
    pub expected_remaining: f64,
    pub worst_case: usize,
    /// Non-empty `(pattern code, count)` groups, ordered by pattern code.
    pub buckets: Vec<(u32, usize)>,
    /// Normalized weight of each bucket, aligned with `buckets`.
    pub bucket_probabilities: Vec<f64>,
    /// Total normalized weight of answers equal to the guess.
    pub guess_probability: f64,
    /// Entropy of the normalized answer weights before the guess.
    pub prior_entropy: f64,
}

/// Weighted version of [`greedy_summary`]: answers carry non-negative weights,
/// treated as the prior probability that each answer is the real one.
///
/// Returns `None` when `weights` does not match `answers` or sums to zero.
pub fn weighted_summary(
    guess: &str,
    answers: &[String],
    weights: &[f64],
) -> Option<WeightedSummary> {
    if answers.is_empty() || answers.len() != weights.len() {
        return None;
    }
    let total: f64 = weights
        .iter()
        .filter(|weight| weight.is_finite() && **weight > 0.0)
        .sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let guess_bytes = guess.as_bytes();
    let len = guess_bytes.len();
    if len == 0 || len > MAX_WORD_LEN {
        return None;
    }
    let mut guess_probability = 0.0f64;
    let mut prior_entropy = 0.0f64;
    let mut bucket_counts: Vec<(u32, usize)> = Vec::new();
    let mut bucket_probabilities: Vec<f64> = Vec::new();
    let mut entropy_bits = 0.0f64;
    let mut expected_remaining = 0.0f64;
    let mut worst_case = 0usize;

    if len == 5 {
        let mut counts = [0u16; FIVE_LETTER_PATTERNS];
        let mut probabilities = [0.0f64; FIVE_LETTER_PATTERNS];
        let mut touched = [0u8; FIVE_LETTER_PATTERNS];
        let mut touched_count = 0usize;
        for (answer, &weight) in answers.iter().zip(weights.iter()) {
            let weight = if weight.is_finite() && weight > 0.0 {
                weight
            } else {
                0.0
            };
            if weight == 0.0 {
                continue;
            }
            let probability = weight / total;
            prior_entropy -= probability * probability.log2();
            if answer == guess {
                guess_probability += probability;
            }
            let code = score_code(guess_bytes, answer.as_bytes()) as usize;
            if counts[code] == 0 {
                touched[touched_count] = code as u8;
                touched_count += 1;
            }
            counts[code] += 1;
            probabilities[code] += probability;
        }
        let mut touched_slice = touched[..touched_count].to_vec();
        touched_slice.sort_unstable();
        for code in touched_slice {
            let code = code as usize;
            let count = counts[code] as usize;
            let probability = probabilities[code];
            entropy_bits -= probability * probability.log2();
            expected_remaining += probability * count as f64;
            worst_case = worst_case.max(count);
            bucket_counts.push((code as u32, count));
            bucket_probabilities.push(probability);
        }
    } else {
        let pattern_count = POW3[len] as usize;
        let mut counts = vec![0usize; pattern_count];
        let mut probabilities = vec![0.0f64; pattern_count];
        let mut touched: Vec<u32> = Vec::new();
        for (answer, &weight) in answers.iter().zip(weights.iter()) {
            let weight = if weight.is_finite() && weight > 0.0 {
                weight
            } else {
                0.0
            };
            if weight == 0.0 {
                continue;
            }
            let probability = weight / total;
            prior_entropy -= probability * probability.log2();
            if answer == guess {
                guess_probability += probability;
            }
            let code = score_code(guess_bytes, answer.as_bytes()) as usize;
            if counts[code] == 0 {
                touched.push(code as u32);
            }
            counts[code] += 1;
            probabilities[code] += probability;
        }
        touched.sort_unstable();
        for code in touched {
            let count = counts[code as usize];
            let probability = probabilities[code as usize];
            entropy_bits -= probability * probability.log2();
            expected_remaining += probability * count as f64;
            worst_case = worst_case.max(count);
            bucket_counts.push((code, count));
            bucket_probabilities.push(probability);
        }
    }

    Some(WeightedSummary {
        entropy_bits: entropy_bits + 0.0,
        expected_remaining,
        worst_case,
        buckets: bucket_counts,
        bucket_probabilities,
        guess_probability,
        prior_entropy: prior_entropy + 0.0,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GreedyMetrics {
    pub entropy_bits: f64,
    pub expected_remaining: f64,
    pub worst_case: usize,
}

/// Build `-p log2(p)` terms for every possible bucket count.
pub fn entropy_table(total: usize) -> Vec<f64> {
    let total_f = total as f64;
    (0..=total)
        .map(|count| {
            if count == 0 {
                0.0
            } else {
                let probability = count as f64 / total_f;
                -probability * probability.log2()
            }
        })
        .collect()
}

/// Fast metrics-only greedy scoring using precomputed entropy terms for `answers.len()`.
pub fn greedy_metrics_with_table(
    guess: &str,
    answers: &[String],
    entropy_terms: &[f64],
) -> GreedyMetrics {
    if answers.is_empty() {
        return GreedyMetrics {
            entropy_bits: 0.0,
            expected_remaining: 0.0,
            worst_case: 0,
        };
    }
    let guess_bytes = guess.as_bytes();
    let len = guess_bytes.len();
    let total = answers.len() as f64;
    let pattern_count = POW3[len] as usize;

    if pattern_count == FIVE_LETTER_PATTERNS {
        let mut counts = [0u32; FIVE_LETTER_PATTERNS];
        let mut touched = [0u8; FIVE_LETTER_PATTERNS];
        let mut touched_count = 0usize;
        for answer in answers {
            let code = score_code(guess_bytes, answer.as_bytes()) as usize;
            if counts[code] == 0 {
                touched[touched_count] = code as u8;
                touched_count += 1;
            }
            counts[code] += 1;
        }
        let mut entropy_bits = 0.0f64;
        let mut expected_remaining = 0.0f64;
        let mut worst_case = 0usize;
        for &touched_code in &touched[..touched_count] {
            let count = counts[touched_code as usize] as usize;
            counts[touched_code as usize] = 0;
            let count_f = count as f64;
            entropy_bits += entropy_terms[count];
            expected_remaining += (count_f / total) * count_f;
            worst_case = worst_case.max(count);
        }
        GreedyMetrics {
            entropy_bits: entropy_bits + 0.0,
            expected_remaining,
            worst_case,
        }
    } else if len <= 7 {
        let mut counts = vec![0usize; pattern_count];
        let mut touched: Vec<u32> = Vec::new();
        for answer in answers {
            let code = score_code(guess_bytes, answer.as_bytes());
            if counts[code as usize] == 0 {
                touched.push(code);
            }
            counts[code as usize] += 1;
        }
        let mut entropy_bits = 0.0f64;
        let mut expected_remaining = 0.0f64;
        let mut worst_case = 0usize;
        for &code in &touched {
            let count = counts[code as usize] as usize;
            let count_f = count as f64;
            entropy_bits += entropy_terms[count];
            expected_remaining += (count_f / total) * count_f;
            worst_case = worst_case.max(count);
        }
        GreedyMetrics {
            entropy_bits: entropy_bits + 0.0,
            expected_remaining,
            worst_case,
        }
    } else {
        let mut counts: HashMap<u32, usize> = HashMap::new();
        for answer in answers {
            *counts
                .entry(score_code(guess_bytes, answer.as_bytes()))
                .or_insert(0) += 1;
        }
        let mut entropy_bits = 0.0f64;
        let mut expected_remaining = 0.0f64;
        let mut worst_case = 0usize;
        for &count in counts.values() {
            let count_f = count as f64;
            entropy_bits += entropy_terms[count];
            expected_remaining += (count_f / total) * count_f;
            worst_case = worst_case.max(count);
        }
        GreedyMetrics {
            entropy_bits: entropy_bits + 0.0,
            expected_remaining,
            worst_case,
        }
    }
}

/// Fast metrics-only greedy scoring without building the bucket list.
pub fn greedy_metrics(guess: &str, answers: &[String]) -> GreedyMetrics {
    let table = entropy_table(answers.len());
    greedy_metrics_with_table(guess, answers, &table)
}

/// Order greedy metrics with the same rules as [`crate::solver`].
pub fn compare_metrics(
    left_guess: &str,
    left: &GreedyMetrics,
    left_is_candidate: bool,
    right_guess: &str,
    right: &GreedyMetrics,
    right_is_candidate: bool,
) -> Ordering {
    right
        .entropy_bits
        .total_cmp(&left.entropy_bits)
        .then_with(|| left.worst_case.cmp(&right.worst_case))
        .then_with(|| left.expected_remaining.total_cmp(&right.expected_remaining))
        .then_with(|| right_is_candidate.cmp(&left_is_candidate))
        .then_with(|| left_guess.cmp(right_guess))
}
