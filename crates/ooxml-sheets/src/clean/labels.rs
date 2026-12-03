//! Owns: label texts found in a cell by their last occurrence (0.1's `Labels`): a plain
//! search, never a pattern of the caller's; in any case where they fold.
//!
//! Must not: match a pattern of the caller's.

use ooxml_base::pystr::casefold;
use regex::RegexBuilder;

/// Label texts, found by their last occurrence: the one that ends last, the longest where
/// two do (`Review state` rather than `state`). `folds`: in any case -- the text and the
/// labels compared case-folded; where folding would change the text's length (`ß` to `ss`),
/// lower-cased; where that would too, by a case-insensitive search of the text read
/// backwards.
#[derive(Debug, Clone)]
pub(crate) struct Labels {
    /// The labels, each once, the longest first.
    longest: Vec<String>,
    folds: bool,
    /// The labels written backwards, one alternation.
    reversed: Option<regex::Regex>,
}

impl Labels {
    pub(crate) fn new(texts: &[String], folds: bool) -> Labels {
        let mut longest: Vec<String> = Vec::new();
        for text in texts {
            if !longest.contains(text) {
                longest.push(text.clone());
            }
        }
        // Python's sorted(..., reverse=True) keeps equal lengths in their order.
        longest.sort_by_key(|t| std::cmp::Reverse(t.chars().count()));
        let pattern = longest
            .iter()
            .map(|t| regex::escape(&t.chars().rev().collect::<String>()))
            .collect::<Vec<_>>()
            .join("|");
        let reversed = RegexBuilder::new(&pattern).case_insensitive(folds).build().ok();
        Labels {
            longest,
            folds,
            reversed,
        }
    }

    /// The labels, each once, the longest first.
    #[cfg(test)]
    pub(crate) fn texts(&self) -> &[String] {
        &self.longest
    }

    /// Whether they are found in any case.
    #[cfg(test)]
    pub(crate) fn folds(&self) -> bool {
        self.folds
    }

    /// Where the last occurrence of any label in `text` starts and ends, in characters.
    pub(crate) fn last(&self, text: &str) -> Option<(usize, usize)> {
        if !self.folds {
            return last_of(text, &self.longest);
        }
        let length = text.chars().count();
        let folds: [fn(&str) -> String; 2] = [casefold, str::to_lowercase];
        for fold in folds {
            let folded = fold(text);
            if folded.chars().count() == length {
                // One character for one: the places are the text's.
                let labels: Vec<String> = self.longest.iter().map(|l| fold(l)).collect();
                return last_of(&folded, &labels);
            }
        }
        // A character folding to two (İ).
        let backwards: String = text.chars().rev().collect();
        let found = self.reversed.as_ref()?.find(&backwards)?;
        let start = backwards[..found.start()].chars().count();
        let end = start + found.as_str().chars().count();
        Some((length - end, length - start))
    }
}

/// The start and end, in characters, of the label occurrence in `text` that ends last (the
/// first of `labels`, the longest, where two end alike).
fn last_of(text: &str, labels: &[String]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for label in labels {
        if let Some(at) = text.rfind(label.as_str()) {
            let start = text[..at].chars().count();
            let end = start + label.chars().count();
            if best.is_none_or(|(_, e)| end > e) {
                best = Some((start, end));
            }
        }
    }
    best
}
