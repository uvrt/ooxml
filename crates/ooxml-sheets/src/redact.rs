//! Owns: the terms an application redacts from a workbook ([`Redaction`]: its declarations'
//! rules, [`Rule`]) and their application to one text ([`Redaction::text`]), as xlsx-agent
//! 0.1.43's `redact.py` applies them: a literal term found case aside, any run of white space
//! in the text standing for a space in the term, inside words unless `whole_words`; a `re:`
//! term a pattern ([`crate::clean`]'s syntax and refusals, and never matching empty text);
//! every match replaced by the rule's `with`; several rules applied in order, each to what the
//! one before left.
//!
//! Patterns are matched in linear time with the `regex` crate over the whole text
//! (`regex-linear-2026-12-02`), so 0.1's windows, which bounded a backtracking search, are
//! not needed: every match 0.1 found is found, a longer one too.
//!
//! The workbook applies a redaction to every text it gives ([`crate::Workbook::with_redaction`]):
//! shared and inline strings, a formula's saved text, a number format's code, an Excel
//! table's column names and sheet names; a formula whose text holds a match is withheld.
//!
//! Must not: tell anyone a text was redacted but by the replacement itself.

use crate::clean::pattern;
use crate::config::words;
use regex::{NoExpand, Regex, RegexBuilder};
use std::borrow::Cow;

/// What a match becomes when `with` is not given.
pub const DEFAULT_WITH: &str = "[redacted]";

/// The prefix of a term that is a regular expression.
pub const REGEX: &str = "re:";

/// Python's `\s` in a literal term's gaps: Unicode white space and `\x1c`..`\x1f`.
const GAPS: &str = r"[\s\x1c-\x1f]+";

/// A term's pattern refused: `bad_pattern` and why. The message never quotes the term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    /// Why (`bad_pattern`).
    pub code: &'static str,
    /// The refusal's words.
    pub message: String,
}

/// A `re:` term's pattern (`text`, without the prefix) compiled as a `clean` rule's is, and
/// refused when it matches empty text.
///
/// # Errors
/// [`PatternError`], saying why.
pub fn compile_pattern(text: &str) -> Result<Regex, PatternError> {
    let compiled = pattern::compile(text, "redact").map_err(|e| PatternError {
        code: e.code,
        message: e.message,
    })?;
    if compiled.is_match("") {
        return Err(PatternError {
            code: "bad_pattern",
            message: "the pattern matches empty text; it must match one character at least".to_owned(),
        });
    }
    Ok(compiled)
}

/// A literal term's body: its words, escaped, with any white space between.
fn body(term: &str) -> String {
    words(term)
        .iter()
        .map(|w| regex::escape(w))
        .collect::<Vec<_>>()
        .join(GAPS)
}

/// Python's `\w`: a letter, a digit or `_`.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The literal terms of one rule, compiled.
#[derive(Debug, Clone)]
struct Literal {
    /// Every term, longest first, as one alternation.
    any: Regex,
    /// With `whole_words`: each term anchored at the start, in the same order, tried at a
    /// place `any` matches until one ends where no word character follows.
    whole: Option<Vec<Regex>>,
}

impl Literal {
    fn new(terms: &[&str], whole: bool) -> Result<Literal, regex::Error> {
        let build = |pattern: &str| RegexBuilder::new(pattern).case_insensitive(true).build();
        let mut sorted: Vec<&str> = Vec::new();
        for term in terms {
            if !sorted.contains(term) {
                sorted.push(term);
            }
        }
        // Longest first, so that a term holding another is found whole.
        sorted.sort_by_key(|t| std::cmp::Reverse(t.chars().count()));
        let bodies: Vec<String> = sorted.iter().map(|t| body(t)).collect();
        let any = build(&bodies.join("|"))?;
        let whole = if whole {
            Some(
                bodies
                    .iter()
                    .map(|b| build(&format!(r"\A(?:{b})")))
                    .collect::<Result<_, _>>()?,
            )
        } else {
            None
        };
        Ok(Literal { any, whole })
    }

    /// The first match at or after `from`: start and end.
    fn find(&self, text: &str, from: usize) -> Option<(usize, usize)> {
        let Some(each) = &self.whole else {
            return self.any.find_at(text, from).map(|m| (m.start(), m.end()));
        };
        let mut at = from;
        while let Some(found) = self.any.find_at(text, at) {
            let start = found.start();
            let before = text[..start].chars().next_back();
            if !before.is_some_and(is_word) {
                let rest = &text[start..];
                let end = each.iter().find_map(|term| {
                    let m = term.find(rest)?;
                    let after = rest[m.end()..].chars().next();
                    (!after.is_some_and(is_word)).then_some(start + m.end())
                });
                if let Some(end) = end {
                    return Some((start, end));
                }
            }
            at = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    fn replace<'t>(&self, text: &'t str, with: &str) -> Cow<'t, str> {
        if self.whole.is_none() {
            return self.any.replace_all(text, NoExpand(with));
        }
        let mut out = String::new();
        let mut last = 0;
        while let Some((start, end)) = self.find(text, last) {
            out.push_str(&text[last..start]);
            out.push_str(with);
            last = end;
        }
        if last == 0 && out.is_empty() {
            return Cow::Borrowed(text);
        }
        out.push_str(&text[last..]);
        Cow::Owned(out)
    }
}

/// One declaration's terms, compiled.
#[derive(Debug, Clone)]
pub struct Rule {
    literal: Option<Literal>,
    patterns: Vec<Regex>,
    with: String,
}

impl Rule {
    /// The rule of `terms` (literal, or `re:` and a pattern), replaced by `with`, literal terms
    /// found as whole words only where `whole_words`.
    ///
    /// # Errors
    /// [`PatternError`] for a pattern [`compile_pattern`] refuses (the form is the
    /// declaration's to check first).
    pub fn new(terms: &[String], with: &str, whole_words: bool) -> Result<Rule, PatternError> {
        let mut literals = Vec::new();
        let mut patterns = Vec::new();
        for term in terms {
            match term.strip_prefix(REGEX) {
                Some(text) => patterns.push(compile_pattern(text)?),
                None => literals.push(term.as_str()),
            }
        }
        let literal = if literals.is_empty() {
            None
        } else {
            Some(Literal::new(&literals, whole_words).map_err(|e| PatternError {
                code: "bad_declaration",
                message: format!("a term cannot be found: {e}"),
            })?)
        };
        Ok(Rule {
            literal,
            patterns,
            with: with.to_owned(),
        })
    }

    fn apply<'t>(&self, text: Cow<'t, str>) -> Cow<'t, str> {
        let mut out = text;
        if let Some(literal) = &self.literal {
            if let Cow::Owned(changed) = literal.replace(&out, &self.with) {
                out = Cow::Owned(changed);
            }
        }
        for pattern in &self.patterns {
            if let Some(changed) = replace_pattern(pattern, &out, &self.with) {
                out = Cow::Owned(changed);
            }
        }
        out
    }
}

/// `text` with every non-empty match of `pattern` replaced; `None` when there is none.
fn replace_pattern(pattern: &Regex, text: &str, with: &str) -> Option<String> {
    let mut out = String::new();
    let mut last = 0;
    for found in pattern.find_iter(text).filter(|m| !m.is_empty()) {
        out.push_str(&text[last..found.start()]);
        out.push_str(with);
        last = found.end();
    }
    if last == 0 && out.is_empty() {
        return None;
    }
    out.push_str(&text[last..]);
    Some(out)
}

/// Whether the literal `term` is found in `text` as a rule finds it (`with` checked against
/// the terms it would replace).
#[must_use]
pub fn literal_hit(term: &str, text: &str, whole_words: bool) -> bool {
    Literal::new(&[term], whole_words).is_ok_and(|l| l.find(text, 0).is_some())
}

/// A workbook's redaction: its rules, applied in order to each text it gives.
#[derive(Debug, Clone)]
pub struct Redaction {
    rules: Vec<Rule>,
}

impl Redaction {
    /// The redaction of `rules`, in order.
    #[must_use]
    pub fn new(rules: Vec<Rule>) -> Redaction {
        Redaction { rules }
    }

    /// `text` with every match of every rule replaced.
    #[must_use]
    pub fn text<'t>(&self, text: &'t str) -> Cow<'t, str> {
        if text.is_empty() {
            return Cow::Borrowed(text);
        }
        self.rules.iter().fold(Cow::Borrowed(text), |out, rule| rule.apply(out))
    }

    /// Whether `text` holds a match (a formula's text, a name).
    #[must_use]
    pub fn holds(&self, text: &str) -> bool {
        matches!(self.text(text), Cow::Owned(changed) if changed != text)
    }
}

#[cfg(test)]
mod tests;
