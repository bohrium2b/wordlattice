//! Candidate filtering and incremental information-theoretic guess ranking.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::constraints::Constraints;
use crate::wordle::{score_bytes, validate_word, Pattern, MAX_WORD_LEN};

#[derive(Clone, Debug, PartialEq)]
pub struct GuessScore {
    pub guess: String,
    pub entropy_bits: f64,
    pub expected_remaining: f64,
    pub worst_case: usize,
    /// Non-empty feedback groups, ordered by pattern code.
    pub buckets: Vec<(Pattern, usize)>,
}

pub fn filter_words<'a>(words: &'a [String], constraints: &Constraints) -> Vec<&'a str> {
    if !constraints.is_possible() {
        return Vec::new();
    }
    words
        .iter()
        .filter(|word| constraints.matches(word))
        .map(String::as_str)
        .collect()
}

/// Score one guess against every remaining answer.
///
/// Returns `None` for empty or incompatible inputs. All strings must be lowercase.
pub fn score_guess(guess: &str, answers: &[String]) -> Option<GuessScore> {
    let first = answers.first()?;
    let len = first.len();
    if guess.len() != len
        || validate_word(guess).is_err()
        || answers.iter().any(|answer| {
            answer.len() != len || !answer.bytes().all(|byte| byte.is_ascii_lowercase())
        })
    {
        return None;
    }

    score_validated(guess, answers)
}

/// Score a guess against answers that are already known to be valid and equally long.
fn score_validated(guess: &str, answers: &[String]) -> Option<GuessScore> {
    let len = answers.first()?.len();
    let pattern_count = 3usize.pow(len as u32);
    let mut counts = vec![0usize; pattern_count];
    let guess_bytes = guess.as_bytes();
    for answer in answers {
        let pattern = score_bytes(guess_bytes, answer.as_bytes());
        counts[pattern.code() as usize] += 1;
    }

    let total = answers.len() as f64;
    let mut entropy_bits = 0.0f64;
    let mut expected_remaining = 0.0f64;
    let mut worst_case = 0usize;
    let mut buckets = Vec::new();

    for (code, count) in counts.into_iter().enumerate() {
        if count == 0 {
            continue;
        }
        let count_f = count as f64;
        let probability = count_f / total;
        entropy_bits -= probability * probability.log2();
        expected_remaining += probability * count_f;
        worst_case = worst_case.max(count);
        buckets.push((Pattern::from_code(code as u32, len), count));
    }

    Some(GuessScore {
        guess: guess.to_owned(),
        entropy_bits: entropy_bits + 0.0,
        expected_remaining,
        worst_case,
        buckets,
    })
}

fn compare_scores(left: &GuessScore, right: &GuessScore) -> Ordering {
    right
        .entropy_bits
        .total_cmp(&left.entropy_bits)
        .then_with(|| left.worst_case.cmp(&right.worst_case))
        .then_with(|| left.expected_remaining.total_cmp(&right.expected_remaining))
        .then_with(|| left.guess.cmp(&right.guess))
}

/// Rank every compatible guess in one call. For UI use, prefer [`RankingJob`].
pub fn rank_guesses(answers: &[String], guesses: &[String], limit: usize) -> Vec<GuessScore> {
    let job = RankingJob::new(answers, guesses, limit);
    job.finish()
}

/// A cancellable ranking computation that can be advanced a bounded number of pairs at a time.
#[derive(Clone, Debug)]
pub struct RankingJob {
    answers: Vec<String>,
    guesses: Vec<String>,
    next_guess: usize,
    limit: usize,
    best: Vec<GuessScore>,
}

impl RankingJob {
    pub fn new(answers: &[String], guesses: &[String], limit: usize) -> Self {
        let len = answers.first().map(String::len).unwrap_or(0);
        let valid_answers: Vec<String> = if len == 0 || len > MAX_WORD_LEN {
            Vec::new()
        } else {
            answers
                .iter()
                .filter(|answer| {
                    answer.len() == len
                        && validate_word(answer).is_ok()
                        && answer.bytes().all(|byte| byte.is_ascii_lowercase())
                })
                .cloned()
                .collect()
        };

        let mut seen = HashSet::new();
        let valid_guesses: Vec<String> = guesses
            .iter()
            .filter(|guess| {
                guess.len() == len
                    && validate_word(guess).is_ok()
                    && guess.bytes().all(|byte| byte.is_ascii_lowercase())
            })
            .filter(|guess| seen.insert((*guess).clone()))
            .cloned()
            .collect();

        Self {
            answers: valid_answers,
            guesses: if limit == 0 {
                Vec::new()
            } else {
                valid_guesses
            },
            next_guess: 0,
            limit,
            best: Vec::new(),
        }
    }

    pub fn total_guesses(&self) -> usize {
        self.guesses.len()
    }

    pub fn processed_guesses(&self) -> usize {
        self.next_guess
    }

    pub fn is_done(&self) -> bool {
        self.next_guess >= self.guesses.len()
    }

    /// Advance the job, aiming to inspect at most `pair_budget` guess/answer pairs.
    /// At least one guess is processed per call.
    pub fn step(&mut self, pair_budget: usize) {
        if self.is_done() || self.answers.is_empty() {
            self.next_guess = self.guesses.len();
            return;
        }
        let per_guess = self.answers.len().max(1);
        let guesses_this_step = (pair_budget.max(1) / per_guess).max(1);
        let end = self
            .guesses
            .len()
            .min(self.next_guess.saturating_add(guesses_this_step));

        while self.next_guess < end {
            let index = self.next_guess;
            if let Some(score) = score_validated(&self.guesses[index], &self.answers) {
                self.best.push(score);
                self.best.sort_by(compare_scores);
                self.best.truncate(self.limit);
            }
            self.next_guess += 1;
        }
    }

    pub fn results(&self) -> &[GuessScore] {
        &self.best
    }

    pub fn finish(mut self) -> Vec<GuessScore> {
        while !self.is_done() {
            let batch = self.answers.len().max(1);
            self.step(batch);
        }
        self.best
    }
}
