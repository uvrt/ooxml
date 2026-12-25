//! Owns: a formula's structured references as a person types them, written as a file holds them
//! ([`Tables::stored`]): `[@Qty]` and `[@[Qty]:[Cost]]` become `Sales[[#This Row],[Qty]]` and
//! `Sales[[#This Row],[Qty]:[Cost]]`, and one without a table's name gets the name of the table
//! around its cell. Excel does this as a formula is entered; from a file it reads `[@Qty]` as
//! `#REF!`, or does not open it (excel/observations/typed-formulas-excel.json).
//!
//! What a file may hold stays as written, so that a formula read and written back is the same;
//! text in quotes is no reference, an `INDIRECT` text neither.
//!
//! The other names in it, a function's newer than the file format among them, are [`held`]'s; what a
//! text between brackets says is [`Brackets`]'s to read. Must not: tell a hidden column
//! from one that is not there, or give a formula's text in a message.

use super::brackets::{lettered, Brackets, Written};
use super::names::{held, unmeasured};
use super::{read_prefix, Prefix};
use crate::book::{DefinedName, Table};
use crate::source::Regions;
use crate::{Area, Cell};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_formula::{tokens, TokenKind};

/// The most names a message lists.
const MOST_NAMES: usize = 20;
const OUTSIDE: &str = "[Column] and [@Column] without a table's name stand only in a cell of an Excel table: name the \
                       table, as Sales[[#This Row],[Qty]], or refer to cells, as D10*2";
const UNREAD: &str =
    "a reference to a table Excel does not take: write Sales[Qty] for a column, Sales[@[Qty]] for its \
                      cell in the formula's row, Sales[@[Qty]:[Cost]] for more columns; a ' goes before each of \
                      [ ] # ' in a column's name";

/// The Excel tables a formula may name, as they are once the call's cells are written, and the
/// names the workbook defines.
#[derive(Debug, Default)]
pub struct Tables<'a>(Vec<Shown<'a>>, &'a [DefinedName]);

/// A table the call makes or grows, as its cells' write leaves it.
#[derive(Debug, Clone, Copy)]
pub struct After<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its sheet's name.
    pub sheet: &'a str,
    /// Its cells.
    pub area: Area,
    /// Its columns.
    pub columns: &'a [String],
}

/// A table on a sheet the model sees.
#[derive(Debug)]
struct Shown<'a> {
    name: &'a str,
    sheet: &'a str,
    area: Area,
    /// `None`: hidden, or called by its letter.
    columns: Vec<Option<&'a str>>,
}

impl<'a> Tables<'a> {
    /// `tables`, but for what `regions` hides.
    #[must_use]
    pub fn of(tables: &'a [Table], regions: &Regions) -> Tables<'a> {
        let seen = tables.iter().filter(|t| !regions.sheet_withheld(&t.sheet));
        let shown = seen.filter_map(|table| {
            let area = table.area?;
            let hidden = regions.withheld(&table.sheet);
            let named = |(column, name): (u32, &'a String)| {
                let meets = |h: &Area| {
                    (h.first.column..=h.last.column).contains(&column)
                        && h.first.row <= area.last.row
                        && area.first.row <= h.last.row
                };
                (!lettered(table, column, name) && !hidden.iter().any(meets)).then_some(name.as_str())
            };
            Some(Shown {
                name: &table.name,
                sheet: &table.sheet,
                area,
                columns: (area.first.column..).zip(&table.columns).map(named).collect(),
            })
        });
        Tables(shown.collect(), &[])
    }

    /// These with the names the workbook defines.
    #[must_use]
    pub fn named(self, names: &'a [DefinedName]) -> Tables<'a> {
        Tables(self.0, names)
    }

    /// These with `after`.
    #[must_use]
    pub fn with(mut self, after: After<'a>) -> Tables<'a> {
        match self.0.iter_mut().find(|t| casefold(t.name) == casefold(after.name)) {
            Some(grown) => grown.area = after.area,
            None => self.0.push(Shown {
                name: after.name,
                sheet: after.sheet,
                area: after.area,
                columns: after.columns.iter().map(|c| Some(c.as_str())).collect(),
            }),
        }
        self
    }

    /// Whether `text`, a formula as a file holds it, calls a function that Excel may not know.
    #[must_use]
    pub fn unmeasured(&self, text: &str) -> bool {
        unmeasured(text, self.1)
    }

    /// `text`, a formula typed in `cell` of `sheet`, as a file holds it; `None` where that is
    /// `text` itself.
    ///
    /// # Errors
    /// Why it cannot be written, and what can.
    pub fn stored(&self, text: &str, (sheet, cell): (&str, Cell)) -> Result<Option<String>, String> {
        let found = tokens(text).map_err(|error| error.message().to_owned())?;
        let mut out = String::with_capacity(text.len());
        let mut before = "";
        for (n, (token, held)) in found.iter().zip(held(&found, self.1)).enumerate() {
            // `[Book.xlsx]Sheet1!A1`, `[1]!Sales[Qty]`: another workbook's
            let names_book =
                token.text.starts_with('[') && found.get(n + 1).is_some_and(|next| next.kind != TokenKind::Other);
            let prefix = before.ends_with('!').then(|| read_prefix(before));
            let in_book = matches!(&prefix, Some(None)) || matches!(&prefix, Some(Some(p)) if p.book);
            if token.kind != TokenKind::Structured || names_book || in_book || held.text.is_some() {
                out.push_str(held.text.as_deref().unwrap_or(&token.text));
            } else {
                if let Some(Some(prefix)) = prefix {
                    if !self.on_its_sheet(&prefix, &token.text) {
                        return Err(UNREAD.to_owned());
                    }
                    out.truncate(out.len() - before.len()); // Excel leaves its sheet out
                }
                let new = self.reference(&token.text, (sheet, cell))?;
                out.push_str(new.as_deref().unwrap_or(&token.text));
            }
            out.extend(std::iter::repeat_n(')', held.closes));
            before = &token.text;
        }
        Ok((out != text).then_some(out))
    }

    /// Whether `prefix` (`Data!`) names the sheet of the table `text` names.
    fn on_its_sheet(&self, prefix: &Prefix, text: &str) -> bool {
        let name = casefold(text.split_once('[').map_or(text, |(name, _)| name));
        let table = self.0.iter().find(|t| casefold(t.name) == name);
        prefix.last.is_none() && table.is_some_and(|t| casefold(t.sheet) == casefold(&prefix.first))
    }

    fn reference(&self, text: &str, (sheet, cell): (&str, Cell)) -> Result<Option<String>, String> {
        let Some((name, inside)) = text.split_once('[') else {
            return Ok(None);
        };
        let given = |written| Brackets::read(inside, written);
        if name.ends_with(' ') {
            return Err(UNREAD.to_owned());
        }
        let held = given(Written::Formula).ok().flatten().filter(|_| !name.is_empty());
        // a file's, unless a column would have to begin with the sign
        if held.is_some() && !inside.contains("[@") {
            return Ok(None);
        }
        let brackets = match held.map_or_else(|| given(Written::Text), |held| Ok(Some(held))) {
            Ok(Some(brackets)) => brackets,
            // a spelling not measured: a file's own, for all that is known
            Err(_) if !name.is_empty() && !inside.trim_start().starts_with('@') => return Ok(None),
            _ => return Err(UNREAD.to_owned()),
        };
        let table = if name.is_empty() {
            let around = |t: &&Shown<'_>| casefold(t.sheet) == casefold(sheet) && t.area.contains(cell);
            self.0.iter().find(around).ok_or(OUTSIDE)?
        } else {
            let folded = casefold(name);
            let named = self.0.iter().find(|t| casefold(t.name) == folded);
            named.ok_or_else(|| {
                format!(
                    "no table of that name; the tables are {}",
                    listed(self.0.iter().map(|t| t.name))
                )
            })?
        };
        table.spelled(&brackets).map(Some)
    }
}

impl Shown<'_> {
    /// `brackets` with this table's name, as Excel writes them.
    fn spelled(&self, brackets: &Brackets) -> Result<String, String> {
        let items = [
            (brackets.all, "[#All]"),
            (brackets.headers, "[#Headers]"),
            (brackets.data, "[#Data]"),
            (brackets.totals, "[#Totals]"),
            (brackets.row, "[#This Row]"),
        ];
        let mut parts: Vec<String> = items
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, item)| (*item).to_owned())
            .collect();
        let mut single = parts.len() == 1;
        if let Some((first, last)) = &brackets.columns {
            single = parts.is_empty() && first == last;
            let (first, last) = (self.column(first, single)?, self.column(last, single)?);
            parts.push(if first == last {
                first
            } else {
                format!("{first}:{last}")
            });
        }
        let name = self.name;
        Ok(match parts.join(",") {
            one if single => format!("{name}{one}"),
            inside => format!("{name}[{inside}]"),
        })
    }

    /// `[Unit '#''x']]`: the column `name` in its brackets, `alone` between the reference's (only
    /// there `@` is a sign of its own).
    fn column(&self, name: &str, alone: bool) -> Result<String, String> {
        let folded = casefold(name);
        let mut shown = self.columns.iter().flatten();
        let Some(column) = shown.find(|c| casefold(c) == folded) else {
            let names = listed(self.columns.iter().flatten().copied());
            return Err(format!(
                "{} has no such column that you see; its columns are {names}",
                self.name
            ));
        };
        let mut out = String::from("[");
        for c in column.chars() {
            if matches!(c, '[' | ']' | '#' | '\'') || (alone && c == '@') {
                out.push('\'');
            }
            out.push(c);
        }
        Ok(out + "]")
    }
}

/// `['Item', 'Qty', 3 more]`.
fn listed<'n>(names: impl Iterator<Item = &'n str>) -> String {
    let names: Vec<String> = names.map(repr_str).collect();
    let mut shown: Vec<String> = names.iter().take(MOST_NAMES).cloned().collect();
    if names.len() > MOST_NAMES {
        shown.push(format!("{} more", names.len() - MOST_NAMES));
    }
    format!("[{}]", shown.join(", "))
}
