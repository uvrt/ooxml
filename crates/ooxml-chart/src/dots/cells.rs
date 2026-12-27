//! Owns: a run of cells down one column as a chart's formula names it (`Sheet1!$A$2:$A$6`).
//!
//! Must not: read a formula of another shape (it is `None`: not a chart written here).

use crate::edit::create::parts::letters;

/// Cells of one column, the sheet as the formula spells it (`'My data'`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cells {
    pub(crate) sheet: String,
    pub(crate) column: u32,
    pub(crate) first: u32,
    pub(crate) last: u32,
}

/// `$A$2` as its column and row, from 1.
fn cell(written: &str) -> Option<(u32, u32)> {
    let plain: String = written.chars().filter(|c| *c != '$').collect();
    let split = plain.find(|c: char| c.is_ascii_digit())?;
    let (column, row) = plain.split_at_checked(split)?;
    if column.is_empty() || column.len() > 3 || !column.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let number = column.bytes().fold(0, |n, b| n * 26 + u32::from(b - b'A') + 1);
    Some((number, row.parse().ok().filter(|r| *r > 0)?))
}

impl Cells {
    pub(crate) fn parse(formula: &str) -> Option<Cells> {
        let (sheet, area) = formula.rsplit_once('!')?;
        let (from, to) = area.split_once(':').unwrap_or((area, area));
        let ((column, first), (other, last)) = (cell(from)?, cell(to)?);
        (column == other && first <= last && !sheet.contains(',')).then(|| Cells {
            sheet: sheet.to_owned(),
            column,
            first,
            last,
        })
    }

    /// Whether `other` is over the same rows of the same sheet.
    pub(crate) fn beside(&self, other: &Cells) -> bool {
        self.at(other.column) == *other
    }

    /// The same rows in column `column`.
    pub(crate) fn at(&self, column: u32) -> Cells {
        Cells { column, ..self.clone() }
    }

    /// `$A$2:$A$6`.
    pub(crate) fn area(&self) -> String {
        let (column, first, last) = (letters(self.column), self.first, self.last);
        if first == last {
            format!("${column}${first}")
        } else {
            format!("${column}${first}:${column}${last}")
        }
    }

    /// The chart formula of the cells.
    pub(crate) fn formula(&self) -> String {
        format!("{}!{}", self.sheet, self.area())
    }

    /// The chart formula of the cell over them.
    pub(crate) fn header(&self) -> String {
        format!(
            "{}!${}${}",
            self.sheet,
            letters(self.column),
            self.first.saturating_sub(1)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Cells;

    #[test]
    fn a_column_of_cells_is_read_and_written_the_same() {
        for formula in ["Sheet1!$A$2:$A$6", "'My ! data'!$AB$3", "Sheet1!$C$2:$C$4"] {
            assert_eq!(Cells::parse(formula).map(|c| c.formula()).as_deref(), Some(formula));
        }
        for other in [
            "Sheet1!$A$2:$B$6",
            "(Sheet1!$A$2,Sheet1!$A$4)",
            "Names",
            "",
            "Sheet1!A",
            "Sheet1!$A$0",
        ] {
            assert_eq!(Cells::parse(other), None, "{other}");
        }
    }
}
