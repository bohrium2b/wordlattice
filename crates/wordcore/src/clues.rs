//! Letter-location clue rows, including the `_R___` mask format.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::wordle::MAX_WORD_LEN;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Presence {
    /// The letter must appear at least once, and only in allowed cells.
    Required,
    /// The letter must appear exactly once, in an allowed cell.
    ExactlyOnce,
    /// The letter may appear, but only in allowed cells. It need not appear.
    Optional,
    /// The letter must not appear anywhere.
    Absent,
}

impl Presence {
    pub fn label(self) -> &'static str {
        match self {
            Self::Required => "Must appear",
            Self::ExactlyOnce => "Exactly once",
            Self::Optional => "May appear",
            Self::Absent => "Must not appear",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Required => "At least once; repeats are fine where cells are lit.",
            Self::ExactlyOnce => "Once, in one of the lit cells.",
            Self::Optional => "No promise that it appears, but if it does it stays in lit cells.",
            Self::Absent => "Nowhere in the word.",
        }
    }

    pub fn bounds(self, len: usize) -> (u8, u8) {
        let len = len as u8;
        match self {
            Self::Required => (1, len),
            Self::ExactlyOnce => (1, 1),
            Self::Optional => (0, len),
            Self::Absent => (0, 0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterClue {
    /// Lowercase ASCII letter.
    pub letter: u8,
    /// Bit `i` is set when the letter may occur in cell `i` (zero-based).
    pub allowed: u32,
    pub presence: Presence,
}

impl LetterClue {
    /// A required-letter row with every cell lit. Callers toggle cells off as needed.
    pub fn new(letter: u8, len: usize) -> Self {
        Self {
            letter: letter.to_ascii_lowercase(),
            allowed: full_mask(len),
            presence: Presence::Required,
        }
    }

    /// Parse one non-blank mask such as `O_OOO`. Non-underscore cells are the allowed cells.
    pub fn from_mask(mask: &str) -> Result<Self, ClueError> {
        let chars: Vec<char> = mask.chars().collect();
        if chars.is_empty() {
            return Err(ClueError::new("The mask is empty."));
        }
        if chars.len() > MAX_WORD_LEN {
            return Err(ClueError::new(format!(
                "Masks longer than {MAX_WORD_LEN} cells are not supported."
            )));
        }

        let mut letter = None;
        let mut allowed = 0u32;
        for (index, character) in chars.into_iter().enumerate() {
            if character == '_' {
                continue;
            }
            if !character.is_ascii_alphabetic() {
                return Err(ClueError::new(format!(
                    "'{character}' is not a letter or an underscore."
                )));
            }
            let lower = character.to_ascii_lowercase() as u8;
            match letter {
                None => letter = Some(lower),
                Some(existing) if existing != lower => {
                    return Err(ClueError::new(
                        "A mask must contain only one letter; each row describes one letter.",
                    ));
                }
                Some(_) => {}
            }
            allowed |= 1 << index;
        }

        let letter = letter.ok_or_else(|| {
            ClueError::new("A mask needs at least one letter; blank rows are ignored.")
        })?;

        Ok(Self {
            letter,
            allowed,
            presence: Presence::Required,
        })
    }

    pub fn mask_string(&self, len: usize) -> String {
        let letter = char::from(self.letter.to_ascii_uppercase());
        (0..len)
            .map(|index| {
                if self.allowed & (1 << index) != 0 {
                    letter
                } else {
                    '_'
                }
            })
            .collect()
    }

    pub fn is_allowed(&self, position: usize) -> bool {
        self.allowed & (1 << position) != 0
    }

    pub fn set_allowed(&mut self, position: usize, allowed: bool) {
        if allowed {
            self.allowed |= 1 << position;
        } else {
            self.allowed &= !(1 << position);
        }
    }

    pub fn allowed_positions(&self, len: usize) -> Vec<usize> {
        (0..len)
            .filter(|position| self.is_allowed(*position))
            .collect()
    }

    pub fn display_letter(&self) -> char {
        char::from(self.letter.to_ascii_uppercase())
    }
}

/// Parse a block of masks. Blank lines and all-underscore rows are ignored.
pub fn parse_masks(text: &str) -> Result<Vec<LetterClue>, ClueError> {
    let mut clues = Vec::new();
    let mut expected_len = None;

    for (line_index, raw_line) in text.lines().enumerate() {
        let line_number = line_index + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.chars().all(|character| character == '_') {
            continue;
        }

        let clue = LetterClue::from_mask(line)
            .map_err(|error| ClueError::new(format!("Line {line_number}: {error}")))?;
        let line_len = line.chars().count();
        match expected_len {
            None => expected_len = Some(line_len),
            Some(length) if length != line_len => {
                return Err(ClueError::new(format!(
                    "Line {line_number}: All clue masks must have the same length (expected {length}, found {line_len})."
                )));
            }
            Some(_) => {}
        }

        if let Some(duplicate) = clues
            .iter()
            .find(|existing: &&LetterClue| existing.letter == clue.letter)
        {
            return Err(ClueError::new(format!(
                "Line {line_number}: Letter {} appears more than once in the masks.",
                char::from(duplicate.letter.to_ascii_uppercase())
            )));
        }
        clues.push(clue);
    }

    Ok(clues)
}

pub fn full_mask(len: usize) -> u32 {
    if len >= 32 {
        u32::MAX
    } else {
        (1u32 << len) - 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClueError {
    message: String,
}

impl ClueError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ClueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ClueError {}
