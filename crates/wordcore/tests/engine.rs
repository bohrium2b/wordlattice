use std::collections::HashMap;

use wordcore::{
    book::{
        cached_guess, cached_recommendations, score_played_guess, starter_ranking,
        starter_rankings, starters, BookUniverse,
    },
    clues::{parse_masks, LetterClue, Presence},
    constraints::{Constraints, GuessFeedback},
    dictionary::{official_answers, official_guesses, parse_words},
    solver::{
        expected_guesses_after_group, filter_words, order_scores_by_lookahead, rank_guesses,
        rank_guesses_with, score_guess, RankingJob, RankingMode,
    },
    wordle::{score, Cell, Pattern},
};

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn mask_records_allowed_cells_and_requires_the_letter() {
    let clue = LetterClue::from_mask("O_OOO").unwrap();

    assert_eq!(clue.letter, b'o');
    assert_eq!(clue.allowed, 0b1_1101);
    assert_eq!(clue.presence, Presence::Required);
    assert_eq!(clue.mask_string(5), "O_OOO");
}

#[test]
fn mask_parser_ignores_blank_rows_normalizes_case_and_rejects_bad_input() {
    let clues = parse_masks("\n  _R___  \n_____\nO_OOO\nm__mm\nV_V_V\n").unwrap();
    let letters: Vec<char> = clues.iter().map(|clue| char::from(clue.letter)).collect();
    assert_eq!(letters, vec!['r', 'o', 'm', 'v']);

    let mixed = parse_masks("AB___").unwrap_err().to_string();
    assert!(mixed.contains("one letter"), "{mixed}");

    let duplicate = parse_masks("R____\n_R___").unwrap_err().to_string();
    assert!(duplicate.contains("more than once"), "{duplicate}");

    let ragged = parse_masks("R____\nO_OO").unwrap_err().to_string();
    assert!(ragged.contains("length"), "{ragged}");

    let bad_character = parse_masks("R__!__").unwrap_err().to_string();
    assert!(bad_character.contains("not a letter"), "{bad_character}");
}

#[test]
fn vroom_clues_leave_exactly_vroom_in_the_official_guess_list() {
    let clues = parse_masks("_R___\nO_OOO\nM__MM\nV_V_V").unwrap();
    let constraints = Constraints::build(5, &clues, &[]);

    assert!(
        constraints.issues().is_empty(),
        "{:?}",
        constraints.issues()
    );
    assert_eq!(
        filter_words(official_guesses(), &constraints),
        vec!["vroom"]
    );
}

#[test]
fn exactly_once_rejects_vrooms_second_o() {
    let mut clues = parse_masks("_R___\nO_OOO\nM__MM\nV_V_V").unwrap();
    let o = clues.iter_mut().find(|clue| clue.letter == b'o').unwrap();
    o.presence = Presence::ExactlyOnce;

    let constraints = Constraints::build(5, &clues, &[]);

    assert!(filter_words(official_guesses(), &constraints).is_empty());
}

#[test]
fn optional_and_absent_clues_control_required_presence() {
    let required_e = LetterClue {
        letter: b'e',
        allowed: 0b1_1111,
        presence: Presence::Required,
    };
    let optional_e = LetterClue {
        presence: Presence::Optional,
        ..required_e.clone()
    };
    let absent_e = LetterClue {
        presence: Presence::Absent,
        ..required_e.clone()
    };
    let words = strings(&["apple", "brick", "crane"]);

    let required = Constraints::build(5, &[required_e], &[]);
    assert_eq!(filter_words(&words, &required), vec!["apple", "crane"]);

    let optional = Constraints::build(5, &[optional_e], &[]);
    assert_eq!(filter_words(&words, &optional), words);

    let absent = Constraints::build(5, &[absent_e], &[]);
    assert_eq!(filter_words(&words, &absent), vec!["brick"]);
}

#[test]
fn wordle_scoring_handles_duplicate_letters() {
    let cases = [
        ("crane", "crane", "GGGGG"),
        ("crane", "slate", "XXGXG"),
        ("eerie", "theme", "YXXXG"),
        ("geese", "these", "XXGGG"),
        ("abbey", "babes", "YYGGX"),
        ("array", "radar", "YYYGX"),
        ("sissy", "sassy", "GXGGG"),
        ("kayak", "civic", "XXXXX"),
    ];

    for (guess, answer, expected) in cases {
        let pattern = score(guess, answer).unwrap();
        assert_eq!(pattern.to_string(), expected, "{guess} against {answer}");
    }
}

#[test]
fn patterns_expose_cells_and_reject_bad_input() {
    let pattern = Pattern::from_symbols("GYX").unwrap();
    assert_eq!(pattern.len(), 3);
    assert_eq!(pattern.get(0), Cell::Green);
    assert_eq!(pattern.get(1), Cell::Yellow);
    assert_eq!(pattern.get(2), Cell::Gray);
    assert_eq!(pattern.to_string(), "GYX");

    assert!(Pattern::from_symbols("GZ").is_err());
    assert!(Pattern::from_symbols("ABC").is_err());
    assert!(score("crane", "crates").is_err());
    assert!(score("cr4ne", "crane").is_err());
    assert!(score("CRANE", "crane").is_err());
}

#[test]
fn feedback_constraints_accept_exactly_the_words_with_the_same_pattern() {
    for guess in ["eerie", "geese", "abbey", "array"] {
        for answer in official_answers() {
            let pattern = score(guess, answer).unwrap();
            let feedback = GuessFeedback::new(guess, pattern);
            let constraints = Constraints::build(5, &[], &[feedback]);
            assert!(
                constraints.issues().is_empty(),
                "{guess} / {answer}: {:?}",
                constraints.issues()
            );
            assert!(
                constraints.matches(answer),
                "{guess} / {answer} should satisfy its own feedback"
            );

            for candidate in official_answers() {
                if constraints.matches(candidate) {
                    assert_eq!(
                        score(guess, candidate).unwrap(),
                        pattern,
                        "{guess} / {answer}: accepted {candidate}, which scores differently"
                    );
                }
            }
        }
    }
}

#[test]
fn letter_clues_and_guess_feedback_are_combined() {
    let clues = parse_masks("_R___\nO_OOO\nM__MM\nV_V_V").unwrap();
    let feedback = GuessFeedback::from_symbols("vroom", "GGGGG").unwrap();
    let constraints = Constraints::build(5, &clues, &[feedback]);

    assert!(constraints.issues().is_empty());
    assert_eq!(
        filter_words(official_guesses(), &constraints),
        vec!["vroom"]
    );
}

#[test]
fn contradictory_guesses_report_conflicts_and_leave_no_candidates() {
    let first = GuessFeedback::from_symbols("crane", "GGGGG").unwrap();
    let second = GuessFeedback::from_symbols("slate", "GGGGG").unwrap();
    let constraints = Constraints::build(5, &[], &[first, second]);

    assert!(!constraints.issues().is_empty());
    assert!(!constraints.matches("crane"));
    assert!(filter_words(official_guesses(), &constraints).is_empty());
}

#[test]
fn impossible_letter_rules_report_their_letter() {
    let clue = LetterClue {
        letter: b'r',
        allowed: 0,
        presence: Presence::Required,
    };
    let constraints = Constraints::build(5, &[clue], &[]);

    let issues = constraints.issues().join("\n");
    assert!(issues.contains('R'), "{issues}");
    assert!(filter_words(official_guesses(), &constraints).is_empty());
}

#[test]
fn custom_word_lists_are_normalized_deduplicated_and_annotated() {
    let parsed = parse_words(
        "# comment\nApple\napple\nbrick!\n\ncrane\nfour\n  VROOM  \n",
        Some(5),
    );

    assert_eq!(parsed.words, vec!["apple", "crane", "vroom"]);
    assert_eq!(parsed.rejected, vec!["brick!", "four"]);
}

#[test]
fn official_word_lists_are_clean_and_related() {
    let guesses = official_guesses();
    let answers = official_answers();

    assert_eq!(guesses.len(), 14_855);
    assert_eq!(answers.len(), 2_015);
    assert!(guesses.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(answers.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(guesses
        .iter()
        .all(|word| word.len() == 5 && word.bytes().all(|b| b.is_ascii_lowercase())));
    assert!(answers
        .iter()
        .all(|word| word.len() == 5 && word.bytes().all(|b| b.is_ascii_lowercase())));
    assert!(answers.iter().all(|word| guesses.contains(word)));
    assert!(guesses.contains(&"vroom".to_owned()));
    assert!(answers.contains(&"vroom".to_owned()));
}

#[test]
fn guess_scores_partition_every_answer_once() {
    let answers = strings(&["abbey", "babes", "cages", "array", "kayak"]);
    let score = score_guess("array", &answers).unwrap();

    assert_eq!(
        score.buckets.iter().map(|(_, count)| count).sum::<usize>(),
        answers.len()
    );
    assert!(score.buckets.iter().all(|(_, count)| *count > 0));
    assert!(score.entropy_bits >= 0.0);
    assert!(score.entropy_bits <= (answers.len() as f64).log2() + 1e-12);
    assert!(score.worst_case >= 1 && score.worst_case <= answers.len());
    assert!(score.expected_remaining >= 1.0);
    assert!(score.expected_remaining <= answers.len() as f64);
}

#[test]
fn ranking_prefers_a_candidate_answer_when_information_is_equal() {
    let answers = strings(&["crane", "slate"]);
    let guesses = strings(&["blast", "crane"]);

    // Both guesses split the two answers into two singleton buckets, so entropy,
    // worst case, and expected remaining words are identical. "blast" sorts first,
    // but "crane" is a still-possible answer and must rank above it.
    let ranked = rank_guesses(&answers, &guesses, 2);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].guess, "crane");
    assert_eq!(ranked[0].entropy_bits, 1.0);
    assert_eq!(ranked[1].guess, "blast");
    assert_eq!(ranked[0].entropy_bits, ranked[1].entropy_bits);
}

#[test]
fn ranking_prefers_the_guess_that_separates_all_answers() {
    let answers = strings(&["crane", "slate", "crate", "trace"]);
    let guesses = strings(&["crane", "slate", "trace", "adieu"]);
    let ranked = rank_guesses(&answers, &guesses, 4);

    assert_eq!(ranked.len(), 4);
    assert_eq!(ranked[0].worst_case, 1);
    assert_eq!(ranked[0].buckets.len(), 4);
    assert!((ranked[0].expected_remaining - 1.0).abs() < 1e-12);
    assert!((ranked[0].entropy_bits - 2.0).abs() < 1e-12);
    assert!(ranked
        .windows(2)
        .all(|pair| pair[0].entropy_bits >= pair[1].entropy_bits));
}

#[test]
fn already_known_guesses_still_partition_answers() {
    let answers = strings(&["crane", "slate"]);
    let score = score_guess("crane", &answers).unwrap();

    assert_eq!(score.buckets.len(), 2);
    assert_eq!(score.worst_case, 1);
    assert!((score.entropy_bits - 1.0).abs() < 1e-12);

    let single = score_guess("crane", &strings(&["crane"])).unwrap();
    assert_eq!(single.buckets.len(), 1);
    assert_eq!(single.entropy_bits, 0.0);
    assert_eq!(single.expected_remaining, 1.0);
}

#[test]
fn ranking_job_is_incremental_deduplicates_and_matches_one_shot_ranking() {
    let answers = official_answers()[..80].to_vec();
    let mut guesses = official_guesses()[..200].to_vec();
    guesses.push(guesses[0].clone());
    guesses.push("toolong".to_owned());

    let one_shot = rank_guesses(&answers, &guesses, 7);
    let mut job = RankingJob::new(&answers, &guesses, 7);
    assert_eq!(job.total_guesses(), 200);

    while !job.is_done() {
        let before = job.processed_guesses();
        job.step(200);
        assert!(job.processed_guesses() > before);
    }

    assert_eq!(job.processed_guesses(), job.total_guesses());
    assert_eq!(job.results(), one_shot.as_slice());
    assert_eq!(job.finish(), one_shot);
}

#[test]
fn ranking_job_handles_empty_inputs() {
    let empty_answers: Vec<String> = Vec::new();
    let words = strings(&["crane"]);
    assert!(rank_guesses(&empty_answers, &words, 5).is_empty());
    assert!(rank_guesses(&words, &empty_answers, 5).is_empty());

    let job = RankingJob::new(&empty_answers, &words, 5);
    assert!(job.is_done());
    assert_eq!(job.total_guesses(), 0);
    assert!(job.finish().is_empty());
}

#[test]
fn lookahead_ordering_matches_full_lookahead_ranking() {
    let answers = strings(&["crane", "slate", "stare", "trace", "crate", "salet"]);
    let guesses = official_guesses();
    let greedy = RankingJob::new(&answers, guesses, 25).finish();
    let ordered = order_scores_by_lookahead(&answers, greedy.clone());
    let full = rank_guesses_with(&answers, guesses, 5, RankingMode::Lookahead);
    assert_eq!(
        ordered
            .iter()
            .take(5)
            .map(|score| &score.guess)
            .collect::<Vec<_>>(),
        full.iter().map(|score| &score.guess).collect::<Vec<_>>()
    );
}

#[test]
fn lookahead_ranking_matches_greedy_with_default_and_respects_limit() {
    let answers = official_answers()[..60].to_vec();
    let guesses = official_guesses()[..160].to_vec();

    let greedy = rank_guesses_with(&answers, &guesses, 5, RankingMode::Greedy);
    let default_mode = rank_guesses_with(&answers, &guesses, 5, RankingMode::default());
    assert_eq!(greedy, default_mode);
    assert_eq!(greedy, rank_guesses(&answers, &guesses, 5));

    let lookahead = rank_guesses_with(&answers, &guesses, 5, RankingMode::Lookahead);
    assert_eq!(lookahead.len(), 5);
    assert!(lookahead.iter().all(|score| guesses.contains(&score.guess)));
    assert!(rank_guesses_with(&answers, &guesses, 0, RankingMode::Lookahead).is_empty());
}

#[test]
fn opening_book_lists_expected_starters_and_rejects_wrong_paths() {
    assert_eq!(
        starters(BookUniverse::Answers),
        vec![
            "adieu", "audio", "crane", "crate", "raise", "salet", "slate", "stare", "trace",
            "train", "trope"
        ]
    );
    assert_eq!(
        starters(BookUniverse::Accepted),
        vec![
            "adieu", "audio", "crane", "crate", "raise", "salet", "slate", "stare", "trace",
            "train", "trope"
        ]
    );

    for universe in [BookUniverse::Answers, BookUniverse::Accepted] {
        for starter in starters(universe) {
            assert_eq!(cached_guess(universe, starter, &[]), Some(starter));
        }
    }

    assert_eq!(cached_guess(BookUniverse::Answers, "zzzzz", &[]), None);
    let pattern = score("soare", "crane").unwrap();
    assert_eq!(
        cached_guess(BookUniverse::Answers, "salet", &[("soare", pattern)]),
        None
    );
}

#[test]
fn opening_book_answers_trees_solve_every_official_answer() {
    let answers = official_answers();
    for starter in starters(BookUniverse::Answers) {
        for answer in answers {
            let mut history: Vec<(&str, Pattern)> = Vec::new();
            let mut solved = false;
            for _ in 0..8 {
                let Some(guess) = cached_guess(BookUniverse::Answers, starter, &history) else {
                    break;
                };
                if guess == answer {
                    solved = true;
                    break;
                }
                let pattern = score(guess, answer).unwrap();
                history.push((guess, pattern));
            }
            assert!(
                solved,
                "cached {starter} tree did not solve {answer}: {history:?}"
            );
        }
    }
}

#[test]
fn opening_book_answers_recommendations_include_a_ranked_second_guess() {
    let answers = official_answers();
    let pattern = answers
        .iter()
        .map(|answer| score("salet", answer).unwrap())
        .find(|pattern| {
            answers
                .iter()
                .filter(|answer| score("salet", answer).unwrap() == *pattern)
                .count()
                > 1
        })
        .expect("salet has a multi-answer feedback bucket");
    let history = [("salet", pattern)];
    let recommendations = cached_recommendations(BookUniverse::Answers, "salet", &history, 2);

    assert_eq!(recommendations.len(), 2);
    assert_ne!(recommendations[0], recommendations[1]);
    assert_eq!(
        cached_guess(BookUniverse::Answers, "salet", &history),
        Some(recommendations[0])
    );
}

#[test]
fn accepted_book_entry_matches_lookahead_ranking() {
    let guesses = official_guesses();
    let answers = official_answers();
    let answer = guesses
        .iter()
        .find(|word| !answers.contains(word))
        .expect("accepted list has words outside the answer list");
    let first = score("salet", answer).unwrap();
    assert_ne!(first.to_string(), "GGGGG");

    let bucket: Vec<String> = guesses
        .iter()
        .filter(|candidate| score("salet", candidate).unwrap() == first)
        .cloned()
        .collect();
    let ranked = rank_guesses_with(&bucket, guesses, 2, RankingMode::Lookahead);
    let history = [("salet", first)];
    let cached = cached_recommendations(BookUniverse::Accepted, "salet", &history, 2);

    assert_eq!(cached.len(), 2);
    assert_eq!(cached[0], ranked[0].guess.as_str());
    assert_eq!(cached[1], ranked[1].guess.as_str());
    assert_eq!(
        cached_guess(BookUniverse::Accepted, "salet", &history),
        Some(ranked[0].guess.as_str())
    );
    assert!(
        cached_recommendations(BookUniverse::Accepted, "salet", &[("wrong", first)], 2).is_empty()
    );
}

#[test]
fn expected_guesses_cover_green_wrong_and_split_patterns() {
    let solved = score_guess("crane", &strings(&["crane"])).unwrap();
    assert_eq!(solved.expected_guesses, 1.0);
    assert_eq!(
        expected_guesses_after_group(
            score_guess("crane", &strings(&["crane"])).unwrap().buckets[0].0,
            1
        ),
        0.0
    );

    let wrong = score_guess("audio", &strings(&["crane"])).unwrap();
    assert!((wrong.expected_guesses - 2.0).abs() < 1e-12);
    assert_eq!(wrong.buckets.len(), 1);
    assert!((expected_guesses_after_group(wrong.buckets[0].0, 1) - 1.0).abs() < 1e-12);

    let split = score_guess("crane", &strings(&["crane", "slate"])).unwrap();
    assert!(split.expected_guesses > 1.0 && split.expected_guesses < 2.0);
}

#[test]
fn accepted_cache_has_two_replies_for_every_starter() {
    let guesses = official_guesses();
    for starter in starters(BookUniverse::Accepted) {
        assert_eq!(
            cached_guess(BookUniverse::Accepted, starter, &[]),
            Some(starter)
        );
        let buckets = score_guess(starter, guesses).unwrap().buckets;
        let pattern = buckets
            .iter()
            .filter(|(pattern, _)| pattern.to_string() != "GGGGG")
            .max_by_key(|(_, count)| *count)
            .map(|(pattern, _)| *pattern)
            .expect("starter has a feedback bucket");
        let history = [(starter, pattern)];
        let recommendations = cached_recommendations(BookUniverse::Accepted, starter, &history, 2);
        assert_eq!(
            recommendations.len(),
            2,
            "{starter} should have two cached replies"
        );
        assert_ne!(recommendations[0], recommendations[1]);
        assert_eq!(
            cached_guess(BookUniverse::Accepted, starter, &history),
            Some(recommendations[0])
        );
    }
}

#[test]
fn wordlebot_luck_rewards_green_and_penalizes_the_largest_group() {
    let answers = official_answers();
    let played = score_guess("crane", answers).unwrap();
    let largest_pattern = played
        .buckets
        .iter()
        .max_by_key(|(_, count)| *count)
        .map(|(pattern, _)| *pattern)
        .unwrap();
    let unlucky = score_played_guess("crane", &[], "crane", largest_pattern).unwrap();
    let lucky =
        score_played_guess("crane", &[], "crane", score("crane", "crane").unwrap()).unwrap();

    assert!(unlucky.luck < 50, "{unlucky:?}");
    assert!(lucky.luck > 50, "{lucky:?}");
    assert!(lucky.luck > unlucky.luck);
    assert_eq!(unlucky.candidates_before, answers.len());
    assert_eq!(lucky.candidates_after, 1);
}

#[test]
fn wordlebot_skill_prefers_cached_recommendation_over_a_weak_guess() {
    let answer = "slate";
    let starter_pattern = score("crane", answer).unwrap();
    let history = [("crane", starter_pattern)];
    let best = cached_guess(BookUniverse::Answers, "crane", &history).unwrap();
    let best_pattern = score(best, answer).unwrap();
    let best_score = score_played_guess("crane", &history, best, best_pattern).unwrap();
    assert_eq!(best_score.skill, 99);
    assert!(best_score.luck <= 99);

    let candidates: Vec<String> = official_answers()
        .iter()
        .filter(|candidate| score("crane", candidate).unwrap() == starter_pattern)
        .cloned()
        .collect();
    let weak_guess = "jazzy";
    let weak_buckets = score_guess(weak_guess, &candidates).unwrap();
    let weak_pattern = weak_buckets
        .buckets
        .iter()
        .max_by_key(|(_, count)| *count)
        .map(|(pattern, _)| *pattern)
        .unwrap();
    let weak_score = score_played_guess("crane", &history, weak_guess, weak_pattern).unwrap();
    assert!(weak_score.skill < best_score.skill, "{weak_score:?}");
}

#[test]
fn starter_rankings_are_sorted_by_expected_guesses_and_match_histograms() {
    let rankings = starter_rankings();
    assert_eq!(rankings.len(), starters(BookUniverse::Answers).len());
    assert_eq!(rankings.len(), 11);
    let mut names: Vec<&str> = rankings.iter().map(|ranking| ranking.starter).collect();
    names.sort_unstable();
    assert_eq!(names, starters(BookUniverse::Answers));

    for (index, ranking) in rankings.iter().enumerate() {
        assert_eq!(ranking.rank as usize, index + 1);
        assert_eq!(ranking.answers as usize, official_answers().len());
        assert_eq!(
            ranking
                .histogram
                .iter()
                .map(|&count| count as u64)
                .sum::<u64>(),
            ranking.answers as u64
        );
        let total: u64 = ranking
            .histogram
            .iter()
            .enumerate()
            .map(|(bucket, &count)| (bucket as u64 + 1) * count as u64)
            .sum();
        assert_eq!(ranking.total_guesses, total);
        assert!((ranking.expected_guesses - total as f64 / ranking.answers as f64).abs() < 1e-12);
        assert!((ranking.expected_after_opening - (ranking.expected_guesses - 1.0)).abs() < 1e-12);
        let failures: u32 = ranking.histogram.iter().skip(6).sum();
        assert_eq!(ranking.failures_over_six, failures);
        assert_eq!(starter_ranking(ranking.starter), Some(ranking));
    }
    assert!(rankings
        .windows(2)
        .all(|pair| pair[0].expected_guesses <= pair[1].expected_guesses));
}

#[test]
#[ignore = "full 30M-pair benchmark; run explicitly with --ignored --release"]
fn official_first_guess_benchmark() {
    let answers = official_answers().to_vec();
    let ranked = rank_guesses(&answers, official_guesses(), 10);
    assert_eq!(ranked.len(), 10);
    for score in &ranked {
        println!(
            "{} entropy={:.4} worst={} expected={:.3}",
            score.guess, score.entropy_bits, score.worst_case, score.expected_remaining
        );
    }
}

/// Play every official answer with the ranked solver and count guesses per game.
fn play_all(candidates: &[String], guesses: &[String], mode: RankingMode) -> [u64; 10] {
    let mut hist = [0u64; 10];
    if candidates.len() == 1 {
        hist[1] = 1;
        return hist;
    }
    let ranked = rank_guesses_with(candidates, guesses, 1, mode);
    let guess = &ranked[0].guess;
    let mut buckets: HashMap<Pattern, Vec<String>> = HashMap::new();
    for answer in candidates {
        buckets
            .entry(score(guess, answer).unwrap())
            .or_default()
            .push(answer.clone());
    }
    let all_green = score(guess, guess).unwrap();
    for (pattern, bucket) in buckets {
        if pattern == all_green {
            hist[1] += 1;
        } else if bucket.len() == 1 {
            hist[2] += 1;
        } else {
            let sub = play_all(&bucket, guesses, mode);
            for k in 1..9 {
                if sub[k] > 0 {
                    hist[k + 1] += sub[k];
                }
            }
        }
    }
    hist
}

#[test]
#[ignore = "full playthrough over 2,015 answers; run explicitly with --ignored --release"]
fn official_solver_playthrough_matches_greedy_entropy_target() {
    let answers = official_answers().to_vec();
    let hist = play_all(&answers, official_guesses(), RankingMode::Greedy);
    let total: u64 = hist.iter().sum();
    let sum: u64 = hist
        .iter()
        .enumerate()
        .map(|(k, &count)| k as u64 * count)
        .sum();
    let max = hist.iter().rposition(|&count| count > 0).unwrap();
    println!(
        "hist={:?} total={total} sum={sum} avg={:.4} max={max}",
        &hist[1..8],
        sum as f64 / total as f64
    );

    assert_eq!(total as usize, answers.len());
    assert_eq!(
        sum, 6811,
        "candidate-answer tie-break should match the tuned target"
    );
    assert!(max <= 6, "every answer should finish within six guesses");
}

#[test]
#[ignore = "full lookahead playthrough over 2,015 answers; run explicitly with --ignored --release"]
fn official_solver_playthrough_lookahead_matches_target() {
    let answers = official_answers().to_vec();
    let hist = play_all(&answers, official_guesses(), RankingMode::Lookahead);
    let total: u64 = hist.iter().sum();
    let sum: u64 = hist
        .iter()
        .enumerate()
        .map(|(k, &count)| k as u64 * count)
        .sum();
    let max = hist.iter().rposition(|&count| count > 0).unwrap();
    println!(
        "hist={:?} total={total} sum={sum} avg={:.4} max={max}",
        &hist[1..8],
        sum as f64 / total as f64
    );

    assert_eq!(total as usize, answers.len());
    assert!(
        sum <= 6811,
        "lookahead should not be worse than greedy ({sum})"
    );
    assert!(max <= 6, "every answer should finish within six guesses");
}
