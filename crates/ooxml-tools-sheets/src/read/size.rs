//! Owns: how 0.1's read tools measure and mark what they give: a value's characters as
//! compact JSON ([`size`], `_size`), and a page's cursor -- a position and the target it
//! belongs to, `row.column.crc32` ([`cursor`], [`parse_cursor`]); a read's, which may start
//! inside a cell's text, `row.column.chars.crc32` there ([`At`], [`cursor_at`],
//! [`parse_cursor_at`]).
//!
//! Must not: page anything.

use ooxml_base::pyfmt::repr_float;
use serde_json::Value;

/// Characters of `value` as compact JSON, as 0.1's `_size` counts them:
/// `json.dumps(value, ensure_ascii=False, separators=(",", ":"))`, a float as Python writes
/// it, characters as code points.
pub(crate) fn size(value: &Value) -> usize {
    match value {
        Value::Null => 4,
        Value::Bool(true) => 4,
        Value::Bool(false) => 5,
        Value::Number(n) => match n.as_f64().filter(|_| n.is_f64()) {
            Some(f) => repr_float(f).chars().count(),
            None => n.to_string().len(),
        },
        Value::String(text) => text_size(text),
        Value::Array(items) => 2 + items.iter().map(size).sum::<usize>() + items.len().saturating_sub(1),
        Value::Object(map) => {
            2 + map.iter().map(|(k, v)| text_size(k) + 1 + size(v)).sum::<usize>() + map.len().saturating_sub(1)
        }
    }
}

/// A string's characters as JSON writes it, its quotes and escapes counted.
fn text_size(text: &str) -> usize {
    2 + text.chars().map(char_size).sum::<usize>()
}

/// A character's characters in a JSON string, its escape counted.
pub(crate) fn char_size(c: char) -> usize {
    match c {
        '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
        c if u32::from(c) < 0x20 => 6,
        _ => 1,
    }
}

/// zlib's CRC-32 of `data`.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// JSON as `json.dumps(value, ensure_ascii=False, sort_keys=True)` writes it.
pub(crate) fn dumps(value: &Value, out: &mut String) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                dumps(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::from(k.as_str()).to_string());
                out.push_str(": ");
                dumps(map.get(k).unwrap_or(&Value::Null), out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// A page's start, opaque to the model: a position and the target it belongs to.
pub(crate) fn cursor(token: &str, row: usize, column: usize) -> String {
    format!("{row}.{column}.{:08x}", crc32(token.as_bytes()))
}

/// Where a read's page starts or stops: a row, a cell of it, and a character of that cell's
/// text (0: the text's start; more: the text continues there, a text too long for one page).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct At {
    /// The row, from 0.
    pub(crate) row: usize,
    /// The cell in the row, from 0.
    pub(crate) column: usize,
    /// The character in the cell's text, from 0.
    pub(crate) chars: usize,
}

impl At {
    /// The start of `row`.
    pub(crate) fn row(row: usize) -> At {
        At {
            row,
            column: 0,
            chars: 0,
        }
    }
}

/// A read's page start: [`cursor`]'s form, with the character as a third number when the
/// page starts inside a cell's text.
pub(crate) fn cursor_at(token: &str, at: At) -> String {
    if at.chars == 0 {
        return cursor(token, at.row, at.column);
    }
    format!("{}.{}.{}.{:08x}", at.row, at.column, at.chars, crc32(token.as_bytes()))
}

/// Why a cursor is refused: it is not one this tool gave, or it belongs to another target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BadCursor {
    /// Not in the form a page gives.
    Form,
    /// Given for another target.
    Other,
}

/// A cursor's position, when it was given for `token`: never one inside a cell's text.
pub(crate) fn parse_cursor(cursor: &str, token: &str) -> Result<(usize, usize), BadCursor> {
    match parse_cursor_at(cursor, token)? {
        At { row, column, chars: 0 } => Ok((row, column)),
        _ => Err(BadCursor::Form),
    }
}

/// A read's cursor's position, when it was given for `token` ([`cursor_at`]).
pub(crate) fn parse_cursor_at(cursor: &str, token: &str) -> Result<At, BadCursor> {
    let parts: Vec<&str> = cursor.split('.').collect();
    let number = |text: &str| {
        (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
            .then(|| text.parse::<usize>().ok())
            .flatten()
    };
    let (numbers, tag) = match parts.split_last() {
        Some((tag, numbers)) if (2..=3).contains(&numbers.len()) => (numbers, tag),
        _ => return Err(BadCursor::Form),
    };
    let numbers: Option<Vec<usize>> = numbers.iter().map(|n| number(n)).collect();
    let at = match numbers.as_deref() {
        Some(&[row, column]) => At { row, column, chars: 0 },
        Some(&[row, column, chars]) if chars > 0 => At { row, column, chars },
        _ => return Err(BadCursor::Form),
    };
    if *tag != format!("{:08x}", crc32(token.as_bytes())) {
        return Err(BadCursor::Other);
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sizes_count_as_python_writes_json() {
        assert_eq!(size(&json!({"a": "Stock!A1", "v": 1.5, "t": "number"})), 37);
        assert_eq!(size(&json!([1e-5, 1e16, 2.0, "é\n"])), 23);
        assert_eq!(size(&json!(null)), 4);
    }

    #[test]
    fn cursors_name_their_target() {
        // zlib.crc32(b"Log!A:C") is 0x6fdd375e (a frozen page's cursor).
        assert_eq!(cursor("Log!A:C", 50, 0), "50.0.6fdd375e");
        assert_eq!(parse_cursor("53.0.6fdd375e", "Log!A:C"), Ok((53, 0)));
        assert_eq!(parse_cursor("53.0.6fdd375e", "Log!A:D"), Err(BadCursor::Other));
        assert_eq!(parse_cursor("c3", "Log!A:C"), Err(BadCursor::Form));
    }

    #[test]
    fn a_reads_cursor_may_start_inside_a_cells_text() {
        let inside = At {
            row: 0,
            column: 2,
            chars: 11_500,
        };
        assert_eq!(cursor_at("Log!A:C", inside), "0.2.11500.6fdd375e");
        assert_eq!(parse_cursor_at("0.2.11500.6fdd375e", "Log!A:C"), Ok(inside));
        assert_eq!(cursor_at("Log!A:C", At::row(50)), "50.0.6fdd375e");
        assert_eq!(parse_cursor_at("50.0.6fdd375e", "Log!A:C"), Ok(At::row(50)));
        // Other tools' cursors never start inside a text; a zero character is not one given.
        assert_eq!(parse_cursor("0.2.11500.6fdd375e", "Log!A:C"), Err(BadCursor::Form));
        assert_eq!(parse_cursor_at("0.2.0.6fdd375e", "Log!A:C"), Err(BadCursor::Form));
    }
}
