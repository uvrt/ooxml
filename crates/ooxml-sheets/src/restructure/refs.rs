//! Owns: a formula's references to the restructured sheet rewritten through its [`Lines`]
//! ([`Refs::formula`]): a reference naming the sheet (or, in a formula on it, naming no
//! sheet) follows its cells; one to cells that are gone reads `#REF!` (`Grid!#REF!` with its
//! prefix); a structured reference to a deleted table column, or to a table that is gone,
//! reads `#REF!`.
//!
//! Measured (crates/ooxml-oracle/excel/observations/structure-excel.json): a 3-D run
//! (`Grid:Tail!B2`), another workbook's reference and text (`INDIRECT("Grid!B3")`) are left
//! as they are; so is a defined name's reference that is relative along the lines' axis
//! (`Rel`: `Grid!B3`), where an absolute one follows its cells ([`Refs::name`]); a range
//! relative at one end only (`$B$2:B3`) has its anchored end moved alone.
//!
//! Must not: give a formula's text in a message.

use super::lines::Lines;
use crate::book::fold_name;
use crate::formula::sheets::read_prefix;
use crate::formula::{tokens, TokenKind, Unclosed};
use ooxml_base::pystr::casefold;
use std::collections::{BTreeMap, BTreeSet};

/// What `#REF!` is written as.
pub const REF: &str = "#REF!";

/// The rewriting of one restructure.
#[derive(Debug, Clone)]
pub struct Refs<'a> {
    /// Where the lines go.
    pub lines: &'a Lines,
    /// The sheet's name as stored, folded as Excel compares names.
    pub sheet: String,
    /// Tables that are gone, by folded name.
    pub gone_tables: BTreeSet<String>,
    /// Deleted columns of tables that stay: folded table name to folded column names.
    pub gone_columns: BTreeMap<String, BTreeSet<String>>,
}

/// A formula rewritten: its new text, and whether a reference of it became `#REF!`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewritten {
    /// The new text.
    pub text: String,
    /// A reference became `#REF!`.
    pub broken: bool,
}

impl<'a> Refs<'a> {
    /// A rewriter for `sheet` (its stored name).
    #[must_use]
    pub fn new(lines: &'a Lines, sheet: &str) -> Refs<'a> {
        Refs {
            lines,
            sheet: fold_name(sheet),
            gone_tables: BTreeSet::new(),
            gone_columns: BTreeMap::new(),
        }
    }

    /// `text` with its references moved; `on_sheet`: the formula sits on the sheet, so a
    /// reference naming no sheet is one of its cells. `None` when nothing changes.
    ///
    /// # Errors
    /// [`Unclosed`] for a formula the lexer cannot read.
    pub fn formula(&self, text: &str, on_sheet: bool) -> Result<Option<Rewritten>, Unclosed> {
        self.rewrite(text, on_sheet, false)
    }

    /// A defined name's formula rewritten: as [`Refs::formula`], a reference relative along
    /// the axis left as it is, but for a range's anchored end (`$B$2:B3`), moved alone.
    ///
    /// # Errors
    /// [`Unclosed`] for a formula the lexer cannot read.
    pub fn name(&self, text: &str) -> Result<Option<Rewritten>, Unclosed> {
        self.rewrite(text, false, true)
    }

    fn rewrite(&self, text: &str, on_sheet: bool, name: bool) -> Result<Option<Rewritten>, Unclosed> {
        let found = tokens(text)?;
        let mut out = String::with_capacity(text.len());
        let mut broken = false;
        for token in &found {
            let new = match token.kind {
                TokenKind::Ref if !token.book && self.names_sheet(&token.sheet, on_sheet) => {
                    let body = token.body();
                    let moved = if name && self.relative(body) {
                        self.ends_apart(body)
                    } else {
                        Some(self.lines.body(body))
                    };
                    moved.map(|moved| match moved {
                        Some(body) => format!("{}{body}", token.sheet),
                        None => {
                            broken = true;
                            format!("{}{REF}", token.sheet)
                        }
                    })
                }
                TokenKind::Structured if self.structured_gone(&token.text) => {
                    broken = true;
                    Some(REF.to_owned())
                }
                _ => None,
            };
            out.push_str(new.as_deref().unwrap_or(&token.text));
        }
        Ok((out != text).then_some(Rewritten { text: out, broken }))
    }

    /// Whether a reference with the prefix `prefix` (as written; empty for none) names the
    /// sheet: a run of sheets never does.
    fn names_sheet(&self, prefix: &str, on_sheet: bool) -> bool {
        if prefix.is_empty() {
            return on_sheet;
        }
        read_prefix(prefix).is_some_and(|p| !p.book && p.last.is_none() && fold_name(&p.first) == self.sheet)
    }

    /// Whether a reference's body is relative along the lines' axis (a `$` missing before
    /// a row number, for rows; before a column's letters, for columns).
    fn relative(&self, body: &str) -> bool {
        body.split(':').any(|part| {
            let (column_anchor, rest) = part.strip_prefix('$').map_or((false, part), |r| (true, r));
            let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
            let digits = &rest[letters..];
            match self.lines.axis {
                super::lines::Line::Row if letters == 0 => !column_anchor,
                super::lines::Line::Row => !digits.is_empty() && !digits.starts_with('$'),
                super::lines::Line::Column => letters > 0 && !column_anchor,
            }
        })
    }

    /// A name's range of two cells relative along the axis at one end only (`$B$2:B3`, for
    /// rows): Excel moves its anchored end as a cell of its own (`#REF!` for the whole range
    /// where that cell is deleted) and leaves the relative end as written (measured:
    /// excel/observations/structure-excel.json, extra_insert_row_2, extra_insert_column_B,
    /// extra_delete_column_B). `None` where the reference stays as written (relative at both
    /// ends, or not a range of cells); else the new body, `None` inside for `#REF!`.
    fn ends_apart(&self, body: &str) -> Option<Option<String>> {
        let (first, last) = body.split_once(':')?;
        let cell = |part: &str| {
            let rest = part.trim_start_matches('$');
            let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
            letters > 0 && rest.len() > letters
        };
        if !cell(first) || !cell(last) || self.relative(first) == self.relative(last) {
            return None;
        }
        Some(if self.relative(first) {
            self.lines.body(last).map(|moved| format!("{first}:{moved}"))
        } else {
            self.lines.body(first).map(|moved| format!("{moved}:{last}"))
        })
    }

    /// Whether a structured reference (`Tbl[Score]`, `Tbl[[#This Row],[Score]]`) names a
    /// table that is gone or a column of it that is.
    fn structured_gone(&self, text: &str) -> bool {
        let Some(open) = text.find('[') else {
            return false;
        };
        let table = fold_name(&text[..open]);
        if self.gone_tables.contains(&table) {
            return true;
        }
        let Some(gone) = self.gone_columns.get(&table) else {
            return false;
        };
        columns_named(&text[open..]).iter().any(|c| gone.contains(&casefold(c)))
    }
}

/// The column names a structured reference's brackets hold (`[#This Row]` and the like left
/// out; `'` escapes the next character).
fn columns_named(spec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    let mut chars = spec.chars();
    while let Some(c) = chars.next() {
        match (c, current.as_mut()) {
            ('\'', Some(name)) => name.extend(chars.next()),
            ('[', _) => current = Some(String::new()),
            (']', Some(_)) => {
                let name = current.take().unwrap_or_default();
                let name = name.trim().trim_start_matches('@').to_owned();
                if !name.is_empty() && !name.starts_with('#') {
                    out.push(name);
                }
            }
            (_, Some(name)) => name.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::lines::Line;
    use super::*;

    #[test]
    fn the_repro_follows_the_score_column() {
        let lines = Lines::new(Line::Column, false, vec![(2, 2)]);
        let refs = Refs::new(&lines, "Controls");
        let got = refs.formula("AVERAGE(Controls!C2:C3)", false).unwrap().unwrap();
        assert_eq!(got.text, "AVERAGE(Controls!B2:B3)");
        assert!(!got.broken);
        let got = refs.formula("Controls!B2+'Other'!B2+B2", false).unwrap().unwrap();
        assert_eq!(got.text, "Controls!#REF!+'Other'!B2+B2");
        assert!(got.broken);
        assert_eq!(
            refs.formula("SUM(Controls:Tail!B2)+INDIRECT(\"Controls!C2\")", false),
            Ok(None)
        );
        assert_eq!(refs.formula("B2*2", true).unwrap().unwrap().text, "#REF!*2");
        assert_eq!(refs.name("Controls!C3"), Ok(None));
        assert_eq!(refs.name("Controls!$C$3").unwrap().unwrap().text, "Controls!$B$3");
    }

    #[test]
    fn a_names_range_relative_at_one_end_moves_its_anchored_end_alone() {
        // (Excel: extra_insert_row_2, extra_insert_column_B, extra_delete_column_B)
        let rows = Lines::new(Line::Row, true, vec![(2, 2)]);
        let refs = Refs::new(&rows, "Data");
        assert_eq!(refs.name("Data!$B$2:B3").unwrap().unwrap().text, "Data!$B$3:B3");
        assert_eq!(refs.name("Data!B2:B3"), Ok(None));
        let columns = Lines::new(Line::Column, true, vec![(2, 2)]);
        let refs = Refs::new(&columns, "Data");
        assert_eq!(refs.name("Data!$B$2:B3").unwrap().unwrap().text, "Data!$C$2:B3");
        let columns = Lines::new(Line::Column, false, vec![(2, 2)]);
        let refs = Refs::new(&columns, "Data");
        let got = refs.name("Data!$B$2:B3").unwrap().unwrap();
        assert_eq!(got.text, "Data!#REF!");
        assert!(got.broken);
    }

    #[test]
    fn a_structured_reference_to_a_deleted_column_breaks() {
        let lines = Lines::new(Line::Column, false, vec![(3, 3)]);
        let mut refs = Refs::new(&lines, "Grid");
        refs.gone_columns
            .insert(fold_name("Tbl"), [casefold("Score")].into_iter().collect());
        assert_eq!(
            refs.formula("SUM(Tbl[Score])", false).unwrap().unwrap().text,
            "SUM(#REF!)"
        );
        assert_eq!(refs.formula("SUM(Tbl[Id])", false), Ok(None));
        assert_eq!(columns_named("[[#This Row],[Sc']ore]]"), vec!["Sc]ore".to_owned()]);
    }
}
