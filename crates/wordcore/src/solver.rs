//! Candidate filtering and incremental information-theoretic guess ranking.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::constraints::Constraints;
use crate::ranking;
use crate::wordle::{validate_word, Pattern, MAX_WORD_LEN};

/// Number of top greedy guesses evaluated by [`RankingMode::Lookahead`].
pub const LOOKAHEAD_WINDOW: usize = ranking::LOOKAHEAD_WINDOW;

/// Guess-ranking strategy.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum RankingMode {
    /// Fast one-ply entropy ranking with candidate-answer tie-breaking.
    #[default]
    Greedy,
    /// Two-step expected-guess lookahead over the top greedy guesses.
    Lookahead,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuessScore {
    pub guess: String,
    pub entropy_bits: f64,
    /// Estimated total guesses from the current state if this guess is played.
    pub expected_guesses: f64,
    pub expected_remaining: f64,
    pub worst_case: usize,
    /// Non-empty feedback groups, ordered by pattern code.
    pub buckets: Vec<(Pattern, usize)>,
}

fn pattern_is_solved(pattern: Pattern) -> bool {
    pattern.code() == 3u32.pow(pattern.len() as u32) - 1
}

/// Estimated future guesses after feedback leaves `count` possible answers.
///
/// A solved green pattern needs zero more guesses. Other groups use the
/// entropy-to-expected-guesses regression. Lower values are better.
pub fn expected_guesses_after_group(pattern: Pattern, count: usize) -> f64 {
    if count == 0 || pattern_is_solved(pattern) {
        return 0.0;
    }
    crate::ranking::expected_after_entropy((count as f64).log2())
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
    let summary = ranking::greedy_summary(guess, answers);
    let buckets: Vec<(Pattern, usize)> = summary
        .buckets
        .into_iter()
        .map(|(code, count)| (Pattern::from_code(code, len), count))
        .collect();
    let total = answers.len() as f64;
    let future_guesses: f64 = buckets
        .iter()
        .map(|(pattern, count)| {
            if pattern_is_solved(*pattern) {
                0.0
            } else {
                (*count as f64 / total)
                    * crate::ranking::expected_after_entropy((*count as f64).log2())
            }
        })
        .sum();
    Some(GuessScore {
        guess: guess.to_owned(),
        entropy_bits: summary.entropy_bits,
        expected_guesses: 1.0 + future_guesses,
        expected_remaining: summary.expected_remaining,
        worst_case: summary.worst_case,
        buckets,
    })
}

/// Score one guess with per-answer weights (likely-answer mode).
///
/// `weights` must align with `answers` and sum to a positive value. The score
/// uses weighted entropy, and expected guesses reward a guess that is itself a
/// likely answer: `p(guess) + (1 - p(guess)) * (1 + expected_after(gain))`.
pub fn score_guess_weighted(
    guess: &str,
    answers: &[String],
    weights: &[f64],
) -> Option<GuessScore> {
    let first = answers.first()?;
    let len = first.len();
    if weights.len() != answers.len()
        || guess.len() != len
        || validate_word(guess).is_err()
        || answers.iter().any(|answer| {
            answer.len() != len || !answer.bytes().all(|byte| byte.is_ascii_lowercase())
        })
    {
        return None;
    }
    weighted_score_validated(guess, answers, weights)
}

fn weighted_score_validated(
    guess: &str,
    answers: &[String],
    weights: &[f64],
) -> Option<GuessScore> {
    let len = answers.first()?.len();
    let summary = ranking::weighted_summary(guess, answers, weights)?;
    let green_code = 3u32.pow(len as u32) - 1;
    let expected_guesses = 1.0
        + summary
            .buckets
            .iter()
            .zip(summary.bucket_probabilities.iter())
            .map(|(&(code, count), &probability)| {
                if code == green_code {
                    0.0
                } else {
                    probability * ranking::expected_after_entropy((count as f64).log2())
                }
            })
            .sum::<f64>();
    let buckets: Vec<(Pattern, usize)> = summary
        .buckets
        .into_iter()
        .map(|(code, count)| (Pattern::from_code(code, len), count))
        .collect();
    Some(GuessScore {
        guess: guess.to_owned(),
        entropy_bits: summary.entropy_bits,
        expected_guesses,
        expected_remaining: summary.expected_remaining,
        worst_case: summary.worst_case,
        buckets,
    })
}

/// What a ranked guess does, in the spirit of WordleBot and wordle-analyzer.
///
/// wordle-analyzer focuses on likely answers first, plays an answer when it is
/// close to the best probe, and always plays one of the last two candidates.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GuessStrategy {
    /// Only one answer is left, so play it.
    PlayOnlyAnswer,
    /// Two answers are left, so play one of them instead of a probe.
    PlayPair,
    /// The guess is a likely remaining answer.
    PlayLikelyAnswer,
    /// The guess is a remaining answer, but not a likely one.
    PlayPossibleAnswer,
    /// The guess is not a remaining answer; it only splits the candidates.
    Probe,
}

impl GuessStrategy {
    /// Short label for a chip in the UI.
    pub fn label(self) -> &'static str {
        match self {
            Self::PlayOnlyAnswer => "Only answer",
            Self::PlayPair => "50/50 play",
            Self::PlayLikelyAnswer => "Likely answer",
            Self::PlayPossibleAnswer => "Possible answer",
            Self::Probe => "Probe",
        }
    }

    /// One-sentence reason for the label.
    pub fn description(self) -> &'static str {
        match self {
            Self::PlayOnlyAnswer => "One word fits every clue. Play it to solve.",
            Self::PlayPair => "Two words fit. Play one of them; a probe cannot do better.",
            Self::PlayLikelyAnswer => "A likely answer that also splits the remaining words well.",
            Self::PlayPossibleAnswer => {
                "Still possible, but rare. It separates the remaining words."
            }
            Self::Probe => "Not a remaining answer. It splits the remaining words only.",
        }
    }
}

/// Classify what `guess` does for `answers`, given the likely subset.
///
/// `likely_answers` must be a subset of `answers`. When it is empty, every
/// remaining answer counts as possible, not likely.
pub fn classify_guess_strategy(
    guess: &str,
    answers: &[String],
    likely_answers: &[String],
) -> GuessStrategy {
    match answers.len() {
        0 => GuessStrategy::Probe,
        1 => GuessStrategy::PlayOnlyAnswer,
        2 => GuessStrategy::PlayPair,
        _ => {
            if likely_answers.iter().any(|word| word == guess) {
                GuessStrategy::PlayLikelyAnswer
            } else if answers.iter().any(|word| word == guess) {
                GuessStrategy::PlayPossibleAnswer
            } else {
                GuessStrategy::Probe
            }
        }
    }
}

fn compare_scores_weighted(left: &GuessScore, right: &GuessScore) -> Ordering {
    left.expected_guesses
        .total_cmp(&right.expected_guesses)
        .then_with(|| right.entropy_bits.total_cmp(&left.entropy_bits))
        .then_with(|| left.worst_case.cmp(&right.worst_case))
        .then_with(|| left.expected_remaining.total_cmp(&right.expected_remaining))
        .then_with(|| left.guess.cmp(&right.guess))
}

fn compare_scores(left: &GuessScore, right: &GuessScore, answers: &HashSet<String>) -> Ordering {
    right
        .entropy_bits
        .total_cmp(&left.entropy_bits)
        .then_with(|| left.worst_case.cmp(&right.worst_case))
        .then_with(|| left.expected_remaining.total_cmp(&right.expected_remaining))
        // When a probe and a possible answer give the same information, prefer the
        // answer: it can finish the puzzle now instead of spending a guess on a probe.
        .then_with(|| {
            answers
                .contains(&right.guess)
                .cmp(&answers.contains(&left.guess))
        })
        .then_with(|| left.guess.cmp(&right.guess))
}

/// Rank every compatible guess in one call with greedy ranking. For UI use, prefer [`RankingJob`].
pub fn rank_guesses(answers: &[String], guesses: &[String], limit: usize) -> Vec<GuessScore> {
    let job = RankingJob::new(answers, guesses, limit);
    job.finish()
}

/// Rank guesses with corpus-frequency priors (likely-answer mode).
///
/// Each candidate answer gets a prior from [`crate::frequency::prior`]. A guess
/// that is itself a likely answer ranks higher when its information is similar
/// to an unlikely probe, so a common word wins as the terminal guess.
pub fn rank_guesses_likely(
    answers: &[String],
    guesses: &[String],
    limit: usize,
) -> Vec<GuessScore> {
    let job = RankingJob::new_likely(answers, guesses, limit);
    job.finish()
}

/// Rank guesses with the selected strategy.
///
/// `RankingMode::Lookahead` first keeps the top [`LOOKAHEAD_WINDOW`] greedy
/// guesses, then reorders them by a two-step expected-guess cost. Each feedback
/// bucket estimates the next guess by trying every candidate follow-up and
/// scoring its real feedback buckets. It is slower than greedy ranking but
/// plays closer to the leaderboard tree-search solvers.
pub fn rank_guesses_with(
    answers: &[String],
    guesses: &[String],
    limit: usize,
    mode: RankingMode,
) -> Vec<GuessScore> {
    match mode {
        RankingMode::Greedy => rank_guesses(answers, guesses, limit),
        RankingMode::Lookahead => rank_guesses_lookahead(answers, guesses, limit),
    }
}

fn rank_guesses_lookahead(answers: &[String], guesses: &[String], limit: usize) -> Vec<GuessScore> {
    if limit == 0 {
        return Vec::new();
    }
    let valid_answers = valid_answers(answers);
    if valid_answers.is_empty() {
        return Vec::new();
    }
    let window = LOOKAHEAD_WINDOW.max(limit);
    let prefetched = RankingJob::new(answers, guesses, window).finish();
    if prefetched.is_empty() {
        return prefetched;
    }
    let mut ordered = order_scores_by_lookahead(answers, prefetched);
    ordered.truncate(limit);
    ordered
}

/// Reorder greedy [`GuessScore`] results by deeper lookahead cost.
///
/// The UI uses this to refine its top greedy candidates after incremental
/// ranking finishes.
pub fn order_scores_by_lookahead(answers: &[String], scores: Vec<GuessScore>) -> Vec<GuessScore> {
    if scores.is_empty() {
        return Vec::new();
    }
    let valid_answers = valid_answers(answers);
    if valid_answers.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(f64, usize, GuessScore)> = scores
        .into_iter()
        .enumerate()
        .map(|(order, score)| {
            let cost = ranking::lookahead_cost(&score.guess, &valid_answers);
            (cost, order, score)
        })
        .collect();
    scored.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    scored.into_iter().map(|(_, _, score)| score).collect()
}

fn valid_answers(answers: &[String]) -> Vec<String> {
    let len = answers.first().map(String::len).unwrap_or(0);
    if len == 0 || len > MAX_WORD_LEN {
        return Vec::new();
    }
    answers
        .iter()
        .filter(|answer| {
            answer.len() == len
                && validate_word(answer).is_ok()
                && answer.bytes().all(|byte| byte.is_ascii_lowercase())
        })
        .cloned()
        .collect()
}

/// A cancellable ranking computation that can be advanced a bounded number of pairs at a time.
#[derive(Clone, Debug)]
pub struct RankingJob {
    answers: Vec<String>,
    answer_set: HashSet<String>,
    guesses: Vec<String>,
    next_guess: usize,
    limit: usize,
    best: Vec<GuessScore>,
    /// Per-answer priors for likely-answer mode; `None` means uniform greedy ranking.
    weights: Option<Vec<f64>>,
}

impl RankingJob {
    pub fn new(answers: &[String], guesses: &[String], limit: usize) -> Self {
        Self::build(answers, guesses, limit, false)
    }

    /// Create a ranking job weighted by corpus-frequency priors.
    pub fn new_likely(answers: &[String], guesses: &[String], limit: usize) -> Self {
        Self::build(answers, guesses, limit, true)
    }

    fn build(answers: &[String], guesses: &[String], limit: usize, likely: bool) -> Self {
        let valid_answers = valid_answers(answers);
        let len = valid_answers.first().map(String::len).unwrap_or(0);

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

        let answer_set = valid_answers.iter().cloned().collect();
        let weights = if likely {
            Some(
                valid_answers
                    .iter()
                    .map(|answer| crate::frequency::prior(answer))
                    .collect(),
            )
        } else {
            None
        };

        Self {
            answers: valid_answers,
            answer_set,
            guesses: if limit == 0 {
                Vec::new()
            } else {
                valid_guesses
            },
            next_guess: 0,
            limit,
            best: Vec::new(),
            weights,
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
            let score = match &self.weights {
                Some(weights) => {
                    weighted_score_validated(&self.guesses[index], &self.answers, weights)
                }
                None => score_validated(&self.guesses[index], &self.answers),
            };
            if let Some(score) = score {
                self.best.push(score);
                match &self.weights {
                    Some(_) => self.best.sort_by(compare_scores_weighted),
                    None => {
                        let answer_set = &self.answer_set;
                        self.best
                            .sort_by(|left, right| compare_scores(left, right, answer_set));
                    }
                }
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
