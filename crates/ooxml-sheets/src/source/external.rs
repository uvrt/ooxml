//! Owns: whether a formula refers to another workbook, as xlsx-agent 0.1's
//! `formula.is_external` says (its lexer's reading of the formula's text): a reference
//! with a workbook index (`[1]Prices!B2`, `'[1]Q3 sales'!B2`, `[1]!Rate`), or a defined
//! name that refers to another workbook. Text the lexer cannot read (an unclosed string,
//! quote or bracket) is not external.
//!
//! Must not: move or evaluate a formula: only the tokens that decide this are read.

use crate::book::NotARange;
use crate::Workbook;
use ooxml_base::pystr::casefold;
use std::collections::HashSet;

/// The defined names (case folded) that refer to another workbook.
pub(crate) struct External {
    names: HashSet<String>,
}

impl External {
    pub(crate) fn of(workbook: &Workbook) -> External {
        let names = workbook
            .defined_names()
            .map(|names| {
                names
                    .iter()
                    .filter(|n| matches!(n.range, Err(NotARange::External)))
                    .map(|n| casefold(&n.name))
                    .collect()
            })
            .unwrap_or_default();
        External { names }
    }

    /// Whether the formula `text` refers to another workbook.
    pub(crate) fn holds(&self, text: &str) -> bool {
        if !text.contains('[') && self.names.is_empty() {
            return false;
        }
        scan(&text.chars().collect::<Vec<_>>(), &self.names).unwrap_or(false)
    }
}

/// A character a name, function, sheet or reference is spelled with.
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_.\\?$".contains(c) || u32::from(c) >= 0xA1
}

/// The position after the quote closing the one at `i` (a doubled one is inside).
fn closing(text: &[char], i: usize, quote: char) -> Option<usize> {
    let mut j = i + 1;
    loop {
        j += text.get(j..)?.iter().position(|c| *c == quote)?;
        if text.get(j + 1) == Some(&quote) {
            j += 2;
            continue;
        }
        return Some(j + 1);
    }
}

/// The position after the `]` closing the `[` at `i` (`'` escapes the next character).
fn brackets(text: &[char], i: usize) -> Option<usize> {
    let (mut depth, mut j) = (0usize, i);
    while let Some(&c) = text.get(j) {
        match c {
            '\'' => {
                j += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(j + 1);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// The end of a word starting at `i`.
fn word_end(text: &[char], i: usize) -> usize {
    i + text
        .get(i..)
        .map_or(0, |rest| rest.iter().take_while(|c| word_char(**c)).count())
}

/// The end of a workbook index (`[12]`) at `i`, if one is there.
fn book_index(text: &[char], i: usize) -> Option<usize> {
    let digits = text.get(i + 1..)?.iter().take_while(|c| c.is_ascii_digit()).count();
    (digits > 0 && text.get(i + 1 + digits) == Some(&']')).then_some(i + digits + 2)
}

/// Whether `i` starts a token: not inside a name (a structured reference's `[` follows
/// its table's name).
fn starts_token(text: &[char], i: usize) -> bool {
    i.checked_sub(1)
        .and_then(|b| text.get(b))
        .is_none_or(|b| !(b.is_alphanumeric() || "_.\\]?".contains(*b)))
}

/// `None` where the lexer would refuse the text.
fn scan(text: &[char], names: &HashSet<String>) -> Option<bool> {
    let mut i = 0;
    while let Some(&c) = text.get(i) {
        match c {
            '"' => i = closing(text, i, '"')?,
            '\'' => {
                let end = closing(text, i, '\'')?;
                if text.get(end) == Some(&'!') && text.get(i + 1) == Some(&'[') {
                    return Some(true);
                }
                i = end;
            }
            '[' => {
                if let Some(after) = book_index(text, i).filter(|_| starts_token(text, i)) {
                    match text.get(after) {
                        Some('!') => return Some(true),
                        Some('\'') => {
                            let end = closing(text, after, '\'')?;
                            if text.get(end) == Some(&'!') {
                                return Some(true);
                            }
                        }
                        _ => {
                            let end = word_end(text, after);
                            if end > after && text.get(end) == Some(&'!') {
                                return Some(true);
                            }
                        }
                    }
                }
                i = brackets(text, i)?;
            }
            _ if c == '$' || c.is_alphabetic() || c == '_' || c == '\\' || u32::from(c) >= 0xA1 => {
                let end = word_end(text, i);
                let rest: Vec<char> = text
                    .get(end..)
                    .unwrap_or_default()
                    .iter()
                    .copied()
                    .skip_while(|c| *c == ' ')
                    .collect();
                let sheet = text.get(end) == Some(&'!')
                    || (text.get(end) == Some(&':') && {
                        let other = word_end(text, end + 1);
                        other > end + 1 && text.get(other) == Some(&'!')
                    });
                if rest.first() == Some(&'[') {
                    let open = text.len() - rest.len();
                    i = brackets(text, open)?;
                    continue;
                }
                if !sheet && rest.first() != Some(&'(') && !names.is_empty() {
                    let word: String = text.get(i..end).unwrap_or_default().iter().collect();
                    if names.contains(&casefold(&word)) {
                        return Some(true);
                    }
                }
                i = end.max(i + 1);
            }
            _ => i += 1,
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::scan;
    use std::collections::HashSet;

    fn external(text: &str, names: &[&str]) -> bool {
        let names: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
        scan(&text.chars().collect::<Vec<_>>(), &names).unwrap_or(false)
    }

    #[test]
    fn another_workbook_is_named_by_its_index_or_a_name() {
        assert!(external("[1]Prices!$B$2*2", &[]));
        assert!(external("'[1]Q3 sales'!B2", &[]));
        assert!(external("SUM([2]!Rate,1)", &[]));
        assert!(external("Rate*2", &["rate"]));
        assert!(!external("Rate(2)", &["rate"]));
        assert!(!external("Table1[1]+Table1[[#This Row],[Units]]", &[]));
        assert!(!external("\"[1]Prices!B2\"&A1", &[]));
        assert!(!external("SUM(Sales!B2:B9)", &["rate"]));
        assert!(!external("\"open", &[]));
    }
}
