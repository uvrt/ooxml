//! Owns: a deck's problems in the session's one shape (`ooxml_tools::problems`): each
//! problem `ooxml_slides::validate` finds, its detail the element it concerns and its words
//! the message. A deck has no warnings: each is a problem.
//!
//! A version's problems against those the deck opened with ([`validation`]), one home for
//! the checks, `check` and the save gate.
//!
//! Must not: find problems (`ooxml_slides::validate` does).

use ooxml_slides::validate::{PackageProblem, Validator};
use ooxml_slides::Deck;
use ooxml_tools::problems::{Problem, Severity, Validation};
use std::collections::HashSet;

/// `found` in the session's shape.
#[must_use]
pub fn problem(found: &PackageProblem) -> Problem {
    Problem {
        code: found.code.to_owned(),
        part: found.part.clone(),
        element: found.detail.clone(),
        message: found.to_string(),
        severity: Severity::Problem,
    }
}

/// `deck`'s problems now (`ooxml_slides::validate`, 0.1's `validate.check()`), and those
/// against `baseline`, the problems it opened with (0.1's `validate_delta`: the save gate's
/// comparison).
#[must_use]
pub fn validation(deck: &Deck, baseline: &[Problem]) -> (Vec<Problem>, Validation) {
    validation_by(&Validator::default(), deck, baseline)
}

/// [`validation`], the problems found by `validator`, which keeps what it found of the
/// deck's versions before (an open deck's).
#[must_use]
pub fn validation_by(validator: &Validator, deck: &Deck, baseline: &[Problem]) -> (Vec<Problem>, Validation) {
    let now: Vec<Problem> = validator.check(deck).iter().map(problem).collect();
    let before: HashSet<&Problem> = baseline.iter().collect();
    let after: HashSet<&Problem> = now.iter().collect();
    let delta = Validation {
        new: now.iter().filter(|p| !before.contains(p)).cloned().collect(),
        fixed: baseline.iter().filter(|p| !after.contains(p)).cloned().collect(),
        baseline: baseline.len(),
    };
    (now, delta)
}
