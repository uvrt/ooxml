//! Owns: what a formula's text refers to, as far as a cell hidden from the model is concerned
//! (xlsx-agent 0.1.43's `read/reach.py`): a scan of the text for the references it holds
//! ([`references`]), so that [`Regions::formula_withheld`](super::Regions::formula_withheld)
//! can tell whether a visible cell's formula reaches a cell a declared table or a withheld
//! sheet hides. It errs on the side of reaching: what it cannot place is taken to reach
//! everything.
//!
//! What it finds (ECMA-376 Part 1, §18.17, the formula grammar, as a file stores it): cell
//! and range references, `$` or not, whole columns (`D:D`) and rows (`2:2`), each on its sheet
//! (`Log!D2`, `'Area 1'!D2`), on several (`North:South!D2`) or on the formula's own, a spill
//! reference (`C2#`) taken to run to the sheet's end; names (`NoteCells`, `Log!NoteCells`);
//! structured references (`ChecksTable[Note]`, `ChecksTable[[#This Row],[Note]]`, `[@Note]`
//! inside a table) with the column names they give; `INDIRECT`, `OFFSET` and a `:` between two
//! references that are no range's corners, which reach cells their text does not name (anywhere). String and error literals name nothing; a
//! reference into another workbook (`[1]Log!D2`) reaches none of this one's cells.
//!
//! Not a formula lexer (that is the formula engine's, which also rewrites).
//!
//! Must not: read the workbook; give a formula's text anywhere.

use crate::{MAX_COLUMN, MAX_ROW};

/// The functions whose result is a reference their arguments' text does not name.
const ANYWHERE: [&str; 2] = ["INDIRECT", "OFFSET"];

/// One end of a reference: its row and column (`None`: a whole column or row runs there),
/// each with whether it moves when the formula is filled (no `$`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Bound {
    pub(crate) row: Option<u32>,
    pub(crate) column: Option<u32>,
    pub(crate) row_moves: bool,
    pub(crate) column_moves: bool,
}

/// The sheets a reference's prefix names: one, or from one to another; `None`: the
/// formula's own.
pub(crate) type Sheets = Option<Vec<String>>;

/// One reference a formula holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reference {
    /// Cells from `first` to `last`.
    Cells { sheets: Sheets, first: Bound, last: Bound },
    /// A name, to be looked up as a defined name or a table.
    Name { sheets: Sheets, name: String },
    /// A structured reference: the table (`None`: the one the formula's cell lies in) and
    /// the column names given (none: every column).
    Table { name: Option<String>, columns: Vec<String> },
    /// Anywhere (`INDIRECT`, `OFFSET`, `:` between two references).
    Anywhere,
}

/// The references `text` (a formula, with or without its `=`) holds, in order.
pub(crate) fn references(text: &str) -> Vec<Reference> {
    let mut scan = Scan {
        text: text.chars().collect(),
        out: Vec::new(),
    };
    scan.run();
    scan.out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\' | '?')
}

struct Scan {
    text: Vec<char>,
    out: Vec<Reference>,
}

impl Scan {
    fn at(&self, i: usize) -> Option<char> {
        self.text.get(i).copied()
    }

    /// The word (`[\w.$\\?]+`) at `i`, and past it.
    fn word(&self, i: usize) -> Option<(String, usize)> {
        let mut j = i;
        while self.at(j).is_some_and(is_word) {
            j += 1;
        }
        (j > i).then(|| (gather(&self.text, i, j), j))
    }

    /// `:name!` at `i` (a 3-D reference's second sheet), and past it.
    fn three_d(&self, i: usize) -> Option<(String, usize)> {
        if self.at(i) != Some(':') {
            return None;
        }
        let mut j = i + 1;
        while self
            .at(j)
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?'))
        {
            j += 1;
        }
        (j > i + 1 && self.at(j) == Some('!')).then(|| (gather(&self.text, i + 1, j), j + 1))
    }

    fn run(&mut self) {
        let n = self.text.len();
        let mut i = 0;
        while i < n {
            match self.at(i).unwrap_or_default() {
                '"' => i = string_end(&self.text, i),
                '#' => i = error_end(&self.text, i).unwrap_or(i + 1),
                '\'' => {
                    let (name, j) = quoted(&self.text, i);
                    i = if self.at(j) == Some('!') {
                        self.after_sheet(sheets(&name), j + 1)
                    } else {
                        j
                    };
                }
                '[' => {
                    let (content, j) = bracket(&self.text, i);
                    let digits = content.trim();
                    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                        i = self.external(j);
                    } else {
                        self.out.push(table(None, &content));
                        i = j;
                    }
                }
                // between two references, whatever lies there (`T[A]:T[C]`, `A1:INDEX(...)`)
                ':' => {
                    self.out.push(Reference::Anywhere);
                    i += 1;
                }
                _ => {
                    let Some((word, j)) = self.word(i) else {
                        i += 1;
                        continue;
                    };
                    if self.at(j) == Some('!') {
                        i = self.after_sheet(sheets(&word), j + 1);
                    } else if let (Some((second, k)), false) = (self.three_d(j), is_cell(&word)) {
                        i = self.after_sheet(Some(Some(vec![word, second])), k);
                    } else {
                        i = self.reference(None, &word, j);
                    }
                }
            }
        }
    }

    /// What follows a sheet's `!`: a reference or a name on it (`None`: another workbook's
    /// sheet, noted as nothing).
    fn after_sheet(&mut self, on: Option<Sheets>, i: usize) -> usize {
        let Some((word, j)) = self.word(i) else { return i };
        match on {
            None => {
                let kept = std::mem::take(&mut self.out);
                let end = self.reference(None, &word, j);
                self.out = kept;
                end
            }
            Some(on) => self.reference(on, &word, j),
        }
    }

    /// Past another workbook's reference, after its `[n]`.
    fn external(&mut self, i: usize) -> usize {
        if self.at(i) == Some('\'') {
            let (_, j) = quoted(&self.text, i);
            return if self.at(j) == Some('!') {
                self.after_sheet(None, j + 1)
            } else {
                j
            };
        }
        let Some((_, j)) = self.word(i) else {
            return if self.at(i) == Some('!') {
                self.after_sheet(None, i + 1)
            } else {
                i
            };
        };
        if let Some((_, k)) = self.three_d(j) {
            return self.after_sheet(None, k);
        }
        if self.at(j) == Some('!') {
            return self.after_sheet(None, j + 1);
        }
        j
    }

    fn reference(&mut self, on: Sheets, word: &str, j: usize) -> usize {
        match self.at(j) {
            Some('(') => {
                let upper = word.to_uppercase();
                let function = ["_XLFN.", "_XLWS."]
                    .iter()
                    .fold(upper.as_str(), |f, p| f.strip_prefix(p).unwrap_or(f));
                if ANYWHERE.contains(&function) {
                    self.out.push(Reference::Anywhere);
                }
                return j;
            }
            Some('[') => {
                let (content, k) = bracket(&self.text, j);
                self.out.push(table(Some(word.to_owned()), &content));
                return k;
            }
            _ => {}
        }
        let first = bound(word);
        if let (Some(first), Some(':')) = (first, self.at(j)) {
            if let Some((other, end)) = self.word(j + 1) {
                if let Some(last) = bound(&other) {
                    if last.row.is_none() == first.row.is_none() && last.column.is_none() == first.column.is_none() {
                        self.out.push(Reference::Cells {
                            sheets: on,
                            first,
                            last,
                        });
                        return if self.at(end) == Some('#') { end + 1 } else { end };
                    }
                }
            }
        }
        if let Some(first) = first.filter(|b| b.row.is_some() && b.column.is_some()) {
            if self.at(j) == Some('#') {
                self.out.push(Reference::Cells {
                    sheets: on,
                    first,
                    last: Bound {
                        row: None,
                        column: None,
                        row_moves: false,
                        column_moves: false,
                    },
                });
                return j + 1;
            }
            self.out.push(Reference::Cells {
                sheets: on,
                first,
                last: first,
            });
            return j;
        }
        let starts = word
            .chars()
            .next()
            .is_some_and(|c| (c.is_alphabetic() || c == '_' || c == '\\') && !c.is_numeric());
        if starts && !matches!(word.to_uppercase().as_str(), "TRUE" | "FALSE") {
            self.out.push(Reference::Name {
                sheets: on,
                name: word.to_owned(),
            });
        }
        j
    }
}

/// Whether `word` is a cell (`$A$1`), as `_CELL` matches it.
fn is_cell(word: &str) -> bool {
    cell_parts(word).is_some()
}

/// `$?[A-Za-z]{1,3}$?\d{1,7}` whole: (column `$`, letters, row `$`, digits).
fn cell_parts(word: &str) -> Option<(bool, &str, bool, &str)> {
    let (column_fixed, rest) = dollar(word);
    let letters = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len();
    if !(1..=3).contains(&letters) {
        return None;
    }
    let (columns, rest) = rest.split_at(letters);
    let (row_fixed, digits) = dollar(rest);
    if !(1..=7).contains(&digits.len()) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((column_fixed, columns, row_fixed, digits))
}

fn dollar(text: &str) -> (bool, &str) {
    match text.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, text),
    }
}

/// A column's number from its letters; `None` past the last column.
fn column_index(letters: &str) -> Option<u32> {
    let mut n: u32 = 0;
    for c in letters.chars() {
        n = n * 26 + (u32::from(c.to_ascii_uppercase()) - u32::from('A') + 1);
    }
    (1..=MAX_COLUMN).contains(&n).then_some(n)
}

/// A cell, a column alone or a row alone, as one end of a reference.
fn bound(word: &str) -> Option<Bound> {
    if let Some((column_fixed, letters, row_fixed, digits)) = cell_parts(word) {
        return Some(Bound {
            row: digits.parse().ok(),
            column: Some(column_index(letters)?),
            row_moves: !row_fixed,
            column_moves: !column_fixed,
        });
    }
    let (fixed, rest) = dollar(word);
    if (1..=3).contains(&rest.len()) && rest.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(Bound {
            row: None,
            column: Some(column_index(rest)?),
            row_moves: false,
            column_moves: !fixed,
        });
    }
    if (1..=7).contains(&rest.len()) && rest.chars().all(|c| c.is_ascii_digit()) {
        return Some(Bound {
            row: rest.parse().ok(),
            column: None,
            row_moves: !fixed,
            column_moves: false,
        });
    }
    None
}

/// A structured reference: the table's name and the column names its specifier gives
/// (special items such as `#This Row` and `@` aside).
fn table(name: Option<String>, content: &str) -> Reference {
    let chars: Vec<char> = content.chars().collect();
    let mut items: Vec<String> = Vec::new();
    if chars.contains(&'[') {
        let mut i = 0;
        while i < chars.len() {
            if chars.get(i) == Some(&'[') {
                let (inner, j) = bracket(&chars, i);
                items.push(inner);
                i = j;
            } else {
                i += 1;
            }
        }
    } else {
        items.push(content.to_owned());
    }
    let mut columns = Vec::new();
    for item in items {
        let mut item = item.trim();
        if let Some(rest) = item.strip_prefix('@') {
            item = rest.trim();
        }
        if !item.is_empty() && !item.starts_with('#') {
            columns.push(unescape(item).trim().to_owned());
        }
    }
    Reference::Table { name, columns }
}

/// `'x` as `x` (a structured reference's escape).
fn unescape(item: &str) -> String {
    let mut out = String::with_capacity(item.len());
    let mut chars = item.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\'', Some(_)) => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

/// A quoted or bare sheet prefix as the sheets it names (`None`: another workbook's; `[0]`
/// is this one).
fn sheets(name: &str) -> Option<Sheets> {
    let mut name = name;
    if name.starts_with('[') {
        let close = name.find(']')?;
        if name[1..close].trim() != "0" {
            return None;
        }
        name = &name[close + 1..];
    }
    Some(Some(match name.split_once(':') {
        Some((first, last)) => vec![first.to_owned(), last.to_owned()],
        None => vec![name.to_owned()],
    }))
}

/// The characters of `text` from `i` to `j`, as a string.
fn gather(text: &[char], i: usize, j: usize) -> String {
    text.get(i..j).map(|t| t.iter().collect()).unwrap_or_default()
}

/// Past an error literal (`#[A-Za-z0-9/_]+[!?]?`) at `i`.
fn error_end(text: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while text
        .get(j)
        .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_'))
    {
        j += 1;
    }
    if j == i + 1 {
        return None;
    }
    if text.get(j).is_some_and(|c| matches!(c, '!' | '?')) {
        j += 1;
    }
    Some(j)
}

/// Past the string literal opening at `i` (`""` is a quote inside it).
fn string_end(text: &[char], i: usize) -> usize {
    let mut j = i + 1;
    while j < text.len() {
        if text.get(j) == Some(&'"') {
            if text.get(j + 1) == Some(&'"') {
                j += 2;
                continue;
            }
            return j + 1;
        }
        j += 1;
    }
    j
}

/// A quoted sheet name opening at `i` (`''` is a quote inside it), and past it.
fn quoted(text: &[char], i: usize) -> (String, usize) {
    let mut out = String::new();
    let mut j = i + 1;
    while j < text.len() {
        if text.get(j) == Some(&'\'') {
            if text.get(j + 1) == Some(&'\'') {
                out.push('\'');
                j += 2;
                continue;
            }
            return (out, j + 1);
        }
        out.extend(text.get(j));
        j += 1;
    }
    (out, j)
}

/// What the bracket opening at `i` holds (to its matching `]`; `'` escapes the character
/// after it), and past it.
fn bracket(text: &[char], i: usize) -> (String, usize) {
    let mut depth = 0i32;
    let mut j = i;
    while j < text.len() {
        match text.get(j).copied().unwrap_or_default() {
            '\'' => {
                j += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return (gather(text, i + 1, j), j + 1);
                }
            }
            _ => {}
        }
        j += 1;
    }
    (
        text.get(i + 1..).map(|t| t.iter().collect()).unwrap_or_default(),
        text.len(),
    )
}

/// The cells a reference reaches from every cell of a fill `rows` and `columns` beyond its
/// first: an end that moves reaches that much further (0.1's `_filled`).
pub(crate) fn filled(first: Bound, last: Bound, rows: u32, columns: u32) -> crate::Area {
    let span = |a: Option<u32>, b: Option<u32>, a_moves: bool, b_moves: bool, shift: u32, top: u32| {
        if a.is_none() && b.is_none() {
            return (1, top);
        }
        let (a, b) = (a.unwrap_or(1), b.unwrap_or(top));
        let low = a.min(b);
        let high = (a + if a_moves { shift } else { 0 }).max(b + if b_moves { shift } else { 0 });
        (low.max(1), high.min(top))
    };
    let (top, bottom) = span(first.row, last.row, first.row_moves, last.row_moves, rows, MAX_ROW);
    let (left, right) = span(
        first.column,
        last.column,
        first.column_moves,
        last.column_moves,
        columns,
        MAX_COLUMN,
    );
    crate::Area {
        first: crate::Cell { row: top, column: left },
        last: crate::Cell {
            row: bottom,
            column: right,
        },
    }
}

#[cfg(test)]
mod tests;
