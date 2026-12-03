//! Owns: a declared pattern compiled ([`compile`]): its Python syntax read with Python's
//! meaning ([`python`]), the forms refused (lookaround; a backreference or conditional
//! group), and the label an extract pattern begins with ([`label`], 0.1's `pattern_label`).
//!
//! Must not: apply a pattern to a cell.

use super::labels::Labels;
use super::RuleError;
use regex::Regex;
use regex_syntax::ast::{self, AssertionKind, Ast, Flag, GroupKind};

/// The shortest label an extract pattern's literal start counts as one.
const MIN_LABEL: usize = 3;
/// The most label texts a pattern's alternations may combine into.
const MAX_CHOICES: usize = 16;

/// `text` compiled for the rule `key`.
///
/// # Errors
/// `bad_pattern`, saying why.
pub(crate) fn compile(text: &str, key: &'static str) -> Result<Regex, RuleError> {
    let refused = |message: String| RuleError {
        code: "bad_pattern",
        key,
        message,
    };
    if text.contains("(?(") || text.contains("(?P=") {
        return Err(refused(UNBOUNDED.to_owned()));
    }
    let written = python(text);
    if let Err(error) = ast::parse::Parser::new().parse(&written) {
        return Err(refused(match error.kind() {
            ast::ErrorKind::UnsupportedLookAround => LOOKAROUND.to_owned(),
            ast::ErrorKind::UnsupportedBackreference => UNBOUNDED.to_owned(),
            kind => format!(
                "not a regular expression: {kind} at position {}",
                written[..error.span().start.offset].chars().count()
            ),
        }));
    }
    Regex::new(&written).map_err(|error| refused(format!("not a regular expression: {error}")))
}

/// Lookaround's refusal (`regex-without-lookaround-2026-12-02`).
const LOOKAROUND: &str = "lookaround ((?=...), (?!...), (?<=...), (?<!...)) is not supported: write the pattern \
                          without it, as a capture group of what is kept";
/// A backreference's or conditional group's refusal, 0.1's words.
const UNBOUNDED: &str = "a backreference or conditional group makes a pattern's cost unbounded";

/// A Python pattern in the `regex` crate's syntax, with Python's meaning: `$` (without
/// the multi-line flag) also before a final line break, `\Z` the end of the text, `\<` and
/// `\>` the characters, and a class's `[`, `&` and `~` the characters.
pub(super) fn python(text: &str) -> String {
    let multiline = flags_hold(text, 'm');
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    let mut class = false;
    // Whether the class has only just opened (`]` is then a character).
    let mut opening = false;
    while let Some(c) = chars.next() {
        if c == '\\' {
            let Some(next) = chars.next() else {
                out.push(c);
                break;
            };
            match next {
                'Z' if !class => out.push_str("\\z"),
                '<' | '>' if !class => out.push(next),
                _ => {
                    out.push('\\');
                    out.push(next);
                }
            }
            opening = false;
            continue;
        }
        if class {
            match c {
                ']' if !opening => class = false,
                '[' | '&' | '~' => out.push('\\'),
                _ => {}
            }
            out.push(c);
            opening = false;
            continue;
        }
        match c {
            '[' => {
                class = true;
                opening = true;
                out.push(c);
                if chars.peek() == Some(&'^') {
                    chars.next();
                    out.push('^');
                }
            }
            '$' if !multiline => out.push_str("(?:\\n?\\z)"),
            _ => out.push(c),
        }
    }
    out
}

/// Whether an inline flag group of `text` (`(?i)`, `(?im:`) sets `flag`.
fn flags_hold(text: &str, flag: char) -> bool {
    text.match_indices("(?").any(|(at, _)| {
        text[at + 2..]
            .chars()
            .take_while(|c| c.is_ascii_alphabetic() || *c == '-')
            .any(|c| c == flag)
    })
}

/// The label an extract pattern begins with, when every match must begin with one of a few
/// literal texts of [`MIN_LABEL`] characters or more (`Status:`, `(?:Review state|Next
/// step)`); `None` otherwise, or when the pattern is anchored at the text's start.
/// Case-insensitive when the pattern is.
pub(super) fn label(text: &str) -> Option<Labels> {
    let parsed = ast::parse::Parser::new().parse(&python(text)).ok()?;
    let (texts, _) = prefixes(std::slice::from_ref(&parsed), false);
    let texts = texts?;
    if !texts.iter().all(|t| t.chars().count() >= MIN_LABEL) {
        return None;
    }
    Some(Labels::new(&texts, flags_hold(text, 'i')))
}

/// The literal texts every match of a sequence begins with (`None`: none known), and
/// whether they are the whole of it (so what follows extends them); `multiline` whether
/// `^` is a line's start.
fn prefixes(items: &[Ast], multiline: bool) -> (Option<Vec<String>>, bool) {
    let mut out = vec![String::new()];
    let mut multiline = multiline;
    let known = |out: Vec<String>| (out.iter().any(|t| !t.is_empty())).then_some(out);
    for item in items {
        let (inner, whole) = match item {
            Ast::Concat(concat) => prefixes(&concat.asts, multiline),
            Ast::Literal(literal) => {
                for text in &mut out {
                    text.push(literal.c);
                }
                continue;
            }
            Ast::Empty(_) => continue,
            Ast::Flags(set) => {
                if let Some(on) = set.flags.flag_state(Flag::MultiLine) {
                    multiline = on;
                }
                continue;
            }
            Ast::Assertion(assertion) => match assertion.kind {
                AssertionKind::StartText => return (None, false),
                AssertionKind::StartLine if !multiline => return (None, false),
                _ => continue,
            },
            Ast::Group(group) => {
                let inner = match &group.kind {
                    GroupKind::NonCapturing(flags) => flags.flag_state(Flag::MultiLine).unwrap_or(multiline),
                    _ => multiline,
                };
                prefixes(std::slice::from_ref(&group.ast), inner)
            }
            // Python reads a choice of single characters (`s|d`) as a class.
            Ast::Alternation(alternation) if alternation.asts.iter().all(one_character) => return (known(out), false),
            Ast::Alternation(alternation) => {
                let mut all: Option<Vec<String>> = Some(Vec::new());
                let mut whole = true;
                for choice in &alternation.asts {
                    let (found, complete) = prefixes(std::slice::from_ref(choice), multiline);
                    match (found, all.as_mut()) {
                        (Some(found), Some(all)) => all.extend(found),
                        _ => {
                            all = None;
                            break;
                        }
                    }
                    whole = whole && complete;
                }
                (all, whole)
            }
            _ => return (known(out), false),
        };
        let Some(inner) = inner else {
            return (known(out), false);
        };
        out = out
            .iter()
            .flat_map(|text| inner.iter().map(move |more| format!("{text}{more}")))
            .collect();
        if out.len() > MAX_CHOICES {
            return (None, false);
        }
        if !whole {
            return (Some(out), false);
        }
    }
    (known(out), true)
}

/// Whether `item` is one character or one class, as Python folds a choice of them into a
/// class.
fn one_character(item: &Ast) -> bool {
    matches!(
        item,
        Ast::Literal(_) | Ast::ClassBracketed(_) | Ast::ClassPerl(_) | Ast::ClassUnicode(_)
    )
}
