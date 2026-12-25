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
//! A deleted sheet ([`delete`], measured by 0.1 the same day): a reference to it becomes
//! `#REF!`, its prefix and cells together (a name local to it, `Lists!Local`, is the
//! workbook's, `[0]!Local`: measured, excel/observations/delete-sheet-excel.json); a run with the sheet at one end shrinks to the next
//! sheet inward, one with it inside stays. A structured reference to a table that goes is
//! `#REF!` ([`drop_tables`]).
//!
//! A formula typed, its structured references and names written as a file holds them ([`typed`]),
//! and what one cell does not show of its result ([`spills`]).
//!
//! Must not: evaluate a formula, or give a formula's text in a message.

pub(crate) mod brackets;
mod names;
mod newer;
pub mod spills;
pub mod typed;

use crate::address::needs_quotes;
use crate::book::fold_name;
use ooxml_base::pystr::casefold;
use ooxml_formula::{tokens, Token, TokenKind};
use std::collections::BTreeSet;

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

/// Whether a formula refers to the sheet `name`: a reference on it, or a run with it at an
/// end or (`order`, every sheet's name in the workbook's order) inside. Unreadable text:
/// `false`.
#[must_use]
pub fn refers_to(text: &str, name: &str, order: &[&str]) -> bool {
    let Ok(found) = tokens(text) else {
        return false;
    };
    let key = fold_name(name);
    let folded: Vec<String> = order.iter().map(|n| fold_name(n)).collect();
    let at = |k: &str| folded.iter().position(|f| f == k);
    let hit = prefixed(&found).any(|(_, _, prefix)| {
        let first = fold_name(&prefix.first);
        let Some(last) = prefix.last.as_deref().map(fold_name) else {
            return first == key;
        };
        if first == key || last == key {
            return true;
        }
        match (at(&key), at(&first), at(&last)) {
            (Some(here), Some(a), Some(b)) => a.min(b) < here && here < a.max(b),
            _ => false,
        }
    });
    hit
}

/// `text` with the sheet `name` deleted from it as Excel deletes it: a reference on it
/// `#REF!`, a run ending at it shrunk inward; `order` is every sheet's name in the
/// workbook's order before the deletion. `None` when nothing changes, or it cannot be read.
#[must_use]
pub fn delete(text: &str, name: &str, order: &[&str]) -> Option<String> {
    let found = tokens(text).ok()?;
    let key = fold_name(name);
    let folded: Vec<String> = order.iter().map(|n| fold_name(n)).collect();
    let at = |k: &str| folded.iter().position(|f| f == k);
    let mut out: Vec<String> = found.iter().map(|t| t.text.clone()).collect();
    let mut changed = false;
    for (index, token, prefix) in prefixed(&found) {
        let mut ends: Vec<String> = std::iter::once(prefix.first.clone())
            .chain(prefix.last.clone())
            .collect();
        let keys: Vec<String> = ends.iter().map(|e| fold_name(e)).collect();
        if !keys.contains(&key) {
            continue;
        }
        changed = true;
        let is_ref = token.kind == TokenKind::Ref;
        let places: Vec<Option<usize>> = keys.iter().map(|k| at(k)).collect();
        if let ([first, last], [Some(a), Some(b)]) = (keys.as_slice(), places.as_slice()) {
            if first != last {
                // a run: the deleted end moves one sheet inward, towards the other end
                let (here, from, to) = if *first == key { (0, *a, *b) } else { (1, *b, *a) };
                let inward = if to > from { from + 1 } else { from.saturating_sub(1) };
                if let (Some(end), Some(next)) = (ends.get_mut(here), order.get(inward)) {
                    (*next).clone_into(end);
                }
                let spelled = match ends.as_slice() {
                    [one, other] if fold_name(one) != fold_name(other) => spell_prefix(one, Some(other)),
                    [one, ..] => spell_prefix(one, None),
                    [] => continue,
                };
                if let Some(slot) = out.get_mut(index) {
                    *slot = if is_ref {
                        format!("{spelled}{}", token.body())
                    } else {
                        spelled
                    };
                }
                continue;
            }
        }
        let follows = found.get(index + 1).map(|t| t.kind);
        if let Some(slot) = out.get_mut(index) {
            // a prefix alone before a name: the name the workbook's (measured: Excel keeps a
            // name local to the sheet that a formula names, as the workbook's)
            let prefix = if !is_ref && follows == Some(TokenKind::Name) {
                "[0]!"
            } else {
                "#REF!"
            };
            prefix.clone_into(slot);
        }
        // a prefix alone before #REF!: that goes with it
        if !is_ref && follows == Some(TokenKind::Error) {
            if let Some(slot) = out.get_mut(index + 1) {
                slot.clear();
            }
        }
    }
    changed.then(|| out.concat())
}

/// The names a formula names after a prefix of the sheet `name` alone (`Lists!Local`: names
/// local to it), case folded.
#[must_use]
pub fn local_names(text: &str, name: &str) -> Vec<String> {
    let Ok(found) = tokens(text) else {
        return Vec::new();
    };
    let key = fold_name(name);
    prefixed(&found)
        .filter(|(_, token, prefix)| {
            token.kind == TokenKind::Other && prefix.last.is_none() && fold_name(&prefix.first) == key
        })
        .filter_map(|(index, _, _)| found.get(index + 1).filter(|t| t.kind == TokenKind::Name))
        .map(|t| casefold(&t.text))
        .collect()
}

/// Whether a formula holds a structured reference to one of `tables` (names case folded).
#[must_use]
pub fn tables_named(text: &str, tables: &BTreeSet<String>) -> bool {
    tokens(text).is_ok_and(|found| {
        found
            .iter()
            .any(|t| t.kind == TokenKind::Structured && table_of(t).is_some_and(|n| tables.contains(&n)))
    })
}

/// `text` with each structured reference to one of `tables` (names case folded) as `#REF!`,
/// as Excel writes it when the table goes; `None` when there is none.
#[must_use]
pub fn drop_tables(text: &str, tables: &BTreeSet<String>) -> Option<String> {
    let found = tokens(text).ok()?;
    let mut changed = false;
    let out: Vec<&str> = found
        .iter()
        .map(|t| {
            if t.kind == TokenKind::Structured && table_of(t).is_some_and(|n| tables.contains(&n)) {
                changed = true;
                "#REF!"
            } else {
                t.text.as_str()
            }
        })
        .collect();
    changed.then(|| out.concat())
}

/// The table a structured reference names, case folded; `None` for one without
/// (`[@Price]`, inside its own table).
fn table_of(token: &Token) -> Option<String> {
    let head = token.text.split('[').next().unwrap_or_default();
    let head = head.trim_matches(ooxml_base::pystr::py_space);
    (!head.is_empty()).then(|| casefold(head))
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

    #[test]
    fn a_deleted_sheet_is_ref_and_a_run_shrinks_inward() {
        let order = ["Stock", "Lists", "Totals"];
        assert_eq!(
            delete("SUM(Stock:Lists!B2)+Lists!A1", "Lists", &order).as_deref(),
            Some("SUM(Stock!B2)+#REF!")
        );
        assert_eq!(
            delete("SUM(Stock:Totals!B2)", "Stock", &order).as_deref(),
            Some("SUM(Lists:Totals!B2)")
        );
        assert_eq!(delete("SUM(Stock:Totals!B2)", "Lists", &order), None);
        assert_eq!(delete("Lists!Local+1", "Lists", &order).as_deref(), Some("[0]!Local+1"));
        assert_eq!(delete("Lists!#REF!+1", "Lists", &order).as_deref(), Some("#REF!+1"));
        assert_eq!(local_names("Lists!Local+lists!B2+Other!X", "Lists"), ["local"]);
        assert_eq!(delete("INDIRECT(\"Lists!B2\")", "Lists", &order), None);
        assert!(refers_to("SUM(Stock:Totals!B2)", "Lists", &order));
        assert!(!refers_to("SUM(Stock!B2)", "Lists", &order));
    }

    #[test]
    fn a_table_that_goes_is_ref() {
        let tables: BTreeSet<String> = ["rates".to_owned()].into();
        assert_eq!(drop_tables("SUM(Rates[Tax])", &tables).as_deref(), Some("SUM(#REF!)"));
        assert!(tables_named("SUM(rates[Tax])", &tables));
        assert_eq!(drop_tables("SUM(Other[Tax])+[@Price]", &tables), None);
    }
}
