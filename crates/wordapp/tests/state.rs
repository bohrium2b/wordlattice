use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use wordapp::state::{DictionaryChoice, PuzzleData, ThemeMode};
use wordcore::clues::{LetterClue, Presence};
use wordcore::constraints::GuessFeedback;
use wordcore::wordle::Pattern;

fn shared_example() -> PuzzleData {
    let mut data = PuzzleData::example();
    data.guesses
        .push(GuessFeedback::from_symbols("vroom", "GGGGG").unwrap());
    data.dictionary = DictionaryChoice::Guesses;
    data
}

#[test]
fn share_codes_round_trip_clues_feedback_and_dictionary() {
    let data = shared_example();
    let code = data.share_code();
    let decoded = PuzzleData::from_share_code(&code).unwrap();

    assert_eq!(decoded.len, data.len);
    assert_eq!(decoded.clues, data.clues);
    assert_eq!(decoded.guesses, data.guesses);
    assert_eq!(decoded.dictionary, data.dictionary);
    assert!(!code.contains(' ') && !code.contains('='));
}

#[test]
fn share_codes_round_trip_likely_dictionary() {
    let mut data = shared_example();
    data.dictionary = DictionaryChoice::Likely;
    let decoded = PuzzleData::from_share_code(&data.share_code()).unwrap();
    assert_eq!(decoded.dictionary, DictionaryChoice::Likely);
}

#[test]
fn likely_dictionary_preserves_data_and_clears_only_inputs() {
    let mut data = shared_example();
    data.dictionary = DictionaryChoice::Likely;
    let decoded = PuzzleData::from_share_code(&data.share_code()).unwrap();
    assert_eq!(decoded.dictionary, DictionaryChoice::Likely);
    assert_eq!(decoded.clues, data.clues);
    assert_eq!(decoded.guesses, data.guesses);

    data.clear_inputs();
    assert_eq!(data.dictionary, DictionaryChoice::Likely);
    assert!(data.clues.is_empty());
    assert!(data.guesses.is_empty());
}

#[test]
fn share_codes_accept_reasonable_whitespace() {
    let code = shared_example().share_code();
    let decoded = PuzzleData::from_share_code(&format!("  {code}\n")).unwrap();
    assert_eq!(decoded.clues.len(), 4);
}

#[test]
fn share_codes_do_not_leak_custom_words_or_theme() {
    let mut data = shared_example();
    data.dictionary = DictionaryChoice::Custom;
    data.custom_words = vec!["vroom".to_owned()];
    data.theme = ThemeMode::Dark;

    let decoded = PuzzleData::from_share_code(&data.share_code()).unwrap();

    assert_eq!(decoded.dictionary, DictionaryChoice::Answers);
    assert!(decoded.custom_words.is_empty());
    assert_eq!(decoded.theme, ThemeMode::Light);
}

#[test]
fn malformed_or_unsupported_share_codes_are_rejected() {
    assert!(PuzzleData::from_share_code("").is_err());
    assert!(PuzzleData::from_share_code("not a code!").is_err());
    assert!(PuzzleData::from_share_code("e30")
        .unwrap_err()
        .contains("readable"));

    let unsupported = URL_SAFE_NO_PAD
        .encode(br#"{"version":99,"len":5,"clues":[],"guesses":[],"dictionary":"answers"}"#);
    let error = PuzzleData::from_share_code(&unsupported).unwrap_err();
    assert!(error.contains("format 99"), "{error}");
}

#[test]
fn share_codes_reject_structurally_invalid_feedback() {
    let mut data = shared_example();
    data.guesses[0].pattern = wordcore::wordle::Pattern::from_symbols("GGGG").unwrap();
    let error = PuzzleData::from_share_code(&data.share_code()).unwrap_err();
    assert!(error.contains("word length"), "{error}");
}

#[test]
fn share_codes_reject_duplicate_letter_clues() {
    let mut data = shared_example();
    data.clues.push(data.clues[0].clone());
    let error = PuzzleData::from_share_code(&data.share_code()).unwrap_err();
    assert!(error.contains("twice"), "{error}");
}

#[test]
fn share_codes_reject_unsupported_word_lengths() {
    for len in [0, 16] {
        let mut data = shared_example();
        data.len = len;
        let error = PuzzleData::from_share_code(&data.share_code()).unwrap_err();
        assert!(error.contains("unsupported word length"), "{error}");
    }

    let mut data = shared_example();
    data.len = 15;
    data.clues.clear();
    data.guesses.clear();
    let decoded = PuzzleData::from_share_code(&data.share_code()).unwrap();
    assert_eq!(decoded.len, 15);
}

#[test]
fn share_codes_reject_oversized_and_malformed_codes() {
    let long = "a".repeat(32_769);
    let error = PuzzleData::from_share_code(&long).unwrap_err();
    assert!(error.contains("too long"), "{error}");

    let whitespace = format!("  {}\n", shared_example().share_code());
    assert_eq!(
        PuzzleData::from_share_code(&whitespace)
            .unwrap()
            .clues
            .len(),
        4
    );
}

#[test]
fn share_codes_reject_invalid_clues_and_feedback_characters() {
    let mut data = shared_example();
    data.clues = vec![LetterClue {
        letter: b'A',
        allowed: 0b1_1111,
        presence: Presence::Required,
    }];
    let error = PuzzleData::from_share_code(&data.share_code()).unwrap_err();
    assert!(error.contains("invalid letter clue"), "{error}");

    let mut data = shared_example();
    data.guesses = vec![GuessFeedback::new(
        "VROOM",
        Pattern::from_symbols("GGGGG").unwrap(),
    )];
    let error = PuzzleData::from_share_code(&data.share_code()).unwrap_err();
    assert!(error.contains("word length"), "{error}");
}

#[test]
fn share_codes_round_trip_clue_presence() {
    let mut data = shared_example();
    data.clues[0].presence = Presence::ExactlyOnce;
    data.clues[1].presence = Presence::Optional;
    data.clues[2].presence = Presence::Absent;
    let decoded = PuzzleData::from_share_code(&data.share_code()).unwrap();
    assert_eq!(decoded.clues, data.clues);
}

#[test]
fn clear_inputs_removes_clues_and_guesses_only() {
    let mut data = shared_example();
    data.custom_words = vec!["vroom".to_owned()];
    data.remaining_only = true;
    data.clear_inputs();
    assert!(data.clues.is_empty());
    assert!(data.guesses.is_empty());
    assert_eq!(data.custom_words, vec!["vroom".to_owned()]);
    assert!(data.remaining_only);
    assert_eq!(data.dictionary, DictionaryChoice::Guesses);
    assert_eq!(data.len, 5);
}

#[test]
fn guesses_for_constraints_filters_mismatched_lengths() {
    let mut data = shared_example();
    data.guesses.push(GuessFeedback::new(
        "crane",
        Pattern::from_symbols("GGGG").unwrap(),
    ));
    data.guesses.push(GuessFeedback::new(
        "crane",
        Pattern::from_symbols("GGGGGG").unwrap(),
    ));
    let filtered = data.guesses_for_constraints();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].guess, "vroom");

    let empty = PuzzleData::default();
    assert!(empty.guesses_for_constraints().is_empty());
}
