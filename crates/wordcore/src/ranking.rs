//! Shared pattern scoring and ranking math.
//!
//! This module uses only the standard library, so `build.rs` can include it to
//! generate the compile-time opening book with the same scoring and lookahead
//! rules that the runtime solver uses.

#![allow(dead_code)]

use std::cmp::Ordering;
use std::collections::HashMap;

/// Number of top greedy guesses evaluated by the one-step lookahead ranking.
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

/// Cheap one-step lookahead cost for a guess.
///
/// Each feedback bucket assumes the next guess is the best candidate answer in
/// that bucket. The remaining state uses the entropy-to-expected-guesses
/// regression from 3b1b's Wordle solver. Lower values are better.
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
            let mut best_entropy = 0.0f64;
            for &answer_index in bucket {
                let second = answers[answer_index].as_bytes();
                touched.clear();
                for &other_index in bucket {
                    let second_code = score_code(second, answers[other_index].as_bytes()) as usize;
                    if counts[second_code] == 0 {
                        touched.push(second_code as u32);
                    }
                    counts[second_code] += 1;
                }
                let mut entropy = 0.0f64;
                for &pattern in &touched {
                    let count = counts[pattern as usize] as f64;
                    counts[pattern as usize] = 0;
                    let p = count / c_f;
                    entropy -= p * p.log2();
                }
                if entropy > best_entropy {
                    best_entropy = entropy;
                }
            }

            let remaining = (c_f.log2() - best_entropy).max(0.0);
            let hit = 1.0 / c_f;
            total += probability * (2.0 + (1.0 - hit) * expected_after_entropy(remaining));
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
            let mut best_entropy = 0.0f64;
            for &answer_index in &bucket {
                let second = answers[answer_index].as_bytes();
                let mut counts: HashMap<u32, usize> = HashMap::new();
                for &other_index in &bucket {
                    let second_code = score_code(second, answers[other_index].as_bytes());
                    *counts.entry(second_code).or_insert(0) += 1;
                }
                let mut entropy = 0.0f64;
                for count in counts.values() {
                    let p = *count as f64 / c_f;
                    entropy -= p * p.log2();
                }
                if entropy > best_entropy {
                    best_entropy = entropy;
                }
            }

            let remaining = (c_f.log2() - best_entropy).max(0.0);
            let hit = 1.0 / c_f;
            total += probability * (2.0 + (1.0 - hit) * expected_after_entropy(remaining));
        }
    }
    total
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
