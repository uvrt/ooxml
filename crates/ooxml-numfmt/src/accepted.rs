//! Owns: whether Excel opens a workbook holding a custom number format code ([`refusal`]).
//!
//! Measured (Excel 16.106 Mac, en_US, 2026-12-09, crates/ooxml-oracle/excel/observations/
//! format-excel.json): a workbook whose `numFmt formatCode` has an unclosed `[`, five sections,
//! an unclosed `"`, or a `\`, `_` or `*` with no character after it is not opened as it is:
//! Excel finds unreadable content and offers to repair it (rerun with the screen unlocked).
//! Codes Excel reads in its own way are opened: `qqq` (saved as `\q\q\q`), `0.0.0`,
//! `[$-xyz]0`, `[>=abc]0`.
//!
//! Must not: judge what a code shows (`cell`, `code`).

/// Why Excel does not open a workbook holding the custom number format `code`, or `None`
/// where it does.
#[must_use]
pub fn refusal(code: &str) -> Option<&'static str> {
    let mut chars = code.chars();
    let mut separators = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if !chars.any(|n| n == '"') {
                    return Some("a quote is not closed");
                }
            }
            '[' => {
                if !chars.any(|n| n == ']') {
                    return Some("a bracket is not closed");
                }
            }
            '\\' | '_' | '*' => {
                if chars.next().is_none() {
                    return Some("a \\, _ or * has no character after it");
                }
            }
            ';' => separators += 1,
            _ => {}
        }
    }
    (separators > 3).then_some("a code has at most four sections")
}

#[cfg(test)]
mod tests {
    use super::refusal;

    #[test]
    fn the_codes_excel_does_not_open_are_refused() {
        for code in ["\"abc", "[Red", "0;0;0;0;0", "0\\", "0_", "0*"] {
            assert!(refusal(code).is_some(), "{code}");
        }
    }

    #[test]
    fn the_codes_excel_opens_are_not() {
        for code in [
            "0.0",
            "qqq",
            "0.0.0",
            "[$-xyz]0",
            "[>=abc]0",
            "0;0;0;@",
            "\"a;b\"0",
            "[Red]0;[Blue]-0",
            "0_)",
            "*-0",
            "\\;0",
        ] {
            assert_eq!(refusal(code), None, "{code}");
        }
    }
}
