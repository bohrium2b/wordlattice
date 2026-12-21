//! Constraint and suggestion engine for Word Lattice.
//!
//! Letter-location clues and Wordle feedback both lower into one [`constraints::Constraints`]
//! model. The solver filters a word list against that model and ranks guesses by how well
//! they partition the remaining answers.

pub mod book;
pub mod clues;
pub mod constraints;
pub mod dictionary;
pub mod frequency;
mod ranking;
pub mod solver;
pub mod wordle;
