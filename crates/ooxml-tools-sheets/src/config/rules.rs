//! Owns: a declared field's `clean` rules ([`Clean`]) and a declaration's redacted terms
//! ([`RedactTerms`]), checked for their form as xlsx-agent 0.1.43's `parse_clean` and
//! `parse_rule` check them, their refusals as `(code, key, message)`.
//!
//! Not yet: a pattern compiled, and its cost checked (0.1's `compile_pattern` past the
//! pattern's length: its parsed form walked for repeats that give characters back, an
//! extract's one group, a redact pattern that matches empty text). E2 compiles the patterns
//! with the `regex` crate and refuses lookaround as `bad_pattern` (decision
//! regex-without-lookaround-2026-12-02; backreferences 0.1 refused already), with the
//! rules' application; until then a workbook with declarations is refused at open, so no
//! pattern is read.
//!
//! Must not: apply a rule to a text.

use super::{chars, strip, words};
use fancy_regex::RegexBuilder;
use serde_json::{Map, Value};

/// The keys a `clean` takes.
pub const CLEAN_KEYS: [&str; 6] = ["strip", "extract", "after", "split", "collapse_space", "on"];

/// The keys a redaction's declaration takes.
pub const REDACT_KEYS: [&str; 3] = ["redact", "with", "whole_words"];

/// The longest pattern.
const MAX_PATTERN: usize = 200;
/// The longest separator.
const MAX_SEPARATOR: usize = 10;
/// The most labels, and the longest.
const MAX_LABELS: usize = 16;
const MAX_LABEL: usize = 100;
/// What a match becomes when `with` is not given.
const DEFAULT_WITH: &str = "[redacted]";
/// The prefix of a term that is a regular expression.
const REGEX: &str = "re:";
/// The most terms, the longest literal term, the longest `with`.
const MAX_TERMS: usize = 200;
const MAX_TERM: usize = 200;
const MAX_WITH: usize = 50;

/// A rule refused: its code, the key at fault, the message.
pub(crate) type RuleRefusal = (&'static str, String, String);

fn refuse<T>(code: &'static str, key: &str, message: impl Into<String>) -> Result<T, RuleRefusal> {
    Err((code, key.to_owned(), message.into()))
}

/// Which cells a field's rules read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanOn {
    /// Text cells (the default).
    Text,
    /// Number cells too, as the text Excel shows them.
    Shown,
}

/// A field's `clean`, checked for its form.
#[derive(Debug, Clone, PartialEq)]
pub struct Clean {
    /// The pattern of what is stripped, as given.
    pub strip: Option<String>,
    /// The pattern of what is kept (its one group), as given.
    pub extract: Option<String>,
    /// The labels a value follows, each once, in order.
    pub after: Vec<String>,
    /// The separator a list is split by.
    pub split: Option<String>,
    /// White space runs collapsed.
    pub collapse_space: bool,
    /// Which cells the rules read.
    pub on: CleanOn,
}

/// One declaration's redacted terms, checked for their form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactTerms {
    /// Where, in the declarations.
    pub path: String,
    /// The terms as given: text, or `re:` and a pattern.
    pub terms: Vec<String>,
    /// What a match becomes.
    pub with: String,
    /// Whole words only.
    pub whole_words: bool,
}

/// A pattern's form (0.1's `compile_pattern` before compiling): text of 1 to 200 characters.
fn pattern(value: &Value, key: &str) -> Result<String, RuleRefusal> {
    match value.as_str() {
        Some(text) if !text.is_empty() && chars(text) <= MAX_PATTERN => Ok(text.to_owned()),
        _ => refuse(
            "bad_pattern",
            key,
            format!("a pattern is text of 1 to {MAX_PATTERN} characters"),
        ),
    }
}

/// `item` read as a field's `clean`.
pub(crate) fn parse_clean(item: &Value) -> Result<Clean, RuleRefusal> {
    let Some(item) = item.as_object().filter(|i| !i.is_empty()) else {
        return refuse(
            "bad_declaration",
            "",
            "clean is a mapping of strip, extract, after, split, collapse_space and on",
        );
    };
    if let Some(key) = item.keys().find(|k| !CLEAN_KEYS.contains(&k.as_str())) {
        return refuse("bad_declaration", key, "unknown rule");
    }
    let strip_rule = item.get("strip").map(|v| pattern(v, "strip")).transpose()?;
    let extract = item.get("extract").map(|v| pattern(v, "extract")).transpose()?;
    let mut after = Vec::new();
    if let Some(value) = item.get("after") {
        if extract.is_none() {
            return refuse(
                "bad_declaration",
                "after",
                "after names the label a value follows, for an extract to read it: add the value's pattern, \
                 as {\"after\": [\"Review state\"], \"extract\": \"^\\\\s*:\\\\s*(\\\\S[^,.;\\\\n]*)\"}",
            );
        }
        after = labels(value)?;
    }
    let split = match item.get("split") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.is_empty() && chars(s) <= MAX_SEPARATOR => Some(s.clone()),
        Some(_) => {
            return refuse(
                "bad_declaration",
                "split",
                format!("a separator is text of 1 to {MAX_SEPARATOR} characters, taken as written (not a pattern)"),
            )
        }
    };
    let collapse_space = match item.get("collapse_space") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return refuse("bad_declaration", "collapse_space", "true or false"),
    };
    let on = match item.get("on").map(Value::as_str) {
        None | Some(Some("text")) => CleanOn::Text,
        Some(Some("shown")) => CleanOn::Shown,
        Some(_) => {
            return refuse(
                "bad_declaration",
                "on",
                "the cells the rules read: \"text\" (text cells, the default) or \"shown\" (number cells too, \
                 as the text Excel shows them)",
            )
        }
    };
    if strip_rule.is_none() && extract.is_none() && split.is_none() && !collapse_space && on == CleanOn::Text {
        return refuse(
            "bad_declaration",
            "",
            "clean names no rule: strip, extract, split, collapse_space or on",
        );
    }
    Ok(Clean {
        strip: strip_rule,
        extract,
        after,
        split,
        collapse_space,
        on,
    })
}

/// `after`'s labels: one text, or a list of 1 to 16, each 1 to 100 characters, each once.
fn labels(value: &Value) -> Result<Vec<String>, RuleRefusal> {
    let texts: Vec<&Value> = match value {
        Value::String(_) => vec![value],
        Value::Array(items) => items.iter().collect(),
        _ => Vec::new(),
    };
    let good = (1..=MAX_LABELS).contains(&texts.len())
        && texts.iter().all(|t| {
            t.as_str()
                .is_some_and(|t| !strip(t).is_empty() && chars(t) <= MAX_LABEL)
        });
    if !good {
        return refuse(
            "bad_declaration",
            "after",
            format!(
                "the label a value follows: text of 1 to {MAX_LABEL} characters, or a list of 1 to {MAX_LABELS} \
                 of them (\"Review state\", [\"Review state\", \"Next step\"]), found as written, in any case -- \
                 not a pattern"
            ),
        );
    }
    let mut out: Vec<String> = Vec::new();
    for text in texts.iter().filter_map(|t| t.as_str()) {
        if !out.iter().any(|o| o == text) {
            out.push(text.to_owned());
        }
    }
    Ok(out)
}

/// `item` read as a redaction (`{"redact": [...], "with": ..., "whole_words": ...}`).
pub(crate) fn parse_redact(item: &Map<String, Value>, path: &str) -> Result<RedactTerms, RuleRefusal> {
    if let Some(key) = item.keys().find(|k| !REDACT_KEYS.contains(&k.as_str())) {
        return refuse("bad_declaration", key, "a redaction takes redact, with and whole_words");
    }
    let given = item.get("redact");
    let terms: Vec<&Value> = match given {
        Some(Value::String(_)) => given.into_iter().collect(),
        Some(Value::Array(items)) => items.iter().collect(),
        _ => Vec::new(),
    };
    if terms.is_empty() || terms.len() > MAX_TERMS {
        return refuse(
            "bad_declaration",
            "redact",
            format!("1 to {MAX_TERMS} terms: text, or re: and a regular expression"),
        );
    }
    let with = match item.get("with") {
        None => DEFAULT_WITH.to_owned(),
        Some(Value::String(w))
            if !strip(w).is_empty() && chars(w) <= MAX_WITH && !w.chars().any(|c| u32::from(c) < 32) =>
        {
            w.clone()
        }
        Some(_) => {
            return refuse(
                "bad_declaration",
                "with",
                format!("the text a match becomes: 1 to {MAX_WITH} characters on one line, not only spaces"),
            )
        }
    };
    let whole_words = match item.get("whole_words") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return refuse("bad_declaration", "whole_words", "true or false"),
    };
    let one = terms.len() == 1 && given.is_some_and(Value::is_string);
    let mut literals: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for (n, term) in terms.iter().enumerate() {
        let key = if one {
            "redact".to_owned()
        } else {
            format!("redact[{n}]")
        };
        let Some(text) = term.as_str().filter(|t| !strip(t).is_empty()) else {
            return refuse(
                "bad_declaration",
                &key,
                "a term is text, or re: and a regular expression",
            );
        };
        if let Some(rest) = text.strip_prefix(REGEX) {
            pattern(&Value::from(rest), &key)?;
        } else {
            if chars(text) > MAX_TERM {
                return refuse(
                    "bad_declaration",
                    &key,
                    format!("a term is at most {MAX_TERM} characters"),
                );
            }
            literals.push(text);
        }
        out.push(text.to_owned());
    }
    if literals.iter().any(|t| literal_hit(t, &with, whole_words)) {
        return refuse(
            "bad_declaration",
            "with",
            "the text a match becomes holds a term it replaces",
        );
    }
    Ok(RedactTerms {
        path: path.to_owned(),
        terms: out,
        with,
        whole_words,
    })
}

/// Whether the literal `term` is found in `text` as a redaction finds it: its words with any
/// white space between, case aside, as whole words where `whole`.
fn literal_hit(term: &str, text: &str, whole: bool) -> bool {
    let body = words(term)
        .iter()
        .map(|w| fancy_regex::escape(w).into_owned())
        .collect::<Vec<_>>()
        .join(r"\s+");
    let body = if whole {
        format!(r"(?<!\w)(?:{body})(?!\w)")
    } else {
        body
    };
    RegexBuilder::new(&body)
        .case_insensitive(true)
        .build()
        .ok()
        .and_then(|re| re.is_match(text).ok())
        .unwrap_or(false)
}
