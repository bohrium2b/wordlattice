//! Word-list loading and the bundled official Wordle lists.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use crate::wordle::MAX_WORD_LEN;

const WORDLE_GUESSES: &str = include_str!("../../../assets/words/wordle_guesses.txt");
const WORDLE_ANSWERS: &str = include_str!("../../../assets/words/wordle_answers.txt");

static OFFICIAL_GUESSES: LazyLock<Vec<String>> =
    LazyLock::new(|| parse_words(WORDLE_GUESSES, Some(5)).words);
static OFFICIAL_ANSWERS: LazyLock<Vec<String>> =
    LazyLock::new(|| parse_words(WORDLE_ANSWERS, Some(5)).words);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedWords {
    pub words: Vec<String>,
    pub rejected: Vec<String>,
}

/// Normalize a plain-text word list: trim, lowercase, de-duplicate, and sort.
///
/// Blank lines and `#` comments are ignored. With `word_len`, only words of that
/// length are accepted. Invalid entries are returned in `rejected` for display.
pub fn parse_words(text: &str, word_len: Option<usize>) -> ParsedWords {
    let mut accepted = BTreeSet::new();
    let mut rejected = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let normalized = line.to_ascii_lowercase();
        let valid_characters = normalized.bytes().all(|byte| byte.is_ascii_lowercase());
        let valid_length = !normalized.is_empty()
            && normalized.len() <= MAX_WORD_LEN
            && word_len.is_none_or(|length| normalized.len() == length);

        if valid_characters && valid_length {
            accepted.insert(normalized);
        } else {
            rejected.push(line.to_owned());
        }
    }

    ParsedWords {
        words: accepted.into_iter().collect(),
        rejected,
    }
}

/// The 14,855 accepted guesses in the official Wordle guess list.
pub fn official_guesses() -> &'static [String] {
    &OFFICIAL_GUESSES
}

/// The 2,015 distinct answers in the official Wordle solution sequence.
pub fn official_answers() -> &'static [String] {
    &OFFICIAL_ANSWERS
}
