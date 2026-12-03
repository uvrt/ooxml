//! Owns: a declared column's cleaning rules ([`Rules`], compiled from a field's [`Clean`])
//! and their application to one cell's text ([`Rules::read`]): xlsx-agent 0.1.43's
//! `clean.py` -- strip a leading pattern seen within [`LABEL_WINDOW`] characters, extract a
//! pattern's one group (after declared labels, or at the label the pattern begins with),
//! split into items, collapse white space -- and the words of its warnings
//! ([`unmatched_warning`]).
//!
//! Patterns are compiled with the `regex` crate, in linear time (user decisions 2026-12-02,
//! `regex-without-lookaround-2026-12-02` and `regex-linear-2026-12-02`): lookaround is
//! refused, backreferences and conditional groups stay refused as 0.1 refused them, and 0.1's
//! cost refusals are dropped. A Python pattern is read with Python's meaning where the two
//! syntaxes differ ([`pattern::python`]: `$`, `\Z`, a class's `[`, `&` and `~`).
//!
//! Must not: read a cell or a workbook (the reader hands each text here), or redact
//! ([`crate::redact`] compiles its patterns with [`pattern::compile`]).

mod labels;
pub(crate) mod pattern;

use crate::config::{is_space, words, Clean, CleanOn};
use labels::Labels;
use regex::{Captures, Regex};

/// How far into a text a `strip` pattern looks, in characters.
pub const LABEL_WINDOW: usize = 256;
/// How far from the end of a text an `extract` is tried, in characters.
pub const EXTRACT_WINDOW: usize = 256;
/// How far an `extract` after a label reads, in characters.
pub const EXTRACT_REACH: usize = 2 * EXTRACT_WINDOW;
/// The issue of a cell that holds an extract's label but no value its pattern found.
pub const UNMATCHED: &str = "extract_unmatched";

/// A rule refused: `code` (`bad_pattern`) and `key`, the rule at fault (`strip`,
/// `extract`); the message names the rule, never a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError {
    /// Why.
    pub code: &'static str,
    /// The rule.
    pub key: &'static str,
    /// The refusal's words.
    pub message: String,
}

/// What a column's rules made of a text: nothing (`None`), text, or items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cleaned {
    /// One text.
    Text(String),
    /// A list's items (`split`).
    List(Vec<String>),
}

/// What [`Rules::read`] gives: the value (`None` when nothing is left), whether a rule
/// changed the text, and whether the text holds the extract's label although the pattern
/// found no value ([`UNMATCHED`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The cleaned value.
    pub value: Option<Cleaned>,
    /// Whether a rule changed it (a one-item list of the text as it was is no change).
    pub changed: bool,
    /// Whether the label was there and the value was not.
    pub unmatched: bool,
}

/// A column's rules, compiled.
#[derive(Debug, Clone)]
pub struct Rules {
    strip: Option<Regex>,
    extract: Option<Regex>,
    /// The labels a value follows.
    after: Option<Labels>,
    /// The label `extract` begins with, found anywhere.
    label: Option<Labels>,
    split: Option<String>,
    collapse_space: bool,
    /// Which cells the rules read.
    pub on: CleanOn,
}

impl Rules {
    /// `clean` compiled.
    ///
    /// # Errors
    /// `bad_pattern`: a pattern that does not compile, uses lookaround, a backreference or
    /// a conditional group, or (`extract`) has not exactly one capture group.
    pub fn compile(clean: &Clean) -> Result<Rules, RuleError> {
        let strip = clean
            .strip
            .as_deref()
            .map(|p| pattern::compile(p, "strip"))
            .transpose()?;
        let extract = clean
            .extract
            .as_deref()
            .map(|p| pattern::compile(p, "extract"))
            .transpose()?;
        if let Some(compiled) = &extract {
            let groups = compiled.captures_len() - 1;
            if groups != 1 {
                return Err(RuleError {
                    code: "bad_pattern",
                    key: "extract",
                    message: format!(
                        "an extract pattern has one capture group, the text it gives (this one has {groups}): \
                         Status:\\s*(\\S.*)$; write (?:...) for a group that only groups"
                    ),
                });
            }
        }
        let after = (!clean.after.is_empty()).then(|| Labels::new(&clean.after, true));
        let label = match (&extract, &after, clean.extract.as_deref()) {
            (Some(_), None, Some(text)) => pattern::label(text),
            _ => None,
        };
        Ok(Rules {
            strip,
            extract,
            after,
            label,
            split: clean.split.clone(),
            collapse_space: clean.collapse_space,
            on: clean.on,
        })
    }

    /// `text` cleaned.
    #[must_use]
    pub fn read(&self, text: &str) -> Outcome {
        let mut out: String = text.to_owned();
        let mut unmatched = false;
        if let Some(strip) = &self.strip {
            let window = &out[..byte_at(&out, LABEL_WINDOW)];
            let cut = anchored(strip, window, 0).map_or(0, |c| c.get(0).map_or(0, |m| m.end()));
            if cut > 0 {
                out = out[cut..].to_owned();
            }
        }
        if let Some(extract) = &self.extract {
            let (found, missing) = self.extracted(extract, &out);
            out = found;
            unmatched = missing;
        }
        if let Some(separator) = &self.split {
            let items: Vec<String> = out
                .split(separator.as_str())
                .map(|piece| {
                    if self.collapse_space {
                        words(piece).join(" ")
                    } else {
                        piece.trim_matches(is_space).to_owned()
                    }
                })
                .filter(|piece| !piece.is_empty())
                .collect();
            let changed = !(items.len() == 1 && items.first().is_some_and(|i| i == text));
            let value = (!items.is_empty()).then_some(Cleaned::List(items));
            return Outcome {
                value,
                changed,
                unmatched,
            };
        }
        if self.collapse_space {
            out = words(&out).join(" ");
        }
        let changed = out != text;
        Outcome {
            value: (!out.is_empty()).then_some(Cleaned::Text(out)),
            changed,
            unmatched,
        }
    }

    /// The text `compiled` captures in `text` (`""`: none), and whether the text held the
    /// label although nothing was captured.
    fn extracted(&self, compiled: &Regex, text: &str) -> (String, bool) {
        if let Some(after) = &self.after {
            let Some((start, end)) = after.last(text) else {
                return (String::new(), false);
            };
            // After the label; then from it, label and all.
            for begin in [end, start] {
                let rest = &text[byte_at(text, begin)..];
                if let Some(found) = within(compiled, rest) {
                    return (group(&found), false);
                }
            }
            return (String::new(), true);
        }
        let length = text.chars().count();
        let from = byte_at(text, length.saturating_sub(EXTRACT_WINDOW));
        if let Some(found) = compiled.captures_at(text, from) {
            return (group(&found), false);
        }
        let Some(label) = &self.label else {
            return (String::new(), false);
        };
        let Some((start, _)) = label.last(text) else {
            return (String::new(), false);
        };
        // Before the window: not tried there yet.
        if length > EXTRACT_WINDOW && start < length - EXTRACT_WINDOW {
            if let Some(found) = anchored(compiled, text, byte_at(text, start)) {
                return (group(&found), false);
            }
        }
        (String::new(), true)
    }
}

/// The byte offset of character `at` of `text` (its length past the end).
fn byte_at(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(i, _)| i)
}

/// A capture's one group, `""` when it took no part.
fn group(found: &Captures<'_>) -> String {
    found.get(1).map_or_else(String::new, |m| m.as_str().to_owned())
}

/// `compiled` matched at byte `at` of `text` (Python's `match(text, at)`): the leftmost
/// match from `at`, when it starts there.
fn anchored<'t>(compiled: &Regex, text: &'t str, at: usize) -> Option<Captures<'t>> {
    compiled
        .captures_at(text, at)
        .filter(|c| c.get(0).is_some_and(|m| m.start() == at))
}

/// `compiled`'s first match in `text` that starts within its first [`EXTRACT_WINDOW`]
/// characters, reading [`EXTRACT_REACH`] characters at most: a match that reaches that far
/// is tried once more, at the same place, on the whole text, and stands or falls by that;
/// where none is found within them, the pattern is tried once on the whole text at its start.
fn within<'t>(compiled: &Regex, text: &'t str) -> Option<Captures<'t>> {
    let length = text.chars().count();
    let reach = length.min(EXTRACT_REACH);
    let end = byte_at(text, reach);
    let Some(found) = compiled.captures(&text[..end]) else {
        return if reach < length {
            anchored(compiled, text, 0)
        } else {
            None
        };
    };
    let whole = found.get(0)?;
    if text[..whole.start()].chars().count() > EXTRACT_WINDOW {
        return None;
    }
    if whole.end() == end && reach < length {
        return anchored(compiled, text, whole.start());
    }
    Some(found)
}

/// The warning a tool's result carries for `count` cells (of `column`, when given) that hold
/// a declared extract's label but no value its pattern found.
#[must_use]
pub fn unmatched_warning(count: usize, first: &str, column: Option<&str>) -> String {
    let place = column.map_or_else(String::new, |c| format!(" of column {c}"));
    format!(
        "{count} cells{place} hold the label of a declared extract, but its pattern found no value after it, so \
         they read blank ({UNMATCHED}, first {first}): the pattern does not fit how the value is written there; \
         xlsx_read {first} with cells_only shows the text as stored"
    )
}

#[cfg(test)]
mod tests;
