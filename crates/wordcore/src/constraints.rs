//! A single constraint model shared by letter clues and Wordle feedback.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::clues::{full_mask, LetterClue};
use crate::wordle::{Cell, Pattern, MAX_WORD_LEN};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterRule {
    pub letter: u8,
    /// Every occurrence of this letter must lie inside this mask.
    pub allowed: u32,
    pub min: u8,
    pub max: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuessFeedback {
    pub guess: String,
    pub pattern: Pattern,
}

impl GuessFeedback {
    pub fn new(guess: impl Into<String>, pattern: Pattern) -> Self {
        Self {
            guess: guess.into(),
            pattern,
        }
    }

    pub fn from_symbols(guess: &str, symbols: &str) -> Result<Self, FeedbackError> {
        if guess.is_empty() || !guess.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err(FeedbackError::new(
                "A guess must contain lowercase English letters only.",
            ));
        }
        if guess.len() > MAX_WORD_LEN {
            return Err(FeedbackError::new(format!(
                "Words longer than {MAX_WORD_LEN} letters are not supported."
            )));
        }
        let pattern = Pattern::from_symbols(symbols)
            .map_err(|error| FeedbackError::new(error.to_string()))?;
        if guess.len() != pattern.len() {
            return Err(FeedbackError::new(format!(
                "The guess has {} letters but the feedback paints {} cells.",
                guess.len(),
                pattern.len()
            )));
        }
        Ok(Self::new(guess, pattern))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Constraints {
    len: usize,
    rules: Vec<LetterRule>,
    fixed: Vec<Option<u8>>,
    issues: Vec<String>,
}

impl Constraints {
    pub fn build(len: usize, clues: &[LetterClue], guesses: &[GuessFeedback]) -> Self {
        if len == 0 || len > MAX_WORD_LEN {
            return Self {
                len,
                rules: Vec::new(),
                fixed: Vec::new(),
                issues: vec![format!(
                    "Words must have between 1 and {MAX_WORD_LEN} letters."
                )],
            };
        }

        let all_mask = full_mask(len);
        let mut rules: Vec<LetterRule> = (0..26)
            .map(|letter| LetterRule {
                letter: b'a' + letter,
                allowed: all_mask,
                min: 0,
                max: len as u8,
            })
            .collect();
        let mut fixed = vec![None; len];
        let mut issues = Vec::new();

        for clue in clues {
            let Some(index) = letter_index(clue.letter) else {
                issues.push(format!(
                    "'{}' is not a lowercase English letter.",
                    char::from(clue.letter)
                ));
                continue;
            };
            let allowed = clue.allowed & all_mask;
            let (min, max) = clue.presence.bounds(len);
            let rule = &mut rules[index];
            rule.allowed &= allowed;
            rule.min = rule.min.max(min);
            rule.max = rule.max.min(max);
        }

        for feedback in guesses {
            apply_feedback(len, all_mask, feedback, &mut rules, &mut fixed, &mut issues);
        }

        validate(len, all_mask, &rules, &fixed, &mut issues);

        Self {
            len,
            rules,
            fixed,
            issues,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn issues(&self) -> &[String] {
        &self.issues
    }

    pub fn is_possible(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn rule(&self, letter: u8) -> Option<&LetterRule> {
        letter_index(letter).and_then(|index| self.rules.get(index))
    }

    pub fn fixed_letter(&self, position: usize) -> Option<u8> {
        self.fixed.get(position).copied().flatten()
    }

    pub fn matches(&self, word: &str) -> bool {
        if !self.issues.is_empty() || word.len() != self.len || self.rules.len() != 26 {
            return false;
        }
        let bytes = word.as_bytes();
        let mut counts = [0u8; 26];

        for (position, byte) in bytes.iter().enumerate() {
            let Some(index) = letter_index(*byte) else {
                return false;
            };
            if self.fixed[position].is_some_and(|fixed| fixed != *byte) {
                return false;
            }
            let rule = &self.rules[index];
            if rule.allowed & (1 << position) == 0 {
                return false;
            }
            counts[index] += 1;
            if counts[index] > rule.max {
                return false;
            }
        }

        self.rules
            .iter()
            .enumerate()
            .all(|(index, rule)| counts[index] >= rule.min)
    }
}

fn letter_index(letter: u8) -> Option<usize> {
    letter
        .is_ascii_lowercase()
        .then(|| (letter - b'a') as usize)
}

/// Translate one scored guess into per-letter rules and fixed cells.
fn apply_feedback(
    len: usize,
    all_mask: u32,
    feedback: &GuessFeedback,
    rules: &mut [LetterRule],
    fixed: &mut [Option<u8>],
    issues: &mut Vec<String>,
) {
    let guess = feedback.guess.as_bytes();
    if guess.len() != len || !guess.iter().all(|byte| byte.is_ascii_lowercase()) {
        issues.push(format!(
            "\"{}\" is not a {len}-letter lowercase guess.",
            feedback.guess
        ));
        return;
    }
    if feedback.pattern.len() != len {
        issues.push(format!(
            "The feedback for \"{}\" paints {} cells, not {len}.",
            feedback.guess,
            feedback.pattern.len()
        ));
        return;
    }

    for letter in b'a'..=b'z' {
        let mut greens = 0u32;
        let mut yellows = 0u32;
        let mut grays = 0u32;

        for (position, guessed) in guess.iter().enumerate() {
            if *guessed != letter {
                continue;
            }
            match feedback.pattern.get(position) {
                Cell::Green => greens |= 1 << position,
                Cell::Yellow => yellows |= 1 << position,
                Cell::Gray => grays |= 1 << position,
            }
        }

        let matched = greens | yellows;
        if matched == 0 && grays == 0 {
            continue;
        }

        let Some(index) = letter_index(letter) else {
            continue;
        };
        let rule = &mut rules[index];
        let display = char::from(letter.to_ascii_uppercase());

        for (position, slot) in fixed.iter_mut().enumerate().take(len) {
            if greens & (1 << position) == 0 {
                continue;
            }
            match *slot {
                Some(existing) if existing != letter => issues.push(format!(
                    "Cell {} is fixed to both {} and {display}.",
                    position + 1,
                    char::from(existing.to_ascii_uppercase())
                )),
                Some(_) => {}
                None => *slot = Some(letter),
            }
        }

        let required = matched.count_ones() as u8;
        rule.min = rule.min.max(required);
        rule.allowed &= all_mask & !(yellows | grays);
        if grays != 0 {
            rule.max = rule.max.min(required);
        }
    }
}

fn validate(
    len: usize,
    all_mask: u32,
    rules: &[LetterRule],
    fixed: &[Option<u8>],
    issues: &mut Vec<String>,
) {
    for rule in rules {
        let display = char::from(rule.letter.to_ascii_uppercase());
        let allowed_count = (rule.allowed & all_mask).count_ones() as u8;
        let fixed_count = fixed
            .iter()
            .flatten()
            .filter(|letter| **letter == rule.letter)
            .count() as u8;

        if rule.min > rule.max {
            issues.push(format!(
                "{display} needs to appear at least {} time(s), but at most {} time(s) is allowed.",
                rule.min, rule.max
            ));
        }
        if rule.min > allowed_count {
            issues.push(format!(
                "{display} needs to appear at least {} time(s), but only {allowed_count} cell(s) are allowed for it.",
                rule.min
            ));
        }
        if fixed_count > rule.max {
            issues.push(format!(
                "{display} is fixed in {fixed_count} cell(s), but may appear at most {} time(s).",
                rule.max
            ));
        }
    }

    for (position, fixed_letter) in fixed.iter().enumerate() {
        let Some(letter) = fixed_letter else {
            continue;
        };
        let Some(rule) = rules.get(*letter as usize - b'a' as usize) else {
            continue;
        };
        if rule.allowed & (1 << position) == 0 {
            issues.push(format!(
                "{} is fixed in cell {}, but that cell is not allowed for {}.",
                char::from(letter.to_ascii_uppercase()),
                position + 1,
                char::from(letter.to_ascii_uppercase())
            ));
        }
        if position >= len {
            issues.push(format!("Cell {} is outside the word.", position + 1));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedbackError {
    message: String,
}

impl FeedbackError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for FeedbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FeedbackError {}
