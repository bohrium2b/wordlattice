//! Wordle-style scoring with correct handling of repeated letters.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Longest supported word. Fifteen cells need `3^15` pattern codes, which fit in `u32`.
pub const MAX_WORD_LEN: usize = 15;

pub(crate) const POW3: [u32; MAX_WORD_LEN + 1] = [
    1, 3, 9, 27, 81, 243, 729, 2187, 6561, 19_683, 59_049, 177_147, 531_441, 1_594_323, 4_782_969,
    14_348_907,
];

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Cell {
    Gray = 0,
    Yellow = 1,
    Green = 2,
}

impl Cell {
    pub fn from_symbol(symbol: char) -> Option<Self> {
        match symbol.to_ascii_uppercase() {
            'X' | '.' | '-' => Some(Self::Gray),
            'Y' | '?' => Some(Self::Yellow),
            'G' | '+' => Some(Self::Green),
            _ => None,
        }
    }

    pub fn symbol(self) -> char {
        match self {
            Self::Gray => 'X',
            Self::Yellow => 'Y',
            Self::Green => 'G',
        }
    }

    pub fn from_digit(digit: u32) -> Self {
        match digit {
            1 => Self::Yellow,
            2 => Self::Green,
            _ => Self::Gray,
        }
    }
}

/// A complete feedback pattern. `code` is a base-3 number with the first cell least significant.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pattern {
    code: u32,
    len: u8,
}

impl Pattern {
    pub fn from_symbols(symbols: &str) -> Result<Self, ScoreError> {
        let mut code = 0u32;
        let mut count = 0usize;
        for (index, symbol) in symbols.chars().enumerate() {
            if index >= MAX_WORD_LEN {
                return Err(ScoreError::TooLong(index + 1));
            }
            let cell = Cell::from_symbol(symbol).ok_or(ScoreError::InvalidCharacter(symbol))?;
            code += (cell as u32) * POW3[index];
            count += 1;
        }
        if count == 0 {
            return Err(ScoreError::Empty);
        }
        Ok(Self {
            code,
            len: count as u8,
        })
    }

    pub fn from_cells(cells: &[Cell]) -> Result<Self, ScoreError> {
        if cells.is_empty() {
            return Err(ScoreError::Empty);
        }
        if cells.len() > MAX_WORD_LEN {
            return Err(ScoreError::TooLong(cells.len()));
        }
        let mut code = 0;
        for (index, cell) in cells.iter().enumerate() {
            code += (*cell as u32) * POW3[index];
        }
        Ok(Self {
            code,
            len: cells.len() as u8,
        })
    }

    pub(crate) fn from_code(code: u32, len: usize) -> Self {
        debug_assert!(len <= MAX_WORD_LEN);
        Self {
            code,
            len: len as u8,
        }
    }

    pub fn len(self) -> usize {
        self.len as usize
    }

    pub fn is_empty(self) -> bool {
        self.len == 0
    }

    pub fn code(self) -> u32 {
        self.code
    }

    pub fn get(self, index: usize) -> Cell {
        debug_assert!(index < self.len());
        Cell::from_digit((self.code / POW3[index]) % 3)
    }

    pub fn cells(self) -> Vec<Cell> {
        (0..self.len()).map(|index| self.get(index)).collect()
    }

    pub fn set(&mut self, index: usize, cell: Cell) {
        debug_assert!(index < self.len());
        let old = self.get(index) as u32;
        self.code = self.code - old * POW3[index] + (cell as u32) * POW3[index];
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for index in 0..self.len() {
            write!(f, "{}", self.get(index).symbol())?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScoreError {
    LengthMismatch { guess: usize, answer: usize },
    InvalidCharacter(char),
    Empty,
    TooLong(usize),
}

impl fmt::Display for ScoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LengthMismatch { guess, answer } => {
                write!(f, "guess has {guess} letters but answer has {answer}")
            }
            Self::InvalidCharacter(character) => {
                write!(f, "'{character}' is not a lowercase English letter")
            }
            Self::Empty => write!(f, "a word cannot be empty"),
            Self::TooLong(length) => write!(
                f,
                "words longer than {MAX_WORD_LEN} letters are not supported (got {length})"
            ),
        }
    }
}

impl std::error::Error for ScoreError {}

/// Score a lowercase ASCII guess against a lowercase ASCII answer.
pub fn score(guess: &str, answer: &str) -> Result<Pattern, ScoreError> {
    validate_word(guess)?;
    validate_word(answer)?;
    if guess.len() != answer.len() {
        return Err(ScoreError::LengthMismatch {
            guess: guess.len(),
            answer: answer.len(),
        });
    }
    Ok(score_bytes(guess.as_bytes(), answer.as_bytes()))
}

pub(crate) fn validate_word(word: &str) -> Result<(), ScoreError> {
    if word.is_empty() {
        return Err(ScoreError::Empty);
    }
    if word.len() > MAX_WORD_LEN {
        return Err(ScoreError::TooLong(word.len()));
    }
    if let Some(character) = word
        .chars()
        .find(|character| !character.is_ascii_lowercase())
    {
        return Err(ScoreError::InvalidCharacter(character));
    }
    Ok(())
}

/// Hot-path scoring for pre-validated lowercase words of equal length.
pub(crate) fn score_bytes(guess: &[u8], answer: &[u8]) -> Pattern {
    debug_assert_eq!(guess.len(), answer.len());
    debug_assert!(guess.len() <= MAX_WORD_LEN);

    let mut remaining = [0u8; 26];
    let mut digits = [0u8; MAX_WORD_LEN];

    for index in 0..guess.len() {
        if guess[index] == answer[index] {
            digits[index] = 2;
        } else {
            remaining[(answer[index] - b'a') as usize] += 1;
        }
    }

    let mut code = 0u32;
    for index in 0..guess.len() {
        if digits[index] != 2 {
            let letter = (guess[index] - b'a') as usize;
            if remaining[letter] > 0 {
                remaining[letter] -= 1;
                digits[index] = 1;
            }
        }
        code += (digits[index] as u32) * POW3[index];
    }

    Pattern::from_code(code, guess.len())
}
