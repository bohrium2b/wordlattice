//! Serializable puzzle state, share codes, and small platform-neutral helpers.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use wordcore::clues::{parse_masks, LetterClue};
use wordcore::constraints::GuessFeedback;
use wordcore::wordle::MAX_WORD_LEN;

pub const MIN_WORD_LEN: usize = 3;
pub const MAX_UI_WORD_LEN: usize = 10;
const SHARE_VERSION: u8 = 1;
const MAX_SHARE_CODE_LEN: usize = 32_768;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictionaryChoice {
    #[default]
    Answers,
    Guesses,
    /// Accepted guesses ordered and weighted by English corpus frequency.
    Likely,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuzzleData {
    pub len: usize,
    pub clues: Vec<LetterClue>,
    pub guesses: Vec<GuessFeedback>,
    #[serde(default)]
    pub dictionary: DictionaryChoice,
    #[serde(default)]
    pub custom_words: Vec<String>,
    #[serde(default)]
    pub remaining_only: bool,
    #[serde(default)]
    pub theme: ThemeMode,
}

impl Default for PuzzleData {
    fn default() -> Self {
        Self {
            len: 5,
            clues: Vec::new(),
            guesses: Vec::new(),
            dictionary: DictionaryChoice::Answers,
            custom_words: Vec::new(),
            remaining_only: false,
            theme: ThemeMode::Light,
        }
    }
}

impl PuzzleData {
    pub fn example() -> Self {
        let clues =
            parse_masks("_R___\nO_OOO\nM__MM\nV_V_V\n").expect("the bundled VROOM masks are valid");
        Self {
            clues,
            ..Self::default()
        }
    }

    pub fn clear_inputs(&mut self) {
        self.clues.clear();
        self.guesses.clear();
    }

    /// Encode the clues and feedback into a compact code. Custom words and theme stay local.
    pub fn share_code(&self) -> String {
        let dictionary = match self.dictionary {
            DictionaryChoice::Custom => DictionaryChoice::Answers,
            other => other,
        };
        let payload = SharePayload {
            version: SHARE_VERSION,
            len: self.len,
            clues: self.clues.clone(),
            guesses: self.guesses.clone(),
            dictionary,
        };
        let json = serde_json::to_vec(&payload).expect("share payload is serializable");
        URL_SAFE_NO_PAD.encode(json)
    }

    /// Decode a share code. The result has no custom words and the default theme.
    pub fn from_share_code(code: &str) -> Result<Self, String> {
        let code = code.trim();
        if code.is_empty() {
            return Err("Enter a share code first.".to_owned());
        }
        if code.len() > MAX_SHARE_CODE_LEN {
            return Err("That share code is too long to be a Word Lattice puzzle.".to_owned());
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(code)
            .map_err(|_| "That is not a valid Word Lattice share code.".to_owned())?;
        let payload: SharePayload = serde_json::from_slice(&bytes)
            .map_err(|_| "That share code does not contain a readable puzzle.".to_owned())?;
        if payload.version != SHARE_VERSION {
            return Err(format!(
                "This share code uses format {}; this app understands format {SHARE_VERSION}.",
                payload.version
            ));
        }
        if payload.len == 0 || payload.len > MAX_WORD_LEN {
            return Err("The share code has an unsupported word length.".to_owned());
        }
        validate_structure(payload.len, &payload.clues, &payload.guesses)?;
        let dictionary = match payload.dictionary {
            DictionaryChoice::Guesses => DictionaryChoice::Guesses,
            DictionaryChoice::Likely => DictionaryChoice::Likely,
            _ => DictionaryChoice::Answers,
        };
        Ok(Self {
            len: payload.len,
            clues: payload.clues,
            guesses: payload.guesses,
            dictionary,
            custom_words: Vec::new(),
            remaining_only: false,
            theme: ThemeMode::default(),
        })
    }

    pub fn guesses_for_constraints(&self) -> Vec<GuessFeedback> {
        self.guesses
            .iter()
            .filter(|guess| guess.guess.len() == self.len && guess.pattern.len() == self.len)
            .cloned()
            .collect()
    }
}

#[derive(Serialize, Deserialize)]
struct SharePayload {
    version: u8,
    len: usize,
    clues: Vec<LetterClue>,
    guesses: Vec<GuessFeedback>,
    dictionary: DictionaryChoice,
}

fn validate_structure(
    len: usize,
    clues: &[LetterClue],
    guesses: &[GuessFeedback],
) -> Result<(), String> {
    let mut seen_letters = [false; 26];
    for clue in clues {
        if !clue.letter.is_ascii_lowercase() {
            return Err("The share code contains an invalid letter clue.".to_owned());
        }
        let index = (clue.letter - b'a') as usize;
        if seen_letters[index] {
            return Err("The share code contains the same letter clue twice.".to_owned());
        }
        seen_letters[index] = true;
    }
    for guess in guesses {
        if guess.guess.len() != len
            || guess.pattern.len() != len
            || !guess.guess.bytes().all(|byte| byte.is_ascii_lowercase())
        {
            return Err(
                "The share code contains feedback that does not match the word length.".to_owned(),
            );
        }
    }
    Ok(())
}

/// Extract a share code from a URL fragment such as `#p=<code>`.
pub fn share_code_from_hash(hash: &str) -> Option<&str> {
    let hash = hash.strip_prefix('#').unwrap_or(hash);
    let rest = hash.strip_prefix("p=")?;
    let code = rest.split('&').next().unwrap_or(rest);
    (!code.is_empty()).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_parser_only_accepts_puzzle_fragments() {
        assert_eq!(share_code_from_hash("#p=abc"), Some("abc"));
        assert_eq!(share_code_from_hash("p=abc&x=1"), Some("abc"));
        assert_eq!(share_code_from_hash("p=abc&theme=dark"), Some("abc"));
        assert_eq!(share_code_from_hash("#p=abc&x=1"), Some("abc"));
        assert_eq!(share_code_from_hash("#theme=dark"), None);
        assert_eq!(share_code_from_hash("#p="), None);
        assert_eq!(share_code_from_hash("#p=&x=1"), None);
        assert_eq!(share_code_from_hash(""), None);
        assert_eq!(share_code_from_hash("#xp=abc"), None);
    }

    #[test]
    fn theme_mode_toggles_between_light_and_dark() {
        assert_eq!(ThemeMode::default(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggled(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.toggled(), ThemeMode::Light);
    }
}
