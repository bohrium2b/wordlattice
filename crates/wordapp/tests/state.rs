use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use wordapp::state::{DictionaryChoice, PuzzleData, ThemeMode};
use wordcore::constraints::GuessFeedback;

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
