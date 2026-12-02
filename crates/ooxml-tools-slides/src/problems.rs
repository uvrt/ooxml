//! Owns: a deck's problems in the session's one shape (`ooxml_tools::problems`): each
//! problem `ooxml_slides::validate` finds, its detail the element it concerns and its words
//! the message. A deck has no warnings: each is a problem.
//!
//! Must not: find problems (`ooxml_slides::validate` does).

use ooxml_slides::validate::PackageProblem;
use ooxml_tools::problems::{Problem, Severity};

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
