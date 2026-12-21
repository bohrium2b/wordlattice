use std::collections::HashMap;

use wordcore::{
    book::{
        cached_guess, cached_recommendations, score_guess_skill, score_played_guess,
        starter_ranking, starter_rankings, starters, BookUniverse,
    },
    clues::{full_mask, parse_masks, LetterClue, Presence},
    constraints::{Constraints, GuessFeedback},
    dictionary::{official_answers, official_guesses, parse_words},
    frequency::{
        frequency, is_likely, likely_words, likely_words_matching, normalize, parse_frequencies,
        prior, rank, ranked_word_count, LIKELY_PRIOR,
    },
    solver::{
        classify_guess_strategy, expected_guesses_after_group, filter_words,
        order_scores_by_lookahead, rank_guesses, rank_guesses_likely, rank_guesses_with,
        score_guess, score_guess_weighted, GuessStrategy, RankingJob, RankingMode,
        LOOKAHEAD_WINDOW,
    },
    wordle::{score, Cell, Pattern},
};

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn frequency_priors_rank_common_words_higher() {
    let genus = frequency("genus").expect("genus has a corpus count");
    let nexus = frequency("nexus").expect("nexus has a corpus count");
    assert!(genus > nexus);
    assert!(prior("genus") > prior("nexus"));
    assert!(prior("nexus") > prior("aargh"));
    assert!(rank("genus") < rank("nexus"));
    assert_eq!(frequency("zzzzz"), None);
    assert_eq!(rank("zzzzz"), None);
    assert!(prior("zzzzz") > 0.0 && prior("zzzzz") < prior("aargh"));
    assert_eq!(frequency("aahed"), None);

    let parsed = parse_frequencies("# note\napple 10\nbad -1\nBANANA\t5\nwrong word\n");
    assert_eq!(
        parsed,
        vec![("apple".to_owned(), 10), ("banana".to_owned(), 5)]
    );
}

#[test]
fn likely_words_filters_and_sorts_by_prior() {
    let words = strings(&["nexus", "aargh", "genus", "crane"]);
    let likely = likely_words(&words);
    assert!(likely.iter().all(|word| is_likely(word)));
    assert!(!likely.contains(&"aargh".to_owned()));
    assert!(likely.contains(&"genus".to_owned()));
    assert!(likely
        .windows(2)
        .all(|pair| prior(&pair[0]) >= prior(&pair[1])));
    assert!(likely_words(&[]).is_empty());
}

#[test]
fn guess_strategy_matches_wordle_analyzer_rules() {
    let answers = strings(&["crane", "slate", "trace"]);
    let likely = strings(&["crane", "slate"]);

    // One answer left: play it.
    assert_eq!(
        classify_guess_strategy("crane", &answers[..1], &likely),
        GuessStrategy::PlayOnlyAnswer
    );
    // Two answers left: play one of them instead of probing.
    assert_eq!(
        classify_guess_strategy("crane", &answers[..2], &likely),
        GuessStrategy::PlayPair
    );
    assert_eq!(
        classify_guess_strategy("adieu", &answers[..2], &likely),
        GuessStrategy::PlayPair
    );
    // Three or more answers: separate likely, possible, and probe guesses.
    assert_eq!(
        classify_guess_strategy("crane", &answers, &likely),
        GuessStrategy::PlayLikelyAnswer
    );
    assert_eq!(
        classify_guess_strategy("trace", &answers, &likely),
        GuessStrategy::PlayPossibleAnswer
    );
    assert_eq!(
        classify_guess_strategy("adieu", &answers, &likely),
        GuessStrategy::Probe
    );
    // Without likely data, remaining answers are only "possible".
    assert_eq!(
        classify_guess_strategy("crane", &answers, &[]),
        GuessStrategy::PlayPossibleAnswer
    );
    assert_eq!(GuessStrategy::Probe.label(), "Probe");
    assert!(!GuessStrategy::PlayLikelyAnswer.description().is_empty());
}

#[test]
fn frequency_table_matches_the_asset_and_normalizes_lookups() {
    let asset = include_str!("../../../assets/words/word_frequencies.txt");
    let parsed = parse_frequencies(asset);
    assert_eq!(ranked_word_count(), parsed.len());
    assert!(parsed.len() > 8_000);
    for (word, count) in &parsed {
        assert_eq!(frequency(word), Some(*count), "{word}");
        let word_rank = rank(word).unwrap_or_else(|| panic!("missing rank for {word}"));
        assert!(
            (1..=ranked_word_count()).contains(&word_rank),
            "bad rank for {word}"
        );
        let word_prior = prior(word);
        assert!(word_prior > 0.0 && word_prior < 1.0, "{word}: {word_prior}");
        assert_eq!(is_likely(word), word_prior >= LIKELY_PRIOR, "{word}");
    }

    // Lookups ignore letter case.
    assert_eq!(frequency("CRANE"), frequency("crane"));
    assert_eq!(rank("CRANE"), rank("crane"));
    assert_eq!(prior("CRANE"), prior("crane"));
    assert_eq!(is_likely("CRANE"), is_likely("crane"));
    assert!(prior("genus") > prior("nexus"));
    assert!(rank("genus") < rank("nexus"));
}

#[test]
fn weight_normalization_handles_positive_zero_and_non_finite_inputs() {
    assert_eq!(normalize(&[1.0, 3.0]), Some(vec![0.25, 0.75]));
    assert_eq!(normalize(&[2.0]), Some(vec![1.0]));
    assert!(normalize(&[]).is_none());
    assert!(normalize(&[0.0, 0.0]).is_none());
    assert!(normalize(&[-1.0, 0.0]).is_none());
    assert!(normalize(&[f64::NAN, f64::INFINITY]).is_none());
    let mixed = normalize(&[-1.0, 1.0, 1.0]).unwrap();
    assert!((mixed[1] - 0.5).abs() < 1e-12);
    assert!((mixed[2] - 0.5).abs() < 1e-12);
}

#[test]
fn likely_word_list_is_sorted_and_only_keeps_likely_words() {
    let likely = likely_words(official_answers());
    assert!(!likely.is_empty());
    assert!(likely.iter().all(|word| is_likely(word)));
    assert!(likely
        .windows(2)
        .all(|pair| prior(&pair[0]) >= prior(&pair[1])));
    assert!(likely.iter().all(|word| official_answers().contains(word)));
    assert!(likely
        .windows(2)
        .filter(|pair| prior(&pair[0]) == prior(&pair[1]))
        .all(|pair| pair[0] <= pair[1]));

    let rare = strings(&["aargh", "zzzzz", "crwth"]);
    assert!(likely_words(&rare).is_empty());
}

#[test]
fn weighted_scoring_matches_uniform_and_rejects_bad_weights() {
    let answers = strings(&["crane", "slate"]);
    let weights = vec![1.0, 1.0];
    let weighted = score_guess_weighted("crane", &answers, &weights).unwrap();
    let uniform = score_guess("crane", &answers).unwrap();
    assert!((weighted.entropy_bits - uniform.entropy_bits).abs() < 1e-12);
    assert!((weighted.expected_remaining - uniform.expected_remaining).abs() < 1e-12);
    assert_eq!(weighted.worst_case, uniform.worst_case);
    assert!((weighted.expected_guesses - uniform.expected_guesses).abs() < 1e-12);

    // Skewed weights put probability 0.9 on CRANE, a solved bucket.
    let skewed = score_guess_weighted("crane", &answers, &[0.9, 0.1]).unwrap();
    let p = 0.9f64;
    let expected_entropy = -(p * p.log2() + (1.0 - p) * (1.0 - p).log2());
    assert!((skewed.entropy_bits - expected_entropy).abs() < 1e-12);
    assert!((skewed.expected_guesses - 1.1).abs() < 1e-12);
    assert!(skewed.entropy_bits < uniform.entropy_bits);
    assert!(skewed.expected_guesses < uniform.expected_guesses);
    let probe = score_guess_weighted("adieu", &answers, &[0.9, 0.1]).unwrap();
    assert!(skewed.expected_guesses < probe.expected_guesses);

    // Zero weights skip answers; all weight on CRANE solves in one guess.
    let focused = score_guess_weighted("crane", &answers, &[1.0, 0.0]).unwrap();
    assert_eq!(focused.expected_guesses, 1.0);
    assert_eq!(focused.buckets.len(), 1);
    assert!(focused.entropy_bits.abs() < 1e-12);

    // A non-finite weight counts as zero.
    let non_finite = score_guess_weighted("crane", &answers, &[f64::NAN, 1.0]).unwrap();
    assert_eq!(non_finite.buckets.len(), 1);
    assert!(non_finite.entropy_bits.abs() < 1e-12);

    assert!(score_guess_weighted("crane", &answers, &[1.0]).is_none());
    assert!(score_guess_weighted("crane", &answers, &[0.0, 0.0]).is_none());
    assert!(score_guess_weighted("crane", &answers, &[-1.0, -2.0]).is_none());
    assert!(score_guess_weighted("CRANE", &answers, &weights).is_none());
    assert!(score_guess_weighted("crane", &strings(&["CRANE", "slate"]), &weights).is_none());
    let empty: Vec<String> = Vec::new();
    assert!(score_guess_weighted("crane", &empty, &[]).is_none());
}

#[test]
fn guess_strategy_labels_descriptions_and_edge_cases_cover_every_variant() {
    let variants = [
        GuessStrategy::PlayOnlyAnswer,
        GuessStrategy::PlayPair,
        GuessStrategy::PlayLikelyAnswer,
        GuessStrategy::PlayPossibleAnswer,
        GuessStrategy::Probe,
    ];
    let labels: Vec<&str> = variants.iter().map(|variant| variant.label()).collect();
    let descriptions: Vec<&str> = variants
        .iter()
        .map(|variant| variant.description())
        .collect();
    assert!(labels.iter().all(|label| !label.is_empty()));
    assert!(descriptions.iter().all(|text| !text.is_empty()));
    for (index, label) in labels.iter().enumerate() {
        assert!(!labels[..index].contains(label), "duplicate label {label}");
        assert!(!descriptions[..index].contains(&descriptions[index]));
    }

    let answers = strings(&["crane", "slate"]);
    let likely = strings(&["crane"]);
    // No answers left: nothing is a remaining answer.
    assert_eq!(
        classify_guess_strategy("crane", &[], &likely),
        GuessStrategy::Probe
    );
    // One answer left: any guess is the only-answer play.
    assert_eq!(
        classify_guess_strategy("adieu", &answers[..1], &likely),
        GuessStrategy::PlayOnlyAnswer
    );
    // Two answers left: even a guess that is not a remaining answer is a pair play.
    assert_eq!(
        classify_guess_strategy("adieu", &answers, &likely),
        GuessStrategy::PlayPair
    );
}

#[test]
fn likely_ranking_job_handles_limits_empty_and_invalid_inputs() {
    let answers = strings(&["crane", "slate", "trace"]);
    let guesses = strings(&[
        "crane", "crane", "SLATE", "crates", "slate", "trace", "adieu",
    ]);
    assert!(rank_guesses_likely(&answers, &guesses, 0).is_empty());
    let empty: Vec<String> = Vec::new();
    assert!(rank_guesses_likely(&empty, &guesses, 5).is_empty());

    let mut job = RankingJob::new_likely(&answers, &guesses, 2);
    assert_eq!(job.total_guesses(), 4);
    let one_shot = rank_guesses_likely(&answers, &guesses, 2);
    while !job.is_done() {
        let before = job.processed_guesses();
        job.step(3);
        assert!(job.processed_guesses() > before);
    }
    assert_eq!(job.results(), one_shot.as_slice());
    assert_eq!(job.finish(), one_shot);

    // Invalid and mismatched answers are skipped before weighting.
    let mixed = strings(&["crane", "to", "CRANE", "slate"]);
    let ranked = rank_guesses_likely(&mixed, &strings(&["crane", "slate"]), 5);
    assert_eq!(ranked.len(), 2);
    assert!(ranked
        .iter()
        .all(|score| score.buckets.iter().map(|(_, c)| c).sum::<usize>() == 2));
}

#[test]
fn wordlebot_scores_stay_in_range_along_cached_games() {
    let samples = ["crane", "slate", "zebra"];
    for starter in starters(BookUniverse::Answers) {
        for answer in samples {
            let mut history: Vec<(&str, Pattern)> = Vec::new();
            let mut played = 0;
            while let Some(guess) = cached_guess(BookUniverse::Answers, starter, &history) {
                let pattern = score(guess, answer).unwrap();
                let scored = score_played_guess(starter, &history, guess, pattern).unwrap();
                assert!(scored.skill <= 99, "{scored:?}");
                assert!(scored.luck <= 99, "{scored:?}");
                assert!(scored.candidates_after >= 1);
                assert!(scored.candidates_after <= scored.candidates_before);
                assert!(scored.best_expected_guesses > 0.0);
                assert!(scored.expected_guesses >= scored.best_expected_guesses - 1e-9);
                assert_eq!(scored.best_guess.len(), 5);
                played += 1;
                if guess == answer {
                    assert_eq!(scored.candidates_after, 1);
                    break;
                }
                history.push((guess, pattern));
            }
            assert!(played > 0, "{starter} / {answer}");
            assert!(played <= 8, "{starter} / {answer}");
        }
    }
}

#[test]
fn likely_ranking_prefers_the_more_common_terminal_guess() {
    let answers = strings(&["adieu", "zebra"]);
    // Both guesses split the two answers into singleton buckets, so information
    // is equal. The uniform ranker picks "adieu" by name; the likely ranker
    // must pick "zebra", the more common English word.
    let ranked = rank_guesses_likely(&answers, &answers, 2);
    assert_eq!(ranked[0].guess, "zebra");
    assert_eq!(ranked[1].guess, "adieu");
    assert!(ranked[0].entropy_bits <= 1.0 + 1e-12);
    assert!(ranked[0].expected_guesses < ranked[1].expected_guesses);

    let weights = vec![prior("adieu"), prior("zebra")];
    let weighted = score_guess_weighted("zebra", &answers, &weights).unwrap();
    assert!(weighted.expected_guesses < 1.5);
    assert!(score_guess_weighted("zebra", &answers, &[1.0]).is_none());
}

#[test]
fn likely_ranking_solves_salet_porus_nexus_with_genus_first() {
    // After SALET and PORUS, both NEXUS and GENUS fit the feedback, and
    // neither is forced yet. NEXUS is an official answer; GENUS is only an
    // accepted guess. The likely ranker must recommend the more common word.
    let answer = "nexus";
    let feedbacks: Vec<GuessFeedback> = ["salet", "porus"]
        .iter()
        .map(|guess| GuessFeedback::new(*guess, score(guess, answer).unwrap()))
        .collect();
    let constraints = Constraints::build(5, &[], &feedbacks);
    let candidates: Vec<String> = filter_words(official_guesses(), &constraints)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert!(candidates.contains(&"genus".to_owned()), "{candidates:?}");
    assert!(candidates.contains(&"nexus".to_owned()), "{candidates:?}");

    let likely = likely_words_matching(&constraints);
    assert!(likely.contains(&"genus".to_owned()), "{likely:?}");
    assert!(likely.contains(&"nexus".to_owned()), "{likely:?}");
    assert!(!likely.contains(&"negus".to_owned()), "{likely:?}");
    assert!(likely
        .iter()
        .all(|word| is_likely(word) && constraints.matches(word)));
    assert!(likely
        .windows(2)
        .all(|pair| prior(&pair[0]) >= prior(&pair[1])));
    assert!(is_likely("genus") && is_likely("nexus"));
    assert!(!is_likely("negus") && !is_likely("zzzzz"));
    assert!(prior("genus") >= LIKELY_PRIOR && prior("negus") < LIKELY_PRIOR);
    assert!(likely_words_matching(&Constraints::build(4, &[], &[])).is_empty());

    let ranked = rank_guesses_likely(&candidates, &candidates, candidates.len());
    // GENUS is more common than NEXUS and must rank above it.
    let position = |word: &str| {
        ranked
            .iter()
            .position(|score| score.guess == word)
            .unwrap_or_else(|| panic!("missing {word}"))
    };
    assert!(position("genus") < position("nexus"), "{:?}", ranked);

    // The weighted job advances in steps and agrees with the one-shot ranking.
    let top = ranked.into_iter().take(3).collect::<Vec<_>>();
    let mut job = RankingJob::new_likely(&candidates, &candidates, 3);
    while !job.is_done() {
        job.step(1);
    }
    assert_eq!(job.results(), top.as_slice());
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
fn letter_clue_helpers_toggle_cells_and_report_positions() {
    let mut clue = LetterClue::new(b'R', 5);
    assert_eq!(clue.letter, b'r');
    assert_eq!(clue.allowed, full_mask(5));
    assert_eq!(clue.presence, Presence::Required);
    assert_eq!(clue.display_letter(), 'R');
    assert_eq!(clue.allowed_positions(5), vec![0, 1, 2, 3, 4]);

    clue.set_allowed(1, false);
    clue.set_allowed(3, false);
    assert!(!clue.is_allowed(1));
    assert!(clue.is_allowed(0));
    assert_eq!(clue.mask_string(5), "R_R_R");
    assert_eq!(clue.allowed_positions(5), vec![0, 2, 4]);

    clue.set_allowed(1, true);
    assert_eq!(clue.allowed_positions(5), vec![0, 1, 2, 4]);
    assert_eq!(full_mask(0), 0);
    assert_eq!(full_mask(15), 0x7fff);
    assert_eq!(full_mask(32), u32::MAX);
}

#[test]
fn presence_bounds_and_labels_cover_every_variant() {
    assert_eq!(Presence::Required.bounds(5), (1, 5));
    assert_eq!(Presence::ExactlyOnce.bounds(5), (1, 1));
    assert_eq!(Presence::Optional.bounds(5), (0, 5));
    assert_eq!(Presence::Absent.bounds(5), (0, 0));

    for presence in [
        Presence::Required,
        Presence::ExactlyOnce,
        Presence::Optional,
        Presence::Absent,
    ] {
        assert!(!presence.label().is_empty());
        assert!(!presence.description().is_empty());
    }
    assert_eq!(Presence::Required.label(), "Must appear");
    assert_eq!(Presence::Absent.label(), "Must not appear");
}

#[test]
fn mask_parser_rejects_empty_oversized_and_blank_masks() {
    assert!(LetterClue::from_mask("").is_err());
    assert!(LetterClue::from_mask("_____").is_err());
    assert!(LetterClue::from_mask(&"A".repeat(16)).is_err());
    assert!(LetterClue::from_mask("1____").is_err());
    assert!(LetterClue::from_mask("a_a__").unwrap().letter == b'a');

    let max_len = LetterClue::from_mask(&format!("{}Z{}", "_".repeat(7), "_".repeat(7))).unwrap();
    assert_eq!(max_len.allowed, 1 << 7);
    assert_eq!(max_len.mask_string(15), "_______Z_______".to_owned());
}

#[test]
fn mask_block_parser_accepts_empty_and_case_insensitive_duplicates() {
    assert!(parse_masks("").unwrap().is_empty());
    assert!(parse_masks("___\n\n_____").unwrap().is_empty());

    let clues = parse_masks("R____\nr____").unwrap_err().to_string();
    assert!(clues.contains("more than once"), "{clues}");

    let clues = parse_masks("R____\r\nO_OOO\r\n").unwrap();
    assert_eq!(clues.len(), 2);
    assert_eq!(clues[0].mask_string(5), "R____");
}

#[test]
fn constraints_reject_unsupported_word_lengths() {
    for len in [0, 16] {
        let constraints = Constraints::build(len, &[], &[]);
        assert!(!constraints.is_possible(), "len {len}");
        assert!(!constraints.issues().is_empty());
        assert_eq!(constraints.len(), len);
        assert_eq!(constraints.is_empty(), len == 0);
        assert!(!constraints.matches("crane"));
        assert!(filter_words(official_guesses(), &constraints).is_empty());
    }
    let ok = Constraints::build(5, &[], &[]);
    assert!(ok.is_possible());
    assert!(!ok.is_empty());
}

#[test]
fn constraints_expose_rules_fixed_cells_and_reject_bad_words() {
    let feedback = GuessFeedback::from_symbols("crane", "GGGXG").unwrap();
    let constraints = Constraints::build(5, &[], &[feedback]);

    assert!(constraints.is_possible(), "{:?}", constraints.issues());
    assert_eq!(constraints.fixed_letter(0), Some(b'c'));
    assert_eq!(constraints.fixed_letter(1), Some(b'r'));
    assert_eq!(constraints.fixed_letter(2), Some(b'a'));
    assert_eq!(constraints.fixed_letter(3), None);
    assert_eq!(constraints.fixed_letter(4), Some(b'e'));
    assert_eq!(constraints.fixed_letter(9), None);

    // N was gray: it may not appear at all.
    assert_eq!(constraints.rule(b'n').unwrap().max, 0);
    let c = constraints.rule(b'c').unwrap();
    assert_eq!(c.min, 1);
    assert_eq!(c.allowed, full_mask(5));
    assert!(constraints.rule(b'R').is_none());
    assert!(constraints.rule(b'1').is_none());

    assert!(constraints.matches("crate"));
    assert!(!constraints.matches("crane"));
    assert!(!constraints.matches("cratex"));
    assert!(!constraints.matches("CRATE"));
    assert!(!constraints.matches("cr4te"));
    assert!(!constraints.matches("crat"));
}

#[test]
fn constraints_report_invalid_clues_and_masked_allowed_bits() {
    let invalid_letter = LetterClue {
        letter: b'A',
        allowed: 0b1_1111,
        presence: Presence::Required,
    };
    let constraints = Constraints::build(5, &[invalid_letter], &[]);
    assert!(!constraints.is_possible());

    let extra_bits = LetterClue {
        letter: b'z',
        allowed: u32::MAX,
        presence: Presence::Optional,
    };
    let constraints = Constraints::build(5, &[extra_bits], &[]);
    assert!(constraints.is_possible());
    assert_eq!(constraints.rule(b'z').unwrap().allowed, full_mask(5));
    assert!(constraints.matches("crane"));
}

#[test]
fn constraints_report_contradictory_presence_and_fixed_cells() {
    let required = LetterClue {
        letter: b'e',
        allowed: full_mask(5),
        presence: Presence::Required,
    };
    let absent = LetterClue {
        letter: b'e',
        allowed: full_mask(5),
        presence: Presence::Absent,
    };
    let constraints = Constraints::build(5, &[required, absent], &[]);
    let issues = constraints.issues().join("\n");
    assert!(issues.contains('E'), "{issues}");
    assert!(!constraints.is_possible());

    let first = GuessFeedback::from_symbols("crane", "GXXXX").unwrap();
    let second = GuessFeedback::from_symbols("slate", "XXXXX").unwrap();
    let third = GuessFeedback::from_symbols("crate", "GXXXX").unwrap();
    // "crane" fixes C in cell 1; "crate" also fixes C in cell 1, which is fine.
    let constraints = Constraints::build(5, &[], &[first.clone(), second, third]);
    assert!(constraints.is_possible(), "{:?}", constraints.issues());
    assert_eq!(constraints.fixed_letter(0), Some(b'c'));

    let conflict = GuessFeedback::from_symbols("crane", "GXXXX").unwrap();
    let other = GuessFeedback::from_symbols("black", "GXXXX").unwrap();
    let constraints = Constraints::build(5, &[], &[conflict, other]);
    let issues = constraints.issues().join("\n");
    assert!(issues.contains("fixed to both"), "{issues}");
}

#[test]
fn constraints_report_feedback_shape_problems() {
    let wrong_guess_len = GuessFeedback::new("crane", Pattern::from_symbols("GGGG").unwrap());
    let constraints = Constraints::build(5, &[], &[wrong_guess_len]);
    assert!(!constraints.is_possible());

    let wrong_pattern_len = GuessFeedback::new("crane", Pattern::from_symbols("GGGGGG").unwrap());
    let constraints = Constraints::build(5, &[], &[wrong_pattern_len]);
    assert!(!constraints.is_possible());

    let uppercase = GuessFeedback::new("CRANE", Pattern::from_symbols("GGGGG").unwrap());
    let constraints = Constraints::build(5, &[], &[uppercase]);
    assert!(!constraints.is_possible());
}

#[test]
fn constraints_report_fixed_cells_that_are_not_allowed() {
    let clue = LetterClue {
        letter: b'c',
        allowed: 0b1_1110,
        presence: Presence::Optional,
    };
    let feedback = GuessFeedback::from_symbols("crane", "GXXXX").unwrap();
    let constraints = Constraints::build(5, &[clue], &[feedback]);
    let issues = constraints.issues().join("\n");
    assert!(issues.contains("not allowed"), "{issues}");
}

#[test]
fn guess_feedback_validation_reports_every_error() {
    assert!(GuessFeedback::from_symbols("", "GGGGG").is_err());
    assert!(GuessFeedback::from_symbols("CRANE", "GGGGG").is_err());
    assert!(GuessFeedback::from_symbols("cr4ne", "GGGGG").is_err());
    assert!(GuessFeedback::from_symbols("abcdefghijklmnop", "GGGGGGGGGGGGGGGG").is_err());
    assert!(GuessFeedback::from_symbols("crane", "GGGG").is_err());
    assert!(GuessFeedback::from_symbols("crane", "GGGGZ").is_err());
}

#[test]
fn wordle_scoring_accepts_alternative_symbols_and_rejects_bad_words() {
    let pattern = Pattern::from_symbols("g+y.x").unwrap();
    assert_eq!(pattern.to_string(), "GGYXX");
    assert_eq!(
        Pattern::from_symbols("gyx").unwrap(),
        Pattern::from_symbols("G?X").unwrap()
    );
    assert!(Pattern::from_symbols("").is_err());
    assert!(Pattern::from_symbols(&"G".repeat(16)).is_err());

    assert!(score("", "").is_err());
    assert!(score("crane", "").is_err());
    assert!(score(&"a".repeat(16), &"b".repeat(16)).is_err());
    assert!(score("crane", "cr4ne").is_err());
}

#[test]
fn patterns_round_trip_through_cells_and_support_set() {
    let cells = [Cell::Green, Cell::Yellow, Cell::Gray, Cell::Green];
    let mut pattern = Pattern::from_cells(&cells).unwrap();
    assert_eq!(pattern.cells(), cells);
    assert_eq!(pattern.to_string(), "GYXG");
    assert_eq!(Pattern::from_symbols("GYXG").unwrap(), pattern);

    pattern.set(0, Cell::Gray);
    pattern.set(2, Cell::Yellow);
    assert_eq!(pattern.to_string(), "XYYG");
    assert!(!pattern.is_empty());
    assert_eq!(pattern.len(), 4);

    let from_symbols = Pattern::from_symbols("GYXG").unwrap();
    assert_eq!(
        from_symbols.code(),
        from_symbols
            .cells()
            .iter()
            .enumerate()
            .map(|(i, c)| *c as u32 * 3u32.pow(i as u32))
            .sum::<u32>()
    );
    assert!(Pattern::from_cells(&[]).is_err());
    assert!(Pattern::from_cells(&[Cell::Gray; 16]).is_err());
    assert_eq!(Cell::from_digit(0), Cell::Gray);
    assert_eq!(Cell::from_digit(1), Cell::Yellow);
    assert_eq!(Cell::from_digit(2), Cell::Green);
    assert_eq!(Cell::from_digit(9), Cell::Gray);
}

#[test]
fn score_guess_rejects_empty_mismatched_and_invalid_inputs() {
    let empty: Vec<String> = Vec::new();
    assert!(score_guess("crane", &empty).is_none());
    assert!(score_guess("crane", &strings(&["crate", "to"])).is_none());
    assert!(score_guess("crates", &strings(&["crane"])).is_none());
    assert!(score_guess("CRANE", &strings(&["crane"])).is_none());
    assert!(score_guess("cr4ne", &strings(&["crane"])).is_none());
    assert!(score_guess(&"a".repeat(16), &strings(&["crane"])).is_none());
    assert!(score_guess("crane", &strings(&["crane", "CRATE"])).is_none());
    assert!(score_guess("crane", &strings(&["crane", "cr4te"])).is_none());
}

#[test]
fn ranking_handles_zero_limit_and_step_zero() {
    let answers = strings(&["crane", "slate", "trace"]);
    let guesses = strings(&["crane", "slate", "trace", "adieu"]);
    assert!(rank_guesses(&answers, &guesses, 0).is_empty());
    assert!(rank_guesses_with(&answers, &guesses, 0, RankingMode::Lookahead).is_empty());

    let mut job = RankingJob::new(&answers, &guesses, 2);
    assert_eq!(job.total_guesses(), 4);
    assert!(job.results().is_empty());
    job.step(0);
    assert_eq!(job.processed_guesses(), 1);
    assert_eq!(job.results().len(), 1);
    job.step(1);
    assert_eq!(job.processed_guesses(), 2);
    let results = job.finish();
    assert_eq!(results.len(), 2);
}

#[test]
fn ranking_job_filters_invalid_and_duplicate_guesses() {
    let answers = strings(&["crane", "slate"]);
    let guesses = strings(&["crane", "crane", "CRANE", "crates", "cr4ne", "slate"]);
    let job = RankingJob::new(&answers, &guesses, 5);
    assert_eq!(job.total_guesses(), 2);
    let results = job.finish();
    assert_eq!(results.len(), 2);
    assert!(results
        .iter()
        .all(|score| score.guess == "crane" || score.guess == "slate"));
}

#[test]
fn ranking_job_with_no_answers_finishes_immediately() {
    let answers = strings(&["crane"]);
    let guesses = strings(&["crane", "slate"]);
    let mut job = RankingJob::new(&answers, &guesses, 5);
    job.step(1);
    assert_eq!(job.processed_guesses(), 1);
    assert_eq!(job.finish().len(), 2);

    let empty: Vec<String> = Vec::new();
    let mut job = RankingJob::new(&empty, &guesses, 5);
    assert!(job.is_done());
    job.step(10);
    assert!(job.is_done());
}

#[test]
fn lookahead_handles_empty_answers_and_limits_beyond_window() {
    let empty: Vec<String> = Vec::new();
    let words = strings(&["crane", "slate"]);
    assert!(order_scores_by_lookahead(&empty, Vec::new()).is_empty());
    assert!(order_scores_by_lookahead(&words, Vec::new()).is_empty());
    assert!(rank_guesses_with(&empty, &words, 5, RankingMode::Lookahead).is_empty());

    let answers = strings(&["crane", "slate", "trace"]);
    let guesses = strings(&["crane", "slate", "trace", "adieu"]);
    let many = rank_guesses_with(
        &answers,
        &guesses,
        LOOKAHEAD_WINDOW + 10,
        RankingMode::Lookahead,
    );
    assert_eq!(many.len(), guesses.len());
    let ordered =
        order_scores_by_lookahead(&answers, rank_guesses(&answers, &guesses, guesses.len()));
    assert_eq!(ordered, many);

    assert_eq!(
        expected_guesses_after_group(score("crane", "crane").unwrap(), 0),
        0.0
    );
}

#[test]
fn solver_supports_word_lengths_from_three_to_fifteen() {
    // Three-letter words take the small-pattern path.
    let answers = strings(&["cat", "bat", "cot", "dog"]);
    let guesses = strings(&["cat", "bat", "dog", "zzz"]);
    let ranked = rank_guesses_with(&answers, &guesses, 4, RankingMode::Lookahead);
    assert_eq!(ranked.len(), 4);
    assert_eq!(ranked[0].guess, "bat");
    assert!(ranked
        .iter()
        .all(|score| score.buckets.iter().map(|(_, c)| c).sum::<usize>() == 4));

    // Six- and seven-letter words take the vector-count path.
    for (answers, guesses) in [
        (
            strings(&["cranky", "crates", "crayon"]),
            strings(&["cranky", "crates", "crayon"]),
        ),
        (
            strings(&["crankyy", "cratesy", "crayony"]),
            strings(&["crankyy", "cratesy", "crayony"]),
        ),
    ] {
        let len = answers[0].len();
        let ranked = rank_guesses_with(&answers, &guesses, 3, RankingMode::Lookahead);
        assert_eq!(ranked.len(), 3);
        assert!(ranked
            .iter()
            .all(|score| score.buckets.iter().map(|(_, c)| c).sum::<usize>() == 3));
        assert_eq!(score_guess(&guesses[0], &answers).unwrap().buckets.len(), 3);
        let _ = len;
    }

    // Eight-letter words take the hash-map greedy path; fifteen-letter words
    // also take the hash-map path in lookahead.
    for answers in [
        strings(&["aardvark", "aardwolf", "abacuses", "abattoir"]),
        strings(&[
            "abcdefghijklmno",
            "abcdefghijklmnp",
            "abcdefghijklmnq",
            "abcdefghijklmnr",
        ]),
    ] {
        let guesses = answers.clone();
        let len = answers[0].len();
        let scored = score_guess(&guesses[0], &answers).unwrap();
        assert_eq!(scored.buckets.iter().map(|(_, c)| c).sum::<usize>(), 4);
        let ranked = rank_guesses_with(&answers, &guesses, 4, RankingMode::Lookahead);
        assert_eq!(ranked.len(), 4);
        assert_eq!(ranked[0].guess, guesses[0]);
        assert!(ranked
            .iter()
            .all(|score| score.buckets.iter().map(|(_, c)| c).sum::<usize>() == 4));
        let constraints = Constraints::build(len, &[], &[]);
        assert_eq!(filter_words(&answers, &constraints).len(), 4);
    }
}

#[test]
fn ranking_ignores_answers_of_the_wrong_length() {
    let answers = strings(&["crane", "to", "slate"]);
    let guesses = strings(&["crane", "slate"]);
    let ranked = rank_guesses(&answers, &guesses, 2);
    assert_eq!(ranked.len(), 2);
    assert!(ranked
        .iter()
        .all(|score| score.buckets.iter().map(|(_, c)| c).sum::<usize>() == 2));
    let lookahead = rank_guesses_with(&answers, &guesses, 2, RankingMode::Lookahead);
    assert_eq!(lookahead.len(), 2);
}

#[test]
fn wordlebot_skill_helper_handles_best_weak_zero_info_and_bad_input() {
    let candidates = strings(&["crane", "slate"]);
    let green = score("crane", "crane").unwrap();
    let split = score("crane", "slate").unwrap();
    assert_eq!(
        score_guess_skill("crane", green, &candidates, "crane"),
        Some(99)
    );
    assert_eq!(
        score_guess_skill("crane", split, &candidates, "crane"),
        Some(99)
    );

    let zero_info_pattern = score("slate", "crane").unwrap();
    let skill = score_guess_skill("slate", zero_info_pattern, &candidates, "crane");
    assert!(skill.is_some());

    let bad_pattern = Pattern::from_symbols("GGGXX").unwrap();
    assert_eq!(
        score_guess_skill("crane", bad_pattern, &candidates, "crane"),
        None
    );
    assert_eq!(
        score_guess_skill("crane", green, &candidates, "nope!"),
        None
    );

    let single = strings(&["crane"]);
    let no_info = score("audio", "crane").unwrap();
    assert_eq!(
        score_guess_skill("audio", no_info, &single, "crane"),
        Some(0)
    );
}

#[test]
fn wordlebot_skill_helper_agrees_with_played_guess_scoring() {
    let candidates = official_answers().to_vec();
    let played = score_guess("crane", &candidates).unwrap();
    let largest = played
        .buckets
        .iter()
        .max_by_key(|(_, count)| *count)
        .map(|(pattern, _)| *pattern)
        .unwrap();
    let best = cached_guess(BookUniverse::Answers, "crane", &[]).unwrap();
    let full = score_played_guess("crane", &[], "crane", largest).unwrap();
    assert_eq!(
        score_guess_skill("crane", largest, &candidates, best),
        Some(full.skill)
    );
    assert_eq!(full.skill, 99);
}

#[test]
fn opening_book_lookup_is_case_insensitive_and_respects_limits() {
    let pattern = score("crane", "slate").unwrap();
    let history = [("CRANE", pattern)];
    assert_eq!(
        cached_guess(BookUniverse::Answers, "CRANE", &history),
        cached_guess(BookUniverse::Answers, "crane", &[("crane", pattern)])
    );
    assert!(cached_recommendations(BookUniverse::Answers, "crane", &history, 0).is_empty());
    let one = cached_recommendations(BookUniverse::Answers, "crane", &history, 1);
    assert_eq!(one.len(), 1);
    let many = cached_recommendations(BookUniverse::Answers, "crane", &history, 99);
    assert_eq!(many.len(), 2);
    assert_eq!(one[0], many[0]);
    assert_eq!(
        cached_guess(BookUniverse::Answers, "crane", &[]),
        Some("crane")
    );

    assert_eq!(starter_ranking("CRANE"), starter_ranking("crane"));
    assert!(starter_ranking("crane").is_some());
    assert!(starter_ranking("zzzzz").is_none());
}

#[test]
fn score_played_guess_rejects_bad_shapes_and_unknown_patterns() {
    let pattern = score("crane", "slate").unwrap();
    assert!(score_played_guess(
        "crane",
        &[],
        "crane",
        Pattern::from_symbols("GGGG").unwrap()
    )
    .is_none());
    assert!(score_played_guess("crane", &[], "cr4ne", pattern).is_none());
    assert!(score_played_guess(
        "crane",
        &[],
        "crane",
        Pattern::from_symbols("GGGGY").unwrap()
    )
    .is_none());
    assert!(score_played_guess(
        "crane",
        &[("crane", Pattern::from_symbols("GGGG").unwrap())],
        "crane",
        score("crane", "crane").unwrap()
    )
    .is_none());
    assert!(score_played_guess("crane", &[], "crane", score("crane", "crane").unwrap()).is_some());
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
