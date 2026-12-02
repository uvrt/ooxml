//! Owns: the application's minimum text size for decks (`deck_format(min_text_size=...)`,
//! never a tool argument), read as pptx-agent 0.1.27's `text_minimums` reads it: one number
//! for every kind of deck text, or a mapping of `body`, `table` and `chart` to points (a kind
//! left out, or given `null`, is not checked), each between 1 and 400 points.
//!
//! Must not: check text (the ports' checks read it).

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
    fn refuses_in_pptx_agents_words() {
        assert!(text_minimums(&json!({"caption": 9}))
            .unwrap_err()
            .starts_with("min_text_size has no kind 'caption'"));
        assert!(text_minimums(&json!({})).unwrap_err().contains("empty mapping"));
        assert!(text_minimums(&json!(0.5)).unwrap_err().contains("between 1 and 400"));
        assert!(text_minimums(&json!(true)).is_err());
    }
}
