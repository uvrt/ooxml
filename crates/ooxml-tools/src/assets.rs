//! Owns: the application's asset catalogue as a tool reads it (ooxml-edit's
//! `tools/assets.py`, ported: one catalogue for every format's tools) -- an asset as a search
//! returns it ([`Asset`]), the session's catalogue behind [`Assets`] (searches by words, an
//! asset's checked bytes by its id), what a search tool's call asks ([`Search`]) and its limits
//! ([`MAX_RESULTS`], [`MAX_QUERIES`], [`MAX_LISTED`]), what the catalogue answers ([`Answer`]),
//! and the tool's reply ([`found`]): `word_find_asset` and `ppt_find_asset` alike.
//!
//! Must not: read a catalogue's folder, rank its assets or check an asset's bytes (the
//! session's `ooxml_session::assets` does), or know a format.

use crate::{Done, Refusal, ToolError, TryCall, WayOut};
use ooxml_base::pyfmt::repr_str;
use serde_json::{Map, Value};
use std::sync::Arc;

/// The most results one search returns, whatever the caller asks.
pub const MAX_RESULTS: usize = 50;

/// The results a search returns when the call gives no limit.
pub const DEFAULT_RESULTS: usize = 10;

/// The results each search of several returns when the call gives no limit.
pub const DEFAULT_RESULTS_EACH: usize = 5;

/// The most searches one call makes (`queries`).
pub const MAX_QUERIES: usize = 12;

/// The most assets one call lists over all its searches: each search's limit is lowered to its
/// share, and what that cuts is counted in its `more`.
pub const MAX_LISTED: usize = 100;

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

/// What a search tool asks the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// The queries, each answered on its own, in order.
    pub queries: Vec<String>,
    /// The style the assets are to be in (`line`), where the call names one.
    pub style: Option<String>,
    /// The most assets each query was asked for, within 1 and [`MAX_RESULTS`].
    pub limit: usize,
    /// The most assets each query lists: `limit`, or less where [`MAX_LISTED`] cuts it.
    pub listed: usize,
}

/// An asset that matches a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The asset.
    pub asset: Asset,
    /// The query's words it matches, where it matches only some of them; `None` for a match
    /// of the whole query.
    pub matched: Option<Vec<String>>,
}

/// One query's answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The matches listed: those of the whole query first, best first.
    pub matches: Vec<Match>,
    /// The matches left out.
    pub more: usize,
    /// The matches are in other styles than the one asked for, which has none.
    pub other_style: bool,
    /// The assets matching the whole query in other styles, where the style asked for has
    /// matches of some of its words only.
    pub full_in_other_styles: usize,
    /// With no match: the catalogue's words most like the query's.
    pub closest: Vec<String>,
    /// With no match and no word like the query's: the catalogue's most used words.
    pub most_used: Vec<String>,
}

/// The catalogue's answer to a [`Wanted`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// Why the style asked for was not looked at, and the styles there are.
    pub style: Option<String>,
    /// Each query's answer, in order.
    pub found: Vec<Found>,
}

/// The session's asset catalogue, as a tool reads it.
pub trait Assets: Send + Sync {
    /// Each query's assets, best first.
    ///
    /// # Errors
    /// The catalogue failed (`refused`).
    fn find(&self, wanted: &Wanted) -> Result<Answer, ToolError>;

    /// The image `id` names, for the argument `field`; `search_tool` is the tool that finds
    /// ids, named in the refusal of an id the catalogue does not have.
    ///
    /// # Errors
    /// `not_found` for an id the catalogue does not have, `invalid_arguments` for one that is
    /// not an image, `limit` for one over the session's limits, `refused` where the catalogue
    /// fails.
    fn fetch(&self, id: &str, field: &str, search_tool: &str) -> Result<Fetched, ToolError>;
}

/// A search tool's arguments as the call gives them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    /// One query.
    pub query: Option<String>,
    /// Or several.
    pub queries: Vec<String>,
    /// The style the assets are to be in.
    pub style: Option<String>,
    /// The most assets of each query.
    pub limit: Option<i64>,
}

impl Search {
    /// The call asking `queries` in place of what this one asks, its style and limit kept.
    fn call(&self, tool: &str, queries: Vec<&str>, example: bool) -> WayOut {
        let mut arguments = Map::new();
        arguments.insert("queries".into(), Value::from(queries));
        if let Some(style) = &self.style {
            arguments.insert("style".into(), Value::from(style.as_str()));
        }
        if let Some(limit) = self.limit {
            arguments.insert("limit".into(), Value::from(limit));
        }
        WayOut::call(TryCall {
            tool: tool.to_owned(),
            arguments,
            fill: if example { vec!["queries".into()] } else { Vec::new() },
        })
    }

    /// What it asks the catalogue, and whether it asks several queries. A blank among
    /// `queries`, or a blank `query` or `style` beside them, asks nothing.
    fn wanted(&self, tool: &str) -> Result<(Wanted, bool), ToolError> {
        let refuse = |message: String, way_out, field: &str| {
            Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field))
        };
        let several: Vec<&str> = self
            .queries
            .iter()
            .map(String::as_str)
            .filter(|q| !q.trim().is_empty())
            .collect();
        let one = self.query.as_deref();
        let said = one.filter(|q| !q.trim().is_empty());
        let (queries, many) = match (said.or(one), several.is_empty()) {
            (None, true) => {
                let message = "give query (one search) or queries (several)".to_owned();
                return refuse(message, self.call(tool, vec!["arrow up", "target"], true), "query");
            }
            (Some(one), true) => (vec![one], false),
            (_, false) => (several, true),
        };
        if let (Some(one), true) = (said, many) {
            let all: Vec<&str> = std::iter::once(one).chain(queries).take(MAX_QUERIES).collect();
            let message = "give query or queries, not both: put every search in queries".to_owned();
            return refuse(message, self.call(tool, all, false), "queries");
        }
        if queries.len() > MAX_QUERIES {
            let message = format!(
                "{} queries; at most {MAX_QUERIES} a call: send the rest in another",
                queries.len()
            );
            let first = queries.into_iter().take(MAX_QUERIES).collect();
            return refuse(message, self.call(tool, first, false), "queries");
        }
        let default = if many { DEFAULT_RESULTS_EACH } else { DEFAULT_RESULTS };
        let limit = self.limit.map_or(default, |limit| {
            usize::try_from(limit.clamp(1, MAX_RESULTS as i64)).unwrap_or(default)
        });
        let wanted = Wanted {
            limit,
            listed: limit.min(MAX_LISTED / queries.len().max(1)),
            queries: queries.into_iter().map(str::to_owned).collect(),
            style: self.style.clone().filter(|s| !s.trim().is_empty()),
        };
        Ok((wanted, many))
    }
}

impl Found {
    /// Its fields as the reply gives them: `assets`, and what else there is to say.
    fn put(&self, out: &mut Map<String, Value>) {
        let texts = |list: &[String]| -> Value { list.iter().map(|t| Value::from(t.as_str())).collect() };
        let assets = self.matches.iter().map(|m| {
            let mut one = m.asset.to_json();
            if let (Some(matched), Value::Object(one)) = (&m.matched, &mut one) {
                one.insert("matched".into(), texts(matched));
            }
            one
        });
        out.insert("assets".into(), assets.collect());
        if self.more > 0 {
            out.insert("more".into(), Value::from(self.more));
        }
        if self.other_style {
            out.insert("other_style".into(), Value::from(true));
        }
        if self.full_in_other_styles > 0 {
            out.insert("full_in_other_styles".into(), Value::from(self.full_in_other_styles));
        }
        if !self.closest.is_empty() {
            out.insert("closest".into(), texts(&self.closest));
        }
        if !self.most_used.is_empty() {
            out.insert("most_used".into(), texts(&self.most_used));
        }
    }
}

/// A search tool's reply (`tool`: `word_find_asset`, `ppt_find_asset`). One query's:
/// `{"assets": [...]}`, the summary naming the first ten ids, or saying to try other words;
/// several queries': `{"searches": [{"query", "assets"}, ...]}`, the summary naming the queries
/// that found nothing. An asset that matches only some of a query's words says which
/// (`matched`); `more` counts the matches left out; with none, `closest` (or `most_used`) names
/// words of the catalogue to search next.
///
/// # Errors
/// Neither or both of `query` and `queries`, too many queries: with the call that works. The
/// catalogue failed.
pub fn found(assets: &dyn Assets, tool: &str, search: &Search) -> Result<Done, ToolError> {
    let (wanted, many) = search.wanted(tool)?;
    let answer = assets.find(&wanted)?;
    let mut data = Map::new();
    if let Some(style) = &answer.style {
        data.insert("style".into(), Value::from(style.as_str()));
    }
    let summary = if many {
        let mut count = 0;
        let mut none: Vec<String> = Vec::new();
        let mut searches: Vec<Value> = Vec::new();
        for (query, found) in wanted.queries.iter().zip(&answer.found) {
            count += found.matches.len();
            if found.matches.is_empty() {
                none.push(repr_str(query));
            }
            let mut one = Map::new();
            one.insert("query".into(), Value::from(query.as_str()));
            found.put(&mut one);
            searches.push(Value::Object(one));
        }
        let missing = if none.is_empty() {
            String::new()
        } else {
            format!("; none for {}: try other words", none.join(", "))
        };
        let summary = format!("{} searches, {count} asset(s){missing}", searches.len());
        data.insert("searches".into(), Value::from(searches));
        summary
    } else {
        let found = answer.found.into_iter().next().unwrap_or_default();
        found.put(&mut data);
        let count = found.matches.len();
        let names: Vec<&str> = found.matches.iter().take(10).map(|m| m.asset.id.as_str()).collect();
        if names.is_empty() {
            format!("{count} asset(s); try other words")
        } else {
            format!("{count} asset(s): {}", names.join(", "))
        }
    };
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

#[cfg(test)]
#[path = "assets_tests.rs"]
mod tests;
