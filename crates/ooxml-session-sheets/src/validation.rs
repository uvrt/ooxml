//! Owns: a workbook's validation, as the session's save gate and `check` compare it
//! (xlsx-agent 0.1.43's `FORMAT.problems` and `problem_key`): the structure issues
//! (`ooxml_sheets::structure`, the one home of the 19 codes) of a version against those the
//! workbook opened with, each in the session's one shape ([`Problem`]).
//!
//! What is checked is what 0.1 checked: the workbook-wide parts always, and the cells of the
//! sheets changed since the open, each issue such a sheet had when it was opened not new. The
//! baseline, taken at the open, reads no sheet's cells. `fixed` lists the baseline's issues
//! gone now (decision `xlsx-validation-fixed-2026-12-08`: 0.1 also listed those of a changed
//! sheet's workbook, still there, as fixed).
//!
//! Must not: name a cell's text or a formula (an issue says a code, an address and a part).

use ooxml_session::problems::{Problem, Severity, Validation};
use ooxml_sheets::structure::{issues, Issue};
use ooxml_sheets::{SheetsError, Workbook};
use std::collections::HashSet;

/// The issues `opened` has as it opens: the workbook-wide checks, no sheet's cells.
///
/// # Errors
/// A part's XML or the package's relationships.
pub(crate) fn baseline(opened: &Workbook) -> Result<Vec<Problem>, SheetsError> {
    Ok(issues(opened, Some(&[]))?.iter().map(problem).collect())
}

/// `now`'s issues against `baseline`, those of `opened` (as it opened) on the sheets changed
/// since not new.
///
/// # Errors
/// A part's XML or the package's relationships.
pub(crate) fn validation(opened: &Workbook, baseline: &[Problem], now: &Workbook) -> Result<Validation, SheetsError> {
    let changed: HashSet<String> = now.package().changed_parts(opened.package()).into_iter().collect();
    let sheets: Vec<String> = now
        .sheets()
        .iter()
        .filter_map(|s| s.part.clone())
        .filter(|p| changed.contains(p))
        .collect();
    let found: Vec<Problem> = issues(now, Some(&sheets))?.iter().map(problem).collect();
    let mut known: HashSet<(&str, &str)> = baseline.iter().map(key).collect();
    let before: Vec<Problem> = if sheets.is_empty() {
        Vec::new()
    } else {
        issues(opened, Some(&sheets))?.iter().map(problem).collect()
    };
    known.extend(before.iter().map(key));
    let now_keys: HashSet<(&str, &str)> = found.iter().map(key).collect();
    Ok(Validation {
        new: found.iter().filter(|p| !known.contains(&key(p))).cloned().collect(),
        fixed: baseline
            .iter()
            .filter(|p| !now_keys.contains(&key(p)))
            .cloned()
            .collect(),
        baseline: baseline.len(),
    })
}

/// What the gate compares two problems by (0.1's `problem_key`): the code and the address.
fn key(problem: &Problem) -> (&str, &str) {
    (problem.code.as_str(), problem.element.as_str())
}

/// An issue in the session's shape: its address as the element; in words `[code] address`,
/// and how many times where more than once (decision `xlsx-structure-problem-words-2026-12-08`:
/// 0.1 said its `Problem` dataclass's repr).
fn problem(issue: &Issue) -> Problem {
    let times = if issue.count > 1 {
        format!(" ({} times)", issue.count)
    } else {
        String::new()
    };
    Problem {
        code: issue.code.to_owned(),
        part: issue.part.clone(),
        element: issue.address.clone(),
        message: format!("[{}] {}{times}", issue.code, issue.address),
        severity: Severity::Problem,
    }
}

#[cfg(test)]
mod tests;
