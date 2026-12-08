//! Owns: the sheets a formula's references name (xlsx-agent 0.1.43's `formula/sheets.py`):
//! a reference's sheet prefix read ([`read_prefix`]: `Stock!`, `'Tax rates'!`, a run of
//! sheets `Stock:Lists!`, another workbook's `[1]Lists!`) and spelled as Excel writes it
//! ([`spell_prefix`]: quoted as a whole when an end needs quotes), and a formula with every
//! reference to a sheet naming another ([`rename`]).
//!
//! Measured by 0.1 (Excel for Mac 16.106, 2026-11-08): a renamed sheet's every reference is
//! written with the new name, a run quoted as a whole when an end needs quotes; a sheet name
//! in a string literal (`INDIRECT("Lists!B2")`) is no reference and stays; a prefix naming
//! another workbook is never touched; names are matched as Excel compares them
//! ([`fold_name`]).
//!
//! Must not: evaluate a formula, or give a formula's text in a message.

use super::{tokens, Token, TokenKind};
use crate::address::needs_quotes;
use crate::book::fold_name;

/// A reference's sheet prefix, read: its first and last sheet (`last` `None` for one sheet)
/// and whether it names another workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefix {
    /// The first (or only) sheet.
    pub first: String,
    /// The last sheet of a run.
    pub last: Option<String>,
    /// Whether the prefix names another workbook's sheet.
    pub book: bool,
}

/// A sheet prefix (`Stock!`, `'Q3 sales'!`, `Jan:Mar!`, `'[1]Prices'!`) read; `None` for
/// text that is none.
#[must_use]
pub fn read_prefix(text: &str) -> Option<Prefix> {
    let mut body = text.strip_suffix('!')?.to_owned();
    let mut book = body.starts_with('[');
    if body.chars().count() >= 2 && body.starts_with('\'') && body.ends_with('\'') {
        body = body[1..body.len() - 1].replace("''", "'");
    }
    if body.starts_with('[') {
        book = true;
        if let Some(close) = body.find(']') {
            body = body[close + 1..].to_owned();
        }
    }
    if body.is_empty() {
        return None;
    }
    let (first, last) = match body.split_once(':') {
        Some((first, last)) => (first.to_owned(), Some(last.to_owned())),
        None => (body, None),
    };
    Some(Prefix { first, last, book })
}

/// The prefix Excel writes for a sheet, or a run of sheets (`'Stock:Tax rates'!`).
#[must_use]
pub fn spell_prefix(first: &str, last: Option<&str>) -> String {
    let names: Vec<&str> = std::iter::once(first).chain(last).collect();
    let body = names.join(":");
    if names.iter().any(|n| needs_quotes(n)) {
        format!("'{}'!", body.replace('\'', "''"))
    } else {
        format!("{body}!")
    }
}

/// The tokens that carry a sheet prefix of this workbook, with their places: references,
/// and a prefix alone (before a sheet's own name or `#REF!`).
pub fn prefixed(found: &[Token]) -> impl Iterator<Item = (usize, &Token, Prefix)> {
    found.iter().enumerate().filter_map(|(index, token)| {
        let prefix = match token.kind {
            TokenKind::Ref if !token.sheet.is_empty() => read_prefix(&token.sheet),
            TokenKind::Other if token.text.ends_with('!') && token.text.chars().count() > 1 => read_prefix(&token.text),
            _ => None,
        }?;
        (!prefix.book).then_some((index, token, prefix))
    })
}

/// `text` with every reference to the sheet `old` naming `new` instead; `None` when nothing
/// in it names `old`, or it cannot be read.
#[must_use]
pub fn rename(text: &str, old: &str, new: &str) -> Option<String> {
    let found = tokens(text).ok()?;
    let key = fold_name(old);
    let mut out: Vec<String> = found.iter().map(|t| t.text.clone()).collect();
    let mut changed = false;
    for (index, token, prefix) in prefixed(&found) {
        let mut hit = fold_name(&prefix.first) == key;
        let first = if hit { new } else { prefix.first.as_str() };
        let mut last = prefix.last.as_deref();
        if last.is_some_and(|l| fold_name(l) == key) {
            last = Some(new);
            hit = true;
        }
        if !hit {
            continue;
        }
        let spelled = spell_prefix(first, last);
        let is_ref = token.kind == TokenKind::Ref;
        if spelled
            == if is_ref {
                token.sheet.as_str()
            } else {
                token.text.as_str()
            }
        {
            continue;
        }
        if let Some(slot) = out.get_mut(index) {
            *slot = if is_ref {
                format!("{spelled}{}", token.body())
            } else {
                spelled
            };
        }
        changed = true;
    }
    changed.then(|| out.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_are_read_as_written() {
        let p = read_prefix("'Stock:Tax rates'!").unwrap();
        assert_eq!(
            (p.first.as_str(), p.last.as_deref(), p.book),
            ("Stock", Some("Tax rates"), false)
        );
        assert!(read_prefix("'[1]Prices'!").unwrap().book);
        assert!(read_prefix("[1]Prices!").unwrap().book);
        assert_eq!(read_prefix("Bob''s!").unwrap().first, "Bob''s");
        assert_eq!(read_prefix("'Bob''s'!").unwrap().first, "Bob's");
        assert!(read_prefix("Stock").is_none());
        assert!(read_prefix("!").is_none());
    }

    #[test]
    fn a_prefix_is_quoted_as_a_whole() {
        assert_eq!(spell_prefix("Stock", None), "Stock!");
        assert_eq!(spell_prefix("Stock", Some("Tax rates")), "'Stock:Tax rates'!");
        assert_eq!(spell_prefix("a'b", None), "'a''b'!");
    }

    #[test]
    fn every_reference_to_the_sheet_is_renamed() {
        assert_eq!(
            rename("VLOOKUP(C10,Lists!$A$2:$B$5,2)", "Lists", "Tax rates").as_deref(),
            Some("VLOOKUP(C10,'Tax rates'!$A$2:$B$5,2)")
        );
        assert_eq!(
            rename("SUM(Stock:lists!B2)+Lists!Local", "Lists", "Rates").as_deref(),
            Some("SUM(Stock:Rates!B2)+Rates!Local")
        );
        assert_eq!(rename("INDIRECT(\"Lists!B2\")", "Lists", "X"), None);
        assert_eq!(rename("[1]Lists!A1", "Lists", "X"), None);
        assert_eq!(rename("Other!A1", "Lists", "X"), None);
        assert_eq!(rename("\"open", "Lists", "X"), None);
    }
}
