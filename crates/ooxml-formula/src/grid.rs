//! Owns: the size of Excel's grid, and columns and rows as text spells them.
//!
//! Must not: read an address ([`crate::lexer`] finds references, `ooxml-sheets` reads an
//! agent's addresses).

/// The sheet's last row (Excel's grid).
pub const MAX_ROW: u32 = 1_048_576;
/// The sheet's last column, `XFD`.
pub const MAX_COLUMN: u32 = 16_384;

/// The value of ASCII `digits`, saturating (a run of digits may be longer than any number
/// it is compared with).
#[must_use]
pub fn number(digits: &str) -> u64 {
    number_of(digits.chars())
}

/// One to three ASCII letters' column number, past [`MAX_COLUMN`] too (`XFE` is 16385).
#[must_use]
pub fn column_number(letters: &str) -> u32 {
    column_of(letters.chars())
}

/// [`number`] of characters.
pub(crate) fn number_of(digits: impl Iterator<Item = char>) -> u64 {
    digits.fold(0u64, |value, c| {
        value
            .saturating_mul(10)
            .saturating_add(u64::from(c.to_digit(10).unwrap_or(0)))
    })
}

/// [`column_number`] of characters.
pub(crate) fn column_of(letters: impl Iterator<Item = char>) -> u32 {
    letters.fold(0u32, |value, c| {
        value * 26 + (u32::from(c.to_ascii_uppercase()) - u32::from('A') + 1)
    })
}

/// A column's letters written at the end of `out` (`1` is `A`, `27` is `AA`), or `false` and
/// nothing written for a number off the grid.
#[must_use]
pub fn push_column_letters(out: &mut String, index: u32) -> bool {
    if !(1..=MAX_COLUMN).contains(&index) {
        return false;
    }
    // at most three letters (XFD), last first
    let mut letters = [0u8; 3];
    let mut count = 0;
    let mut rest = index;
    while rest > 0 && count < letters.len() {
        let remainder = (rest - 1) % 26;
        rest = (rest - 1) / 26;
        if let Some(slot) = letters.get_mut(count) {
            *slot = b'A' + u8::try_from(remainder).unwrap_or(0);
        }
        count += 1;
    }
    for letter in letters.iter().take(count).rev() {
        out.push(char::from(*letter));
    }
    true
}
