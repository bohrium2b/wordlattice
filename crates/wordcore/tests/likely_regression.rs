//! Regression benchmarks for the likely-answer solver.
//!
//! Performance is measured in guesses per answer. The reference is a SALET
//! tree built with jonathanolson/wordle-solver's tree builder on the full
//! likely-answer list, so it covers the same 2,986 words that wordcore uses.
//! For every likely answer, wordcore must solve that word in no more guesses
//! than the reference needs for the same word. Any word where wordcore needs
//! more guesses is listed as a flag.
//! The reference tree averages 3.4779 guesses over all 2,986 likely answers
//! and has a worst case of 6.
//!
//! The greedy playthrough uses the default ranker and checks a 5-guess bound.
//! The reference playthrough uses SALET as the starter and `Lookahead`
//! ranking, then compares every likely word with the reference count.
//!
//! Run the full playthroughs explicitly:
//! `cargo test -p wordcore --release --test likely_regression -- --ignored --nocapture`

use std::collections::{HashMap, HashSet};

use wordcore::dictionary::official_guesses;
use wordcore::frequency::{likely_words, prior};
use wordcore::solver::{rank_guesses, rank_guesses_with, RankingMode};
use wordcore::wordle::score;

/// Average guesses of the rebuilt reference SALET tree on the likely answers.
const REFERENCE_LIKELY_AVERAGE: f64 = 3.4779;
/// Hard Wordle limit and worst case of the reference tree.
const MAX_GUESSES: usize = 6;
/// Worst case accepted for the default greedy playthrough.
const GREEDY_MAX_GUESSES: usize = 5;
/// Likely list size at the time this regression set was written.
const LIKELY_WORD_COUNT: usize = 2_986;

const REFERENCE_TARGETS: &str = include_str!("fixtures/wordle_solver_targets.txt");

fn reference_targets() -> Vec<(String, usize)> {
    REFERENCE_TARGETS
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut fields = line.split_whitespace();
            let word = fields.next().expect("word in fixture").to_owned();
            let guesses = fields
                .next()
                .expect("guess count in fixture")
                .parse::<usize>()
                .expect("integer guess count");
            (word, guesses)
        })
        .collect()
}

/// Guess counts for every target, using the wordcore ranker with `memo`
/// caching the recommendation for each remaining candidate set.
fn play_targets(
    targets: &[String],
    guess_pool: &[String],
    first_guess: &str,
    mode: RankingMode,
    memo: &mut HashMap<Vec<usize>, String>,
) -> Vec<usize> {
    let mut results = Vec::with_capacity(targets.len());
    let target_keys: Vec<&str> = targets.iter().map(String::as_str).collect();
    let mut guessed: Vec<(usize, String)> = Vec::new();

    for (target_index, target) in targets.iter().enumerate() {
        let mut candidates: Vec<usize> = (0..targets.len()).collect();
        let mut guess = first_guess.to_owned();
        let mut played = 0usize;

        loop {
            played += 1;
            if &guess == target {
                break;
            }
            let pattern = score(&guess, target).expect("score a valid word");
            candidates.retain(|&index| {
                score(&guess, target_keys[index]).expect("score a valid word") == pattern
            });
            if candidates.len() == 1 {
                played += 1;
                break;
            }
            if candidates.len() == 2 {
                // Two candidates: play one of them. The pair costs the same
                // average either way; prefer the more common word.
                let first = target_keys[candidates[0]];
                let second = target_keys[candidates[1]];
                let pick = if prior(first) >= prior(second) {
                    first
                } else {
                    second
                };
                played += if pick == target { 1 } else { 2 };
                break;
            }
            assert!(
                played < 10,
                "solver did not finish {target} within 10 guesses: {guessed:?}"
            );
            guess = if let Some(cached) = memo.get(&candidates) {
                cached.clone()
            } else {
                let words: Vec<String> = candidates
                    .iter()
                    .map(|&index| target_keys[index].to_owned())
                    .collect();
                let next = rank_guesses_with(&words, guess_pool, 1, mode)
                    .into_iter()
                    .next()
                    .map(|score| score.guess)
                    .unwrap_or_else(|| words[0].clone());
                memo.insert(candidates.clone(), next.clone());
                next
            };
            guessed.push((target_index, guess.clone()));
        }
        results.push(played);
    }
    results
}

fn summary(results: &[usize]) -> (f64, usize) {
    let total: usize = results.iter().sum();
    let max = results.iter().copied().max().unwrap_or(0);
    (total as f64 / results.len() as f64, max)
}

fn flags<'a>(words: &'a [String], results: &[usize], limit: usize) -> Vec<(&'a str, usize)> {
    words
        .iter()
        .zip(results.iter())
        .filter_map(|(word, &guesses)| (guesses > limit).then_some((word.as_str(), guesses)))
        .collect()
}

#[test]
fn likely_regression_lists_are_stable() {
    let guesses = official_guesses();
    let likely = likely_words(guesses);
    let targets = reference_targets();
    let likely_set: HashSet<&str> = likely.iter().map(String::as_str).collect();
    let reference_set: HashSet<&str> = targets.iter().map(|(word, _)| word.as_str()).collect();

    assert_eq!(likely.len(), LIKELY_WORD_COUNT);
    assert_eq!(
        reference_set, likely_set,
        "reference fixture must cover exactly the likely answers"
    );
    assert!(likely.iter().all(|word| guesses.contains(word)));
    assert!(targets
        .iter()
        .all(|(_, guesses)| *guesses >= 1 && *guesses <= MAX_GUESSES));
}

#[test]
#[ignore = "full 2,986-word likely-answer playthrough; run explicitly with --ignored --release"]
fn likely_solver_covers_every_likely_answer() {
    let guesses = official_guesses();
    let likely = likely_words(guesses);
    let mut memo = HashMap::new();
    let root = rank_guesses(&likely, guesses, 1)
        .into_iter()
        .next()
        .expect("ranking picks an opening guess")
        .guess;
    let results = play_targets(&likely, guesses, &root, RankingMode::Greedy, &mut memo);
    let (average, max) = summary(&results);
    let flagged = flags(&likely, &results, GREEDY_MAX_GUESSES);

    println!(
        "wordcore greedy on likely answers: answers={} root={root} average={average:.4} max={max}",
        results.len()
    );
    println!(
        "flagged over greedy standard ({GREEDY_MAX_GUESSES} guesses): {} {flagged:?}",
        flagged.len()
    );
    assert_eq!(results.len(), LIKELY_WORD_COUNT);
    assert!(
        flagged.is_empty(),
        "flagged likely answers over the {GREEDY_MAX_GUESSES}-guess standard: {flagged:?}"
    );
}

#[test]
#[ignore = "full 2,986-word reference-set playthrough; run explicitly with --ignored --release"]
fn likely_solver_matches_or_beats_wordle_solver_reference() {
    let guesses = official_guesses();
    let reference_pairs = reference_targets();
    let targets: Vec<String> = reference_pairs
        .iter()
        .map(|(word, _)| word.clone())
        .collect();
    let mut memo = HashMap::new();
    // The rebuilt reference tree starts with SALET and covers the full likely
    // list. Compare wordcore under the same answer universe and starter.
    let results = play_targets(
        &targets,
        guesses,
        "salet",
        RankingMode::Lookahead,
        &mut memo,
    );
    let (average, max) = summary(&results);
    // Compare each likely answer against the reference tree's guess count
    // for that exact word. A word is flagged when wordcore needs more guesses
    // than the reference needs for the same word.
    let per_word_flags: Vec<(&str, usize, usize)> = targets
        .iter()
        .zip(results.iter())
        .zip(reference_pairs.iter())
        .filter_map(|((word, &played), (_, reference))| {
            (played > *reference).then_some((word.as_str(), played, *reference))
        })
        .collect();

    println!(
        "wordcore lookahead on full likely reference set: words={} average={average:.4} max={max} (reference average {REFERENCE_LIKELY_AVERAGE:.4}, reference max {MAX_GUESSES})",
        results.len()
    );
    println!(
        "flagged over reference per-word guess count: {} {per_word_flags:?}",
        per_word_flags.len()
    );
    assert_eq!(results.len(), LIKELY_WORD_COUNT);
    assert!(max <= MAX_GUESSES, "worst case {max} exceeds {MAX_GUESSES}");
    assert!(
        per_word_flags.is_empty(),
        "wordcore needs more guesses than the reference for {} likely words: {per_word_flags:?}",
        per_word_flags.len()
    );
    assert!(
        average <= REFERENCE_LIKELY_AVERAGE,
        "wordcore average {average:.4} is worse than reference {REFERENCE_LIKELY_AVERAGE:.4}"
    );
}
