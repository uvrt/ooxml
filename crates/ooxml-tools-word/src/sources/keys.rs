//! Owns: keys in key order (docx-agent's `table_sync.natural`); keys compared loosely are
//! `ooxml_tools::keys`' ([`loose_key`]), one rule every tool that matches keys shares.
//!
//! Must not: guess more than that (no spelling corrections, no reordering).

pub(crate) use ooxml_tools::keys::{loose_key, Run};

/// One part of a key's sort order (`natural`): a run of digits as its number (before any
/// text, as Python's `(0, n, "")` sorts before `(1, 0, text)`), the rest as text with its
/// case folded.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    /// A number (beyond `u128`, the largest).
    Number(u128),
    /// Text, case folded.
    Text(String),
}

/// A key's sort order (docx-agent's `table_sync.natural`): its runs of digits as numbers,
/// the rest as text, the case aside.
pub(crate) fn natural(key: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut run = String::new();
    let mut digits = false;
    let mut flush = |run: &mut String, digits: bool| {
        if run.is_empty() {
            return;
        }
        let text = std::mem::take(run);
        out.push(if digits {
            Part::Number(
                text.chars()
                    .filter_map(|c| c.to_digit(10))
                    .fold(0u128, |n, d| n.saturating_mul(10).saturating_add(u128::from(d))),
            )
        } else {
            Part::Text(ooxml_word_model::docx::casefold(&text))
        });
    };
    for c in key.chars() {
        let is = c.is_ascii_digit();
        if is != digits {
            flush(&mut run, digits);
            digits = is;
        }
        run.push(c);
    }
    flush(&mut run, digits);
    out
}

#[cfg(test)]
mod tests {
    use super::natural;

    #[test]
    fn keys_sort_with_their_numbers_as_numbers() {
        assert!(natural("K-9") < natural("K-10"));
        assert!(natural("a2") < natural("B1"));
        assert!(natural("10") < natural("x"));
        assert!(natural("Q7-001") < natural("Q7-002"));
    }
}
