//! Owns: a collision the call's own reply tells in another way ([`Told`]), left out of that reply's
//! checks.
//!
//! Must not: outlive the call: each reply hands its own ([`super::Minimums::told`]), `check` none.

use super::Measured;
use ooxml_slides_layout::checks::{Overlap, Problem};
use serde_json::Value;

/// Two shapes, by address, whose collision the reply tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// The text that runs out.
    pub text: String,
    /// What it runs out of, or over.
    pub other: String,
    /// Whether that is a text it lies over; else a form whose edge it passes.
    pub over_text: bool,
}

impl Told {
    fn is(&self, detail: Overlap, a: &Value, b: &Value) -> bool {
        let kind = match detail {
            Overlap::Text | Overlap::Hidden => self.over_text,
            Overlap::Line | Overlap::Edge | Overlap::Past => !self.over_text,
            Overlap::Placeholder | Overlap::Box => false,
        };
        kind && (*a == self.text && *b == self.other || *a == self.other && *b == self.text)
    }
}

impl Measured {
    /// This without the collisions in `told`.
    pub(super) fn leave_out(&mut self, told: &[Told]) {
        if told.is_empty() {
            return;
        }
        let mut problems = std::mem::take(&mut self.report.problems);
        problems.retain(|problem| {
            let Problem::Overlap {
                detail, shape, other, ..
            } = problem
            else {
                return true;
            };
            let (a, b) = (self.id(shape), self.id(other));
            !told.iter().any(|t| t.is(*detail, &a, &b))
        });
        self.report.problems = problems;
    }
}
