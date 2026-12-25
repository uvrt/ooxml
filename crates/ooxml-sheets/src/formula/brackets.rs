//! Owns: what the text between a structured reference's brackets says ([`Brackets`]: its items
//! and columns, `'` before a sign that stands for itself). Excel reads one in a formula's text and
//! one typed, or in an `INDIRECT` text, each in its own way ([`Written`]); each spelling was measured
//! (excel/observations/calculated-excel.json, the books `tables...`), and one that was not is
//! [`Unmeasured`].
//!
//! Which cells it names is `calculated/tables.rs`'s to say; [`super::typed`] writes a typed one as
//! a file holds it. Must not: know a workbook's tables, but for what a column is called.

use crate::address::column_letters;
use crate::book::Table;
use ooxml_base::pystr::casefold;

/// A spelling Excel was not measured with, there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unmeasured;

/// Where a structured reference is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Written {
    /// In a formula, as a file holds it: `@` is no sign there (`Sales[@Qty]` is `#REF!`).
    Formula,
    /// In a text for `INDIRECT`, as typed: always with its table's name.
    Text,
}

/// What stands between a reference's outer brackets.
#[derive(Debug, Default)]
pub(crate) struct Brackets {
    pub(crate) all: bool,
    pub(crate) headers: bool,
    pub(crate) data: bool,
    pub(crate) totals: bool,
    pub(crate) row: bool,
    /// The first column and the last.
    pub(crate) columns: Option<(String, String)>,
}

impl Brackets {
    /// What follows the first bracket (`Qty]`, `[#Headers],[Item]:[Qty]]`); `None`: Excel finds no
    /// reference by it.
    pub(crate) fn read(inside: &str, written: Written) -> Result<Option<Brackets>, Unmeasured> {
        let typed = written == Written::Text;
        let mut out = Brackets::default();
        let start = inside.trim_start_matches(' ');
        if let Some(own) = start.strip_prefix('@') {
            let word = own.trim_start_matches(' ');
            if !typed {
                // read as a column's name, which no unescaped `@` begins
                let is_word = !word.starts_with(['[', ']']);
                return if is_word { Ok(None) } else { Err(Unmeasured) };
            }
            out.row = true;
            if own == "]" {
                return Ok(Some(out));
            }
            if !word.starts_with('[') {
                if word.contains('\'') {
                    return Err(Unmeasured);
                }
                let name = word.strip_suffix(']').map(|word| word.trim_end_matches(' '));
                let name = name.filter(|name| !name.is_empty() && !name.contains(['[', ']', '#', '@']));
                out.columns = name.map(|name| (name.to_owned(), name.to_owned()));
                return Ok(out.columns.is_some().then_some(out));
            }
            // its columns alone: with an item, or more than one run of them, it is none
            let others = |out: &Brackets| out.all || out.headers || out.data || out.totals;
            let own = out.list(word, written)? && !others(&out) && out.columns.is_some();
            return Ok(own.then_some(out));
        }
        let reads = if start.starts_with('[') {
            if !typed && spaced(inside) {
                return Err(Unmeasured);
            }
            out.list(start, written)?
        } else if start == "]" {
            if !typed && inside != "]" {
                return Err(Unmeasured);
            }
            true
        } else {
            match piece(inside, !typed)? {
                Some((name, "]")) => out.add(name, None),
                _ => false,
            }
        };
        match reads && out.fits() {
            true => Ok(Some(out)),
            false if typed => Ok(None),
            false => Err(Unmeasured), // Excel may not open the file
        }
    }

    /// Whether its items may stand together: the data with what is beside it, or one alone.
    fn fits(&self) -> bool {
        let one = |item: bool| u8::from(item);
        one(self.all) + one(self.row) + one(self.headers) + one(self.totals) <= u8::from(!self.data)
            || (self.data && !self.all && !self.row && !(self.headers && self.totals))
    }

    /// Each `[...]` of a list, its last bracket the reference's own; whether it reads as one.
    fn list(&mut self, mut text: &str, written: Written) -> Result<bool, Unmeasured> {
        let file = written == Written::Formula;
        let mut joined = None;
        loop {
            let Some((name, rest)) = text
                .strip_prefix('[')
                .map(|text| piece(text, file))
                .transpose()?
                .flatten()
            else {
                return Ok(false);
            };
            let Some(rest) = rest.strip_prefix(']') else {
                return Ok(false);
            };
            if !self.add(name, joined) {
                return Ok(false);
            }
            let after = rest.trim_start_matches(' ');
            if after == "]" {
                return Ok(true);
            }
            // spaces beside a comma, none beside a colon
            (joined, text) = match (after.strip_prefix(','), rest.strip_prefix(':')) {
                (Some(next), _) => (Some(','), next.trim_start_matches(' ')),
                (None, Some(next)) => (Some(':'), next),
                (None, None) => return Ok(false),
            };
        }
    }

    /// The item or column `name` after the separator `joined`; whether it may stand there.
    fn add(&mut self, name: Name, joined: Option<char>) -> bool {
        let name = match name {
            Name::Item(item) if joined != Some(':') => {
                let seen = match item.to_lowercase().as_str() {
                    "#all" => &mut self.all,
                    "#headers" => &mut self.headers,
                    "#data" => &mut self.data,
                    "#totals" => &mut self.totals,
                    "#this row" => &mut self.row,
                    _ => return false,
                };
                *seen = true;
                return true;
            }
            Name::Column(name) if !name.is_empty() => name,
            _ => return false,
        };
        match (&mut self.columns, joined) {
            (None, None | Some(',')) => self.columns = Some((name.clone(), name)),
            (Some((first, last)), Some(':')) if first == last => *last = name,
            _ => return false,
        }
        true
    }
}

/// Whether `name` may be only what the sheet's column `at` is called by here: of a table with
/// columns without a name, or two of the same, those are called by their letters.
pub(crate) fn lettered(table: &Table, at: u32, name: &str) -> bool {
    let called = |letters: String| casefold(name) == casefold(&format!("Column {letters}"));
    !table.flags.is_empty() && column_letters(at).map_or(true, called)
}

/// Whether a list's text has spaces beside its brackets that no file was measured with: any but
/// those after a comma.
fn spaced(list: &str) -> bool {
    let mut before = '[';
    let (mut inner, mut escaped) = (false, false);
    for c in list.chars() {
        if !inner && c == ' ' {
            if !matches!(before, ',' | ' ') {
                return true;
            }
        } else if !escaped && matches!(c, '[' | ']') {
            inner = c == '[';
        }
        escaped = !escaped && c == '\'';
        before = c;
    }
    false
}

/// What one pair of brackets holds.
enum Name {
    /// `#Headers`, as written.
    Item(String),
    Column(String),
}

/// The text up to a bracket, `'` before each character that stands for itself, and the rest;
/// `None` where a sign stands without one. `plain`: `@` is a sign as any other (measured: a file has
/// `[[#This Row],[@ home]]` of a column `@ home`, and `[a@b]`).
fn piece(text: &str, plain: bool) -> Result<Option<(Name, &str)>, Unmeasured> {
    let item = text.starts_with('#');
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '[' | ']' => {
                let name = if item { Name::Item(out) } else { Name::Column(out) };
                return Ok(text.get(at..).map(|rest| (name, rest)));
            }
            '\'' => out.extend(chars.next().map(|(_, c)| c)),
            '#' if at > 0 => return Ok(None),
            '@' if plain => out.push(c),
            '@' if at > 0 => return Err(Unmeasured),
            '@' => return Ok(None),
            c => out.push(c),
        }
    }
    Ok(None)
}
