//! Owns: a formula known by its text ([`Alike`]): one written as the last one read in its column,
//! but for the rows its relative references name, each as far from its own row as the other's
//! from that. Filled down, a formula is then read into tokens once and not once a cell.
//!
//! **Why it is the same formula.** Every other character is the same one at the same place:
//! function and sheet names, strings, numbers, columns, whole columns, rows with a `$`. A row
//! compared by its number stands in what was read as a reference, between the same characters,
//! and is again a row of the grid in its plainest form: the lexer, which looks at no more of
//! such digits than that, reads the same tokens.
//!
//! Must not: take a text that is not ASCII or is long, or a formula that did not read.

use crate::grid::MAX_ROW;
use crate::parse::Formula;
use crate::value::Cell;
use std::sync::Arc;

/// How many columns' last formulas are known, a column in the place of its number.
const COLUMNS: usize = 64;
/// The most bytes of a text kept to compare with.
const MOST: usize = 512;

/// The digits of a row without `$` in a reference: where they are in the text, and how far the
/// row is from the formula's.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Row {
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) offset: i32,
}

#[derive(Debug, Default)]
struct Last {
    column: u32,
    text: String,
    rows: Vec<Row>,
    formula: Option<Arc<Formula>>,
}

/// The last formula read in each of the last columns.
#[derive(Debug, Default)]
pub(crate) struct Alike(Vec<Last>);

impl Alike {
    fn place(column: u32) -> usize {
        column as usize % COLUMNS
    }

    /// The formula `text` is in the cell `at`, where it is written as the last one there.
    pub(crate) fn get(&self, text: &str, at: Cell) -> Option<Arc<Formula>> {
        let last = self.0.get(Alike::place(at.column))?;
        let formula = last.formula.as_ref().filter(|_| last.column == at.column)?;
        let (known, text) = (last.text.as_bytes(), text.as_bytes());
        // how far each text is known to be the same
        let (mut old, mut new) = (0, 0);
        for row in &last.rows {
            let same = known.get(old..row.from)?;
            let digits = text.get(new..)?.strip_prefix(same)?;
            let (number, length) = row_number(digits)?;
            if i64::from(number) - i64::from(at.row) != i64::from(row.offset) {
                return None;
            }
            (old, new) = (row.to, new + same.len() + length);
        }
        (known.get(old..)? == text.get(new..)?).then(|| Arc::clone(formula))
    }

    /// `formula`, what `text` read as in the cell `at`, kept as the last one; `rows`: the relative
    /// rows of its references, in its order.
    pub(crate) fn keep(&mut self, text: &str, at: Cell, rows: &[Row], formula: &Arc<Formula>) {
        if text.len() > MOST || !text.is_ascii() {
            return;
        }
        if self.0.is_empty() {
            self.0.resize_with(COLUMNS, Last::default);
        }
        if let Some(last) = self.0.get_mut(Alike::place(at.column)) {
            last.column = at.column;
            last.text.clear();
            last.text.push_str(text);
            last.rows.clear();
            last.rows.extend_from_slice(rows);
            last.formula = Some(Arc::clone(formula));
        }
    }

    /// The bytes of the texts and rows it keeps.
    pub(crate) fn bytes(&self) -> usize {
        let one = |last: &Last| size_of::<Last>() + last.text.capacity() + last.rows.capacity() * size_of::<Row>();
        self.0.iter().map(one).sum()
    }
}

/// The row `text` starts with, all its digits, and how many: in its plainest form, on the grid.
fn row_number(text: &[u8]) -> Option<(u32, usize)> {
    let (mut number, mut length) = (0_u32, 0);
    while let Some(digit) = text.get(length).filter(|b| b.is_ascii_digit()) {
        number = number * 10 + u32::from(digit - b'0');
        length += 1;
        if number == 0 || number > MAX_ROW {
            return None;
        }
    }
    (length > 0).then_some((number, length))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Formulas;

    struct Dice(u64);
    impl Dice {
        fn below(&mut self, n: u32) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from(self.0 >> 33).unwrap() % n
        }

        fn of<'t>(&mut self, all: &[&'t str]) -> &'t str {
            all[self.below(u32::try_from(all.len()).unwrap()) as usize]
        }
    }

    /// What formulas are made of: `#` a row of digits, written from the formula's row, or any.
    const PIECES: [&str; 56] = [
        "A#",
        "$B#",
        "C$#",
        "$D$#",
        "A#:B#",
        "A$#:B#",
        "A:C",
        "$A:$C",
        "#:#",
        "$#:#",
        "S#!A#",
        "'It''s #'!A#",
        "'S #'!#:#",
        "S#:S#!B#",
        "[1]S!A#",
        "[#]S!A#",
        "\"A#\"",
        "\"\"\"#\"\"\"",
        "R#C#",
        "R[#]C[#]",
        "RC#",
        "R#",
        "LOG10(#)",
        "LOG10(A#)",
        "A#B",
        "A#.5",
        "A#_",
        "A#?",
        "A#(",
        "ABCD#",
        "XFD#",
        "XFE#",
        "A0",
        "A00#",
        "A#0000",
        "#",
        "#.#",
        "#E#",
        ".#",
        "1E+#",
        "Name#",
        "T[c#]",
        "T[[#This Row],[#]]",
        "A#!B#",
        "é#",
        "é!A#",
        "A#:INDEX(A#,1)",
        "SUMIF(A#:A#,#,B#:B#)",
        "A#:C",
        "A:A#",
        "#REF!",
        "A##",
        "{#,#}",
        "SUM(A# B#)",
        "_xlfn.F#(A#)",
        "a#",
    ];

    fn written(template: &str, row: u32, dice: &mut Dice) -> String {
        let mut out = String::new();
        for c in template.chars() {
            if c != '#' {
                out.push(c);
                continue;
            }
            match dice.below(40) {
                0 => out += &dice.below(2_000_000).to_string(),
                1 => out += dice.of(&["0", "01", "1048576", "1048577", "12345678", "7"]),
                _ => out += &row.to_string(),
            }
        }
        out
    }

    #[test]
    fn a_formula_known_by_its_text_is_the_one_reading_it_gives() {
        let (mut dice, mut formulas, mut met) = (Dice(3), Formulas::default(), 0);
        for case in 0..6_000 {
            let mut template = String::new();
            for n in 0..=dice.below(4) {
                if n > 0 {
                    template += dice.of(&["+", "*", ",", " ", "&", "", ":", "=", "%", "^-", "\u{a0}"]);
                }
                template += dice.of(&PIECES);
            }
            let column = 1 + dice.below(3) * 32;
            let first = 1 + dice.below(120);
            for down in 0..4 {
                let row = first + down * (1 + dice.below(40));
                let at = Cell { sheet: 0, row, column };
                let text = written(&template, row, &mut dice);
                let bare = text.strip_prefix('=').unwrap_or(&text);
                met += u32::from(formulas.alike.get(bare, at).is_some());
                let (known, read) = (formulas.read(&text, at), Formulas::default().read(&text, at));
                assert_eq!(
                    format!("{known:?}"),
                    format!("{read:?}"),
                    "case {case}: {text} at {row}"
                );
            }
        }
        assert!(met > 1_000, "{met} known by their text");
    }

    #[test]
    fn formulas_filled_down_are_known_and_nothing_else_is() {
        let read = |texts: [(&str, u32, u32); 2]| {
            let mut formulas = Formulas::default();
            let at = |row, column| Cell { sheet: 0, row, column };
            let [(first, row, column), (then, next, beside)] = texts;
            formulas.read(first, at(row, column));
            formulas.alike.get(then, at(next, beside)).is_some()
        };
        for (first, then) in [
            ("SUM(A9:B9)*$D$1", "SUM(A10:B10)*$D$1"),
            ("'S 9'!A9&\"A9\"", "'S 9'!A10&\"A9\""),
            ("SUM(9:9)+A:A+Tax", "SUM(10:10)+A:A+Tax"),
            ("1+2", "1+2"),
        ] {
            assert!(read([(first, 9, 3), (then, 10, 3)]), "{then}");
            assert!(!read([(first, 9, 3), (then, 10, 4)]), "{then}: another column");
            assert!(
                !read([(first, 9, 3), (then, 10, 3 + 64)]),
                "{then}: another column in its place"
            );
        }
        for (first, then) in [
            ("A9", "A9"),
            ("A9", "A010"),
            ("A9", "A10B"),
            ("A9", "a10"),
            ("A$9", "A$10"),
            ("\"A9\"", "\"A10\""),
            ("S9!A9", "S10!A10"),
            ("A9+9", "A10+10"),
            ("LOG10(A9)", "LOG11(A10)"),
            ("R9C9", "R10C10"),
        ] {
            assert!(!read([(first, 9, 3), (then, 10, 3)]), "{then}");
        }
    }
}
