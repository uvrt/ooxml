//! Owns: the application's asset catalogue as a tool reads it (ooxml-edit's
//! `tools/assets.py`, ported: one catalogue for every format's tools) -- an asset as a search
//! returns it ([`Asset`]), the session's catalogue behind [`Assets`] (a search by words, an
//! asset's checked bytes by its id), the most one search returns ([`MAX_RESULTS`]), and a
//! search tool's reply ([`found`]): `word_find_asset` now, `ppt_find_asset` in Phase 4.
//!
//! Must not: read a catalogue's folder or check an asset's bytes (the session's
//! `ooxml_session::assets` does), or know a format.

use crate::{Done, ToolError};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The most results one search returns, whatever the caller asks.
pub const MAX_RESULTS: usize = 50;

/// The results a search returns when the call gives no limit.
pub const DEFAULT_RESULTS: usize = 10;

/// One asset as a search returns it: its `id` (what a placing tool takes), a `name` and its
/// `keywords`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// What a placing tool takes (`asset`).
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its keywords.
    pub keywords: Vec<String>,
}

impl Asset {
    /// As a search tool's reply lists it: `{"id", "name", "keywords"}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), Value::from(self.id.as_str()));
        out.insert("name".into(), Value::from(self.name.as_str()));
        out.insert(
            "keywords".into(),
            self.keywords.iter().map(|k| Value::from(k.as_str())).collect(),
        );
        Value::Object(out)
    }
}

/// An asset's bytes as a placing tool gets them: checked as an image within the session's
/// limits, kept once per content by the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// Its bytes.
    pub data: Arc<[u8]>,
    /// Its media type (`image/...`).
    pub mime: String,
}

/// The session's asset catalogue, as a tool reads it.
pub trait Assets: Send + Sync {
    /// Up to `limit` assets matching `query`'s words, best first (`limit` already within
    /// 1 and [`MAX_RESULTS`]).
    ///
    /// # Errors
    /// The catalogue failed (`refused`, at `query`).
    fn find(&self, query: &str, limit: usize) -> Result<Vec<Asset>, ToolError>;

    /// The image `id` names, for the argument `field`; `search_tool` is the tool that finds
    /// ids, named in the refusal of an id the catalogue does not have.
    ///
    /// # Errors
    /// `not_found` for an id the catalogue does not have, `invalid_arguments` for one that is
    /// not an image, `limit` for one over the session's limits, `refused` where the catalogue
    /// fails.
    fn fetch(&self, id: &str, field: &str, search_tool: &str) -> Result<Fetched, ToolError>;
}

/// A search tool's reply (docx-agent's `word_find_asset`): up to `limit` (default
/// [`DEFAULT_RESULTS`], within 1 and [`MAX_RESULTS`]) assets as `{"assets": [...]}`, the
/// summary naming the first ten ids, or saying to try other words.
///
/// # Errors
/// The catalogue failed.
pub fn found(assets: &dyn Assets, query: &str, limit: Option<i64>) -> Result<Done, ToolError> {
    let limit = limit.unwrap_or(DEFAULT_RESULTS as i64).clamp(1, MAX_RESULTS as i64);
    let limit = usize::try_from(limit).unwrap_or(DEFAULT_RESULTS);
    let mut list = assets.find(query, limit)?;
    list.truncate(limit);
    let names: Vec<&str> = list.iter().take(10).map(|a| a.id.as_str()).collect();
    let summary = if names.is_empty() {
        format!("{} asset(s); try other words", list.len())
    } else {
        format!("{} asset(s): {}", list.len(), names.join(", "))
    };
    let mut data = Map::new();
    data.insert("assets".into(), list.iter().map(Asset::to_json).collect());
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    struct Two;

    impl Assets for Two {
        fn find(&self, _query: &str, limit: usize) -> Result<Vec<Asset>, ToolError> {
            let one = |id: &str| Asset {
                id: id.to_owned(),
                name: id.to_owned(),
                keywords: vec!["k".to_owned()],
            };
            Ok(vec![one("a"), one("b")].into_iter().take(limit).collect())
        }

        fn fetch(&self, _id: &str, _field: &str, _search_tool: &str) -> Result<Fetched, ToolError> {
            unreachable!()
        }
    }

    struct Nothing;

    impl Assets for Nothing {
        fn find(&self, _query: &str, _limit: usize) -> Result<Vec<Asset>, ToolError> {
            Ok(Vec::new())
        }

        fn fetch(&self, _id: &str, _field: &str, _search_tool: &str) -> Result<Fetched, ToolError> {
            unreachable!()
        }
    }

    #[test]
    fn a_reply_names_the_ids_or_asks_for_other_words() {
        let done = found(&Two, "x", Some(0)).unwrap();
        assert_eq!(done.summary, "1 asset(s): a");
        assert_eq!(
            done.data.unwrap().into_value(),
            serde_json::json!({"assets": [{"id": "a", "name": "a", "keywords": ["k"]}]})
        );
        assert_eq!(found(&Two, "x", None).unwrap().summary, "2 asset(s): a, b");
        assert_eq!(
            found(&Nothing, "x", None).unwrap().summary,
            "0 asset(s); try other words"
        );
    }
}
