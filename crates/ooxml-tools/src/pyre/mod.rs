//! Python's regular expressions (`re`, on `str`) for the tools that take one (`find_text`'s
//! `regex`): a pattern read as Python reads it, written in `fancy-regex`'s syntax with the
//! same meaning ([`translate`]), and matched as `re.finditer` finds it, empty matches left
//! out ([`PyRegex::find`]); or matched against a whole text as `re.fullmatch` matches it
//! ([`PyFullMatch`]).
//!
//! Owns: which of Python's patterns are matched here -- every construct whose meaning is
//! the same once written so: literals and escapes, `.`, classes (Python's `\w`, `\s`,
//! `\b` and `$` written out as Python means them), groups (named ones numbered),
//! alternation, greedy, lazy and possessive repeats, lookaround, atomic groups, back
//! references, the flags `i`, `m` and `s`, comments -- and the refusal, with its reason, of
//! every other: one Python refuses (Rust must not answer where Python fails), one whose
//! meaning would differ (`x`, `a`, `L`, `u`, conditionals, octal and two-digit escapes,
//! `\N{...}`), and one that can match the empty string (`re.finditer` then resumes at the
//! same place, which no Rust engine does, so the matches after it could differ).
//!
//! Must not: answer differently from Python: a pattern not certainly the same is refused,
//! never approximated. Offsets are in characters (Python's `str` indices).

#[rustfmt::skip]
mod identifier;
mod sre;
mod template;
mod translate;

use template::Piece;

use translate::translate_whole;
pub use translate::{translate, translate_named};

use std::collections::HashMap;

use std::fmt;

/// Why a pattern is not matched here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported {
    /// Why, in words.
    pub why: String,
    /// Where Python's `re.compile` refuses the pattern too (`re.error`), as 0.1 counts it:
    /// `re.error.pos`, 0 where the error has none (a look-behind whose width varies);
    /// `None` where Python compiles it, or where that is not told here (`\N{...}`, a
    /// repeat count past `re`'s limit).
    pub python_pos: Option<usize>,
}

impl Unsupported {
    /// Refused for `why`, a pattern Python compiles (or not told).
    #[must_use]
    pub fn new(why: impl Into<String>) -> Unsupported {
        Unsupported {
            why: why.into(),
            python_pos: None,
        }
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Unsupported {}

/// A Python pattern, compiled.
#[derive(Debug, Clone)]
pub struct PyRegex {
    regex: fancy_regex::Regex,
    /// How many capturing groups the pattern has, and its named groups' numbers.
    groups: usize,
    names: HashMap<String, usize>,
}

/// The backtracking steps one search may take before it gives up (fancy-regex's own
/// limit): a pattern past it is refused, never answered in part.
const BACKTRACK_LIMIT: usize = 1_000_000;

/// `source` (fancy-regex's syntax) compiled to match as Python does.
fn built(source: &str) -> Result<fancy_regex::Regex, Unsupported> {
    fancy_regex::RegexBuilder::new(source)
        .backtrack_limit(BACKTRACK_LIMIT)
        // under `i`, `re` compares a back reference by each character's lower case (one
        // character), so `σ` is not `ς`; the engine's own folding would match them
        .backref_fold(Some(|c| c.to_lowercase().next().unwrap_or(c)))
        .build()
        .map_err(|e| Unsupported::new(format!("the pattern is not one this engine reads as Python does ({e})")))
}

impl PyRegex {
    /// `pattern` compiled as Python's `re.compile(pattern)` (`ignore_case`: with
    /// `re.IGNORECASE`).
    ///
    /// # Errors
    /// [`Unsupported`], saying why: a pattern Python refuses (and where:
    /// [`Unsupported::python_pos`]), one whose meaning here would differ, or one that can
    /// match the empty string.
    pub fn new(pattern: &str, ignore_case: bool) -> Result<PyRegex, Unsupported> {
        // where Python refuses it, so does this, saying where (the translation's own reason
        // kept, so a refusal reads as it did)
        let python = match sre::python_error(pattern) {
            sre::Verdict::Refuses(at) => Some(at.unwrap_or(0)),
            sre::Verdict::Compiles | sre::Verdict::Unknown => None,
        };
        let translated = translate_named(pattern).map_err(|mut why| {
            why.python_pos = python;
            why
        });
        let (translated, groups, names) = match (translated, python) {
            (Ok(_), Some(at)) => {
                return Err(Unsupported {
                    why: "Python refuses the pattern".to_owned(),
                    python_pos: Some(at),
                })
            }
            (found, _) => found?,
        };
        let source = if ignore_case {
            format!("(?i){translated}")
        } else {
            translated
        };
        let regex = built(&source)?;
        Ok(PyRegex { regex, groups, names })
    }

    /// Where the pattern matches in `text` (as [`PyRegex::find`]), each match with
    /// `template` expanded as Python's `match.expand` expands it: `\1`..`\99` and `\g<n>`
    /// or `\g<name>` a group's text (empty when it did not take part), the escapes `\n`,
    /// `\t`, `\r`, `\f`, `\v`, `\a`, `\b`, `\\` and octal ones, any other non-letter kept
    /// with its backslash.
    ///
    /// # Errors
    /// [`Unsupported`] for a template Python refuses (an unknown group, a bad escape), or a
    /// search that gives up.
    pub fn find_expanded(&self, text: &str, template: &str) -> Result<Vec<(usize, usize, String)>, Unsupported> {
        let pieces = template::parse(template, self.groups, &self.names)?;
        let mut out = Vec::new();
        let mut chars = 0;
        let mut counted = 0;
        for found in self.regex.captures_iter(text) {
            let found = found.map_err(|e| Unsupported::new(format!("the search gave up ({e})")))?;
            let Some(whole) = found.get(0) else { continue };
            let start = chars + text.get(counted..whole.start()).map_or(0, |s| s.chars().count());
            let end = start + whole.as_str().chars().count();
            let mut with = String::new();
            for piece in &pieces {
                match piece {
                    Piece::Text(t) => with.push_str(t),
                    Piece::Group(n) => with.push_str(found.get(*n).map_or("", |m| m.as_str())),
                }
            }
            out.push((start, end, with));
            chars = end;
            counted = whole.end();
        }
        Ok(out)
    }

    /// Where the pattern matches in `text`, left to right and not overlapping, as
    /// `re.finditer` finds it (the pattern never matches the empty string): each match's
    /// start and end in characters.
    ///
    /// # Errors
    /// [`Unsupported`] where a search would take more than a million backtracking steps.
    pub fn find(&self, text: &str) -> Result<Vec<(usize, usize)>, Unsupported> {
        let mut out = Vec::new();
        let mut chars = 0;
        let mut counted = 0;
        for found in self.regex.find_iter(text) {
            let found = found.map_err(|e| Unsupported::new(format!("the search gave up ({e})")))?;
            let start = chars + text.get(counted..found.start()).map_or(0, |s| s.chars().count());
            let end = start + found.as_str().chars().count();
            out.push((start, end));
            chars = end;
            counted = found.end();
        }
        Ok(out)
    }
}

/// A Python pattern compiled to match a whole text, as `re.fullmatch` does (a pattern that
/// can match the empty string is taken: a whole text is matched once).
#[derive(Debug, Clone)]
pub struct PyFullMatch {
    regex: fancy_regex::Regex,
}

impl PyFullMatch {
    /// `pattern` compiled as Python's `re.compile(pattern)`, for [`PyFullMatch::matches`].
    ///
    /// # Errors
    /// [`Unsupported`], saying why: a pattern Python refuses (and where:
    /// [`Unsupported::python_pos`]), or one whose meaning here would differ.
    pub fn new(pattern: &str) -> Result<PyFullMatch, Unsupported> {
        let python = match sre::python_error(pattern) {
            sre::Verdict::Refuses(at) => Some(at.unwrap_or(0)),
            sre::Verdict::Compiles | sre::Verdict::Unknown => None,
        };
        let translated = match (translate_whole(pattern), python) {
            (Ok(_), Some(at)) => {
                return Err(Unsupported {
                    why: "Python refuses the pattern".to_owned(),
                    python_pos: Some(at),
                })
            }
            (Err(mut why), at) => {
                why.python_pos = at;
                return Err(why);
            }
            (Ok(translated), None) => translated,
        };
        let regex = built(&format!(r"\A(?:{translated})\z"))?;
        Ok(PyFullMatch { regex })
    }

    /// Whether the pattern matches all of `text` (`re.fullmatch(pattern, text)`).
    ///
    /// # Errors
    /// [`Unsupported`] where the search would take more than a million backtracking steps.
    pub fn matches(&self, text: &str) -> Result<bool, Unsupported> {
        self.regex
            .is_match(text)
            .map_err(|e| Unsupported::new(format!("the search gave up ({e})")))
    }
}

#[cfg(test)]
mod tests {
    use super::{PyFullMatch, PyRegex};

    fn whole(pattern: &str, text: &str) -> bool {
        PyFullMatch::new(pattern)
            .and_then(|r| r.matches(text))
            .unwrap_or_else(|e| panic!("{pattern}: {e}"))
    }

    #[test]
    fn whole_texts_match_as_python_s_fullmatch() {
        assert!(whole(r"SKU-\d{4}", "SKU-0042"));
        assert!(!whole(r"SKU-\d{4}", "SKU-00421"));
        assert!(!whole(r"SKU-\d{4}", "xSKU-0042"));
        assert!(whole("a|ab", "ab"));
        assert!(whole("[a-z]*", ""));
        assert!(whole("x?", "x"));
        assert!(!whole("(?i)straße", "STRASSE"));
        assert!(whole("(?i)straße", "STRAßE"));
        assert!(whole("a$", "a"));
        assert!(!whole("a$", "a\n"));
        assert!(whole("(?s)a.b", "a\nb"));
        assert!(!whole("a.b", "a\nb"));
        assert_eq!(PyFullMatch::new("(").err().and_then(|e| e.python_pos), Some(0));
        assert!(PyFullMatch::new("(?x)a b").is_err());
    }

    #[test]
    fn a_whole_match_that_would_backtrack_without_end_gives_up() {
        // a back-reference sends the search to the backtracking engine, where nested
        // repeats over 40 a's take far more than the million steps allowed
        let regex = PyFullMatch::new(r"(a+)+\1b").unwrap();
        let text = "a".repeat(40);
        let error = regex.matches(&text).unwrap_err();
        assert!(error.why.starts_with("the search gave up"), "{}", error.why);
        assert!(regex.matches("aab").unwrap());
    }

    fn find(pattern: &str, text: &str) -> Vec<(usize, usize)> {
        PyRegex::new(pattern, false)
            .and_then(|r| r.find(text))
            .unwrap_or_else(|e| panic!("{pattern}: {e}"))
    }

    fn refused(pattern: &str) -> bool {
        PyRegex::new(pattern, false).is_err()
    }

    #[test]
    fn matches_are_python_s_in_characters() {
        assert_eq!(find(r"\d+", "é 12 and 345"), vec![(2, 4), (9, 12)]);
        assert_eq!(find("a|ab", "abab"), vec![(0, 1), (2, 3)]);
        assert_eq!(find("(?i)straße", "STRASSE Straße"), vec![(8, 14)]);
        assert_eq!(find(r"\bcat\b", "cat concat cat_ cat."), vec![(0, 3), (16, 19)]);
        assert_eq!(find(r"x$", "ax\n"), vec![(1, 2)]);
        assert_eq!(find(r"x$", "ax\nx"), vec![(3, 4)]);
        assert_eq!(find(r"(?m)x$", "ax\nx"), vec![(1, 2), (3, 4)]);
        assert_eq!(find(r"\s", "a\u{1c}b c"), vec![(1, 2), (3, 4)]);
        assert_eq!(find(r"\w+", "x²y\u{301}z"), vec![(0, 3), (4, 5)]);
        assert_eq!(find("a{x}", "a{x}"), vec![(0, 4)]);
        assert_eq!(find("a{,2}b", "aaab"), vec![(1, 4)]);
        assert_eq!(find("[]a-c[]+", "x]b[c"), vec![(1, 5)]);
        assert_eq!(find("[a&&b]", "&"), vec![(0, 1)]);
        assert_eq!(find(r"(?P<q>['])x(?P=q)", "'x' \"x\""), vec![(0, 3)]);
        assert_eq!(find(r"a++b|a", "aab"), vec![(0, 3)]);
        assert_eq!(find(r"(?<=\$)\d+", "$12 34"), vec![(1, 3)]);
        assert_eq!(find(r"\x41é\.", "Aé."), vec![(0, 3)]);
        assert_eq!(find(r"(?#note)ab", "ab"), vec![(0, 2)]);
        assert_eq!(find(r"\<a\>", "<a>"), vec![(0, 3)]);
    }

    #[test]
    fn a_back_reference_under_i_compares_lower_cases_as_python_s_does() {
        assert_eq!(find(r"(?i)(\w+) \1", "The the İx ix"), vec![(0, 7), (8, 13)]);
        assert_eq!(find(r"(?i)(σ)\1", "σς σΣ"), vec![(3, 5)]);
        assert_eq!(find(r"(?i)(k)\1(ß)\2", "K\u{212a}ßẞ"), vec![(0, 4)]);
        assert_eq!(find(r"(a)(?i:\1)\1", "aAa aAA"), vec![(0, 3)]);
        assert!(whole(r"(?i)(\w)\1", "Éé"));
        assert!(!whole(r"(\w)\1", "Éé"));
    }

    #[test]
    fn what_python_refuses_or_reads_otherwise_is_refused() {
        for pattern in [
            "a*",
            "(?x)a b",
            "(?a)\\w",
            r"\p{L}",
            r"\N{BULLET}",
            r"\12",
            r"\0",
            "(?(1)a|b)",
            "(",
            ")",
            "*a",
            "a**",
            "a(?i)b",
            r"\q",
            r"[\B]",
            r"\1(a)",
            "(?<n>a)",
            "[a-",
        ] {
            assert!(refused(pattern), "{pattern} should be refused");
        }
    }
}
