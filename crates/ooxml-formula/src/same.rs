//! Owns: a formula's text as two formulas are compared (xlsx-agent 0.1.43's
//! `formula.normalise`): the case and whitespace the grammar gives no meaning left out
//! ([`normalise`]); and a formula's text moved by rows and columns, as a shared formula's
//! member holds its group's text (0.1's `formula.shift`: [`shift`]).
//!
//! Must not: evaluate anything, or give a formula's text in a message.

use crate::grid::{column_number, push_column_letters, MAX_COLUMN, MAX_ROW};
use crate::lexer::{tokens, Token, TokenKind};

/// A reference that cannot be moved: off the grid, or not read as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShiftError;

/// The whitespace a formula's text may hold between tokens.
const SPACES: [&str; 5] = [" ", "\t", "\r", "\n", "\u{a0}"];

/// `text` (a formula, with or without its `=`) as it is compared: the case and whitespace the
/// grammar gives no meaning left out (references, names, functions, errors and numbers in
/// capitals; a space kept only where it is the intersection operator, between two
/// operands). Text the lexer cannot read is given back as it is, less its `=`.
#[must_use]
pub fn normalise(text: &str) -> String {
    let body = text.strip_prefix('=').unwrap_or(text);
    let Ok(found) = tokens(body) else {
        return body.to_owned();
    };
    let mut out = String::with_capacity(body.len());
    let mut last: Option<&Token> = None;
    let mut space = false;
    for token in &found {
        if token.kind == TokenKind::Other && SPACES.contains(&token.text.as_str()) {
            space = true;
            continue;
        }
        if space && last.is_some_and(ends_operand) && starts_operand(token) {
            out.push(' ');
        }
        space = false;
        if matches!(
            token.kind,
            TokenKind::Ref | TokenKind::Name | TokenKind::Function | TokenKind::Error | TokenKind::Number
        ) {
            out.push_str(&token.text.to_uppercase());
        } else {
            out.push_str(&token.text);
        }
        last = Some(token);
    }
    out
}

fn operand(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Ref
            | TokenKind::Name
            | TokenKind::Structured
            | TokenKind::Number
            | TokenKind::String
            | TokenKind::Error
    )
}

fn ends_operand(token: &Token) -> bool {
    operand(token) || (token.kind == TokenKind::Other && matches!(token.text.as_str(), ")" | "}"))
}

fn starts_operand(token: &Token) -> bool {
    operand(token)
        || token.kind == TokenKind::Function
        || (token.kind == TokenKind::Other && matches!(token.text.as_str(), "(" | "{"))
}

/// `text` with the relative parts of its references moved by `rows` and `columns`.
///
/// # Errors
/// [`ShiftError`] when a reference would leave the grid, or the text cannot be read.
pub fn shift(text: &str, rows: i64, columns: i64) -> Result<String, ShiftError> {
    if rows == 0 && columns == 0 {
        return Ok(text.to_owned());
    }
    let mut out = String::with_capacity(text.len());
    for token in tokens(text).map_err(|_| ShiftError)? {
        if token.kind == TokenKind::Ref {
            out.push_str(&token.sheet);
            let moved: Result<Vec<String>, ShiftError> = token
                .body()
                .split(':')
                .map(|part| moved_part(part, rows, columns))
                .collect();
            out.push_str(&moved?.join(":"));
        } else {
            out.push_str(&token.text);
        }
    }
    Ok(out)
}

/// One side of a reference (`$D10`, `D`, `10`) moved: `\$?[A-Za-z]{1,3}\$?[0-9]{1,7}`, a
/// column or a row, whole.
fn moved_part(part: &str, rows: i64, columns: i64) -> Result<String, ShiftError> {
    let (column_anchor, rest) = anchored(part);
    let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (letters, rest) = rest.split_at(letters);
    if (1..=3).contains(&letters.len()) {
        if rest.is_empty() {
            return moved_column(column_anchor, letters, columns);
        }
        let (row_anchor, digits) = anchored(rest);
        if is_row(digits) {
            return Ok(moved_column(column_anchor, letters, columns)? + &moved_row(row_anchor, digits, rows)?);
        }
    } else if letters.is_empty() && is_row(rest) {
        return moved_row(column_anchor, rest, rows);
    }
    Err(ShiftError)
}

fn anchored(text: &str) -> (&str, &str) {
    match text.strip_prefix('$') {
        Some(rest) => ("$", rest),
        None => ("", text),
    }
}

fn is_row(digits: &str) -> bool {
    (1..=7).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

fn moved_column(anchor: &str, letters: &str, columns: i64) -> Result<String, ShiftError> {
    if !anchor.is_empty() || columns == 0 {
        return Ok(format!("{anchor}{letters}"));
    }
    let index = i64::from(column_number(letters)) + columns;
    if !(1..=i64::from(MAX_COLUMN)).contains(&index) {
        return Err(ShiftError);
    }
    let mut letters = String::with_capacity(3);
    match u32::try_from(index) {
        Ok(index) if push_column_letters(&mut letters, index) => Ok(letters),
        _ => Err(ShiftError),
    }
}

fn moved_row(anchor: &str, digits: &str, rows: i64) -> Result<String, ShiftError> {
    if !anchor.is_empty() || rows == 0 {
        return Ok(format!("{anchor}{digits}"));
    }
    let number = digits.parse::<i64>().map_err(|_| ShiftError)? + rows;
    if !(1..=i64::from(MAX_ROW)).contains(&number) {
        return Err(ShiftError);
    }
    Ok(number.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_leaves_out_case_and_spaces_without_meaning() {
        assert_eq!(normalise("=sum( a1 : b2 )"), "SUM(A1:B2)");
        assert_eq!(
            normalise("vlookup(c10,Lists!$a$2:$B$5,2,false)"),
            "VLOOKUP(C10,LISTS!$A$2:$B$5,2,FALSE)"
        );
        assert_eq!(normalise("\"a b\" & x"), "\"a b\"&X");
        assert_eq!(normalise("A1:A5 B2:B3"), "A1:A5 B2:B3");
        assert_eq!(normalise("Rates[Category] 1e3"), "Rates[Category] 1E3");
        assert_eq!(normalise("=\"open"), "\"open");
    }

    #[test]
    fn shift_moves_the_relative_parts() {
        assert_eq!(shift("A1+$B$2*c3", 2, 1), Ok("B3+$B$2*D5".to_owned()));
        assert_eq!(shift("SUM(A:A)+3:4", 1, 1), Ok("SUM(B:B)+4:5".to_owned()));
        assert_eq!(shift("Stock!$A1", 4, 3), Ok("Stock!$A5".to_owned()));
        assert_eq!(shift("A1", -1, 0), Err(ShiftError));
        assert_eq!(shift("XFD1", 0, 1), Err(ShiftError));
        assert_eq!(shift("x", 0, 0), Ok("x".to_owned()));
    }
}
