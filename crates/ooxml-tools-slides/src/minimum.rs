//! Owns: the application's minimum text size for decks (`deck_format(min_text_size=...)`,
//! never a tool argument), read as pptx-agent 0.1.27's `text_minimums` reads it: one number
//! for every kind of deck text, or a mapping of `body`, `table` and `chart` to points (a kind
//! left out, or given `null`, is not checked), each between 1 and 400 points; and its minimum
//! contrast ([`MinContrast`]: `deck_format(min_contrast=..., min_contrast_large=...)`, or a
//! `check`'s own `contrast`).
//!
//! Must not: check text (the ports' checks read it).

use ooxml_base::pyfmt::{fixed6_trimmed, round2};
use ooxml_colour::wcag::{is_large, LARGE_SHARE};
use serde_json::Value;
use std::collections::BTreeMap;

/// The kinds of deck text a minimum names: shapes, text boxes and placeholders; table cells;
/// a chart's text.
pub const TEXT_KINDS: [&str; 3] = ["body", "table", "chart"];

/// The minimum by kind of text, points; empty: no minimum.
pub type TextMinimums = BTreeMap<String, f64>;

/// `value` read as the minimum by kind (`null`: none).
///
/// # Errors
/// pptx-agent's words for a kind it does not have, an empty mapping, or a size that is not a
/// number of points between 1 and 400.
pub fn text_minimums(value: &Value) -> Result<TextMinimums, String> {
    match value {
        Value::Null => Ok(TextMinimums::new()),
        Value::Object(kinds) => {
            if let Some(unknown) = kinds.keys().find(|k| !TEXT_KINDS.contains(&k.as_str())) {
                return Err(format!(
                    "min_text_size has no kind '{unknown}'; the kinds are {} (a kind left out is not checked)",
                    TEXT_KINDS.join(", ")
                ));
            }
            if kinds.is_empty() {
                return Err(
                    "min_text_size is an empty mapping; name body, table or chart, or give None for no minimum"
                        .to_owned(),
                );
            }
            kinds
                .iter()
                .filter(|(_, given)| !given.is_null())
                .map(|(kind, given)| Ok((kind.clone(), points(given)?)))
                .collect()
        }
        given => {
            let points = points(given)?;
            Ok(TEXT_KINDS.iter().map(|k| ((*k).to_owned(), points)).collect())
        }
    }
}

fn points(given: &Value) -> Result<f64, String> {
    given
        .as_f64()
        .filter(|p| !given.is_boolean() && (1.0..=400.0).contains(p))
        .ok_or_else(|| {
            format!(
                "min_text_size {given}: points between 1 and 400, a mapping of body, table and chart to points, or \
                 None for no minimum"
            )
        })
}

/// The ratio WCAG 2 holds a graphic to, of any size (1.4.11).
const GRAPHIC: f64 = 3.0;

/// The contrast ratio a text is held to: `text`:1, and `large`:1 for WCAG's large text (18 pt,
/// or 14 pt bold: [`is_large`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinContrast {
    /// Any text's.
    pub text: f64,
    /// Large text's.
    pub large: f64,
}

impl MinContrast {
    /// A `check`'s own `contrast`: large text held to two thirds of it.
    #[must_use]
    pub fn of(text: f64) -> MinContrast {
        MinContrast {
            text,
            large: text * LARGE_SHARE,
        }
    }

    /// The application's setting: `text` (`null`: none) and `large` (`null`: two thirds of `text`,
    /// two decimals: 3 for 4.5).
    ///
    /// # Errors
    /// A ratio that is no number from 1 to 21, or `large` without `text`.
    pub fn given(text: &Value, large: &Value) -> Result<Option<MinContrast>, String> {
        let ratio = |name: &str, given: &Value| match given {
            Value::Null => Ok(None),
            given => given
                .as_f64()
                .filter(|r| (1.0..=21.0).contains(r))
                .map(Some)
                .ok_or_else(|| {
                    format!("{name} {given}: a contrast ratio between 1 and 21 (4.5 is WCAG's), or None for no minimum")
                }),
        };
        match (ratio("min_contrast", text)?, ratio("min_contrast_large", large)?) {
            (Some(text), large) => Ok(Some(MinContrast {
                text,
                large: large.unwrap_or_else(|| round2(text * LARGE_SHARE)),
            })),
            (None, None) => Ok(None),
            (None, Some(_)) => {
                Err("min_contrast_large is large text's part of min_contrast; give min_contrast too".to_owned())
            }
        }
    }

    /// The ratio text of `size` points, `bold` or not, is held to.
    #[must_use]
    pub fn held_to(self, size: f64, bold: bool) -> f64 {
        if is_large(size, bold) {
            self.large
        } else {
            self.text
        }
    }

    /// The ratio symbols are held to, which are graphics and no text: WCAG 1.4.11's 3, or the
    /// text's own minimum where that is lower.
    #[must_use]
    pub fn graphic(self) -> f64 {
        self.text.min(GRAPHIC)
    }

    /// What a note says large text is held to.
    pub(crate) fn large_said(self) -> String {
        if (self.large - self.text * LARGE_SHARE).abs() < 0.005 {
            "2/3 of the threshold".to_owned()
        } else {
            format!("{}:1", fixed6_trimmed(self.large))
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_one_number_or_a_mapping() {
        assert!(text_minimums(&Value::Null).unwrap().is_empty());
        let all = text_minimums(&json!(12)).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all["chart"], 12.0);
        let some = text_minimums(&json!({"body": 12, "table": null})).unwrap();
        assert_eq!(some, TextMinimums::from([("body".to_owned(), 12.0)]));
    }

    #[test]
    fn a_minimum_contrast_holds_large_text_to_two_thirds_or_to_what_it_says() {
        let given = |text: Value, large: Value| MinContrast::given(&text, &large);
        assert_eq!(given(json!(null), json!(null)), Ok(None));
        let wcag = given(json!(4.5), json!(null)).unwrap().unwrap();
        assert_eq!((wcag.text, wcag.large), (4.5, 3.0));
        assert_eq!((wcag.held_to(17.0, true), wcag.held_to(17.0, false)), (3.0, 4.5));
        assert_eq!(wcag.large_said(), "2/3 of the threshold");
        let own = given(json!(7), json!(4.5)).unwrap().unwrap();
        assert_eq!((own.held_to(18.0, false), own.large_said().as_str()), (4.5, "4.5:1"));
        assert!(given(json!(0.5), json!(null)).unwrap_err().contains("between 1 and 21"));
        assert!(given(json!(true), json!(null)).is_err());
        assert!(given(json!(null), json!(3))
            .unwrap_err()
            .contains("give min_contrast too"));
    }

    #[test]
    fn refuses_in_pptx_agents_words() {
        assert!(text_minimums(&json!({"caption": 9}))
            .unwrap_err()
            .starts_with("min_text_size has no kind 'caption'"));
        assert!(text_minimums(&json!({})).unwrap_err().contains("empty mapping"));
        assert!(text_minimums(&json!(0.5)).unwrap_err().contains("between 1 and 400"));
        assert!(text_minimums(&json!(true)).is_err());
    }
}
