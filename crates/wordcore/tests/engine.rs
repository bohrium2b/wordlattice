use wordcore::{
    clues::{parse_masks, LetterClue, Presence},
    constraints::{Constraints, GuessFeedback},
    dictionary::{official_answers, official_guesses, parse_words},
    solver::{filter_words, rank_guesses, score_guess, RankingJob},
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
