//! Owns: the application's asset catalogue in a session (ooxml-edit's `tools/assets.py`,
//! ported; phase 3 R136): what a catalogue is to the session ([`AssetCatalogue`]: a search by
//! words, an asset's bytes and type by its id, and a search tool's queries, answered from those
//! two where the catalogue has no better way), the one kind an application configures
//! ([`FolderCatalogue`], over a folder and its index), and the catalogue as the session's
//! tools read it ([`SessionAssets`], `ooxml_tools::assets::Assets`): a search's results, and
//! an asset's bytes checked as an image within the session's limits and kept once per
//! content beside the session's blobs ([`KeptStore`]); and a format's tool that searches it
//! ([`AssetSearch`]: `word_find_asset`, its arguments [`FindAsset`]), which the host serves
//! only where the application configured a catalogue.
//!
//! Must not: place an asset in a document (a format's tool does), or call into the
//! application: a catalogue is read by the session itself.

mod csv;
mod folder;
mod index;
mod kept;
mod own;
mod terms;

pub use folder::FolderCatalogue;
pub use kept::KeptStore;
pub use terms::words;

use crate::blobs::{check_image, BlobLimits, LimitError};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::sha256::sha256;
use ooxml_tools::assets::{Answer, Asset, Assets, Fetched, Wanted};
use ooxml_tools::blobs::Kept;
use ooxml_tools::{Refusal, ToolArgs, ToolError, ToolSpec, TryCall, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

/// A catalogue search's arguments (docx-agent's `word_find_asset`, pptx-agent's
/// `ppt_find_asset`): each format names and places it ([`AssetSearch::spec`]).
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(
    name = "find_asset",
    description = "Search the brand asset catalogue (icons, logos) by words. Returns ids, names and keywords, partial matches last.",
    documents()
)]
pub struct FindAsset {
    /// Words for what it shows, e.g. arrow up. Or queries.
    pub query: Option<String>,
    /// Several searches at once, 1-12, each answered on its own.
    #[arg(single_as_list)]
    pub queries: Option<Vec<String>>,
    /// E.g. line or solid.
    pub style: Option<String>,
    /// Per query. Default 10; 5 with queries.
    #[arg(minimum = 1, maximum = 50)]
    pub limit: Option<i64>,
}

/// A format's tool that searches the application's catalogue: its name, its group, and the
/// call that places what it finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetSearch {
    /// The tool's name (`word_find_asset`).
    pub name: &'static str,
    /// The group it is loaded with.
    pub group: &'static str,
    /// What places an asset found (`word_drawings insert_picture asset`).
    pub places_with: &'static str,
}

impl AssetSearch {
    /// Its definition.
    #[must_use]
    pub fn spec(&self) -> ToolSpec {
        let mut spec = FindAsset::spec();
        spec.name = self.name.to_owned();
        spec.group = self.group.to_owned();
        spec.description = format!(
            "Search the brand asset catalogue (icons, logos) by words. Returns ids, names and keywords, \
             partial matches last; place one with {}.",
            self.places_with
        );
        spec
    }
}

/// Why a catalogue gave no bytes for an id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogueError {
    /// The catalogue has no asset with that id.
    #[error("no such asset")]
    Missing,
    /// It has one, but could not read it: what went wrong.
    #[error("{0}")]
    Failed(String),
}

/// What a session needs of an application's asset catalogue.
pub trait AssetCatalogue: Send + Sync + std::fmt::Debug {
    /// Up to `limit` assets matching `query`'s words, best first.
    fn search(&self, query: &str, limit: usize) -> Vec<Asset>;

    /// A search tool's queries, each with its whole matches first, then the partial ones. Not
    /// written for a catalogue, it is built on [`AssetCatalogue::search`]: a style is read from
    /// the ids and keywords found, and neither the number of matches beyond those returned nor
    /// the words nearest an empty search are said.
    fn find(&self, wanted: &Wanted) -> Answer {
        own::find(self, wanted)
    }

    /// The bytes of the asset `id` names, and their media type.
    ///
    /// # Errors
    /// [`CatalogueError::Missing`] for an id it does not have; [`CatalogueError::Failed`]
    /// for one it cannot read.
    fn get(&self, id: &str) -> Result<(Vec<u8>, String), CatalogueError>;
}

/// A session's catalogue as its tools read it: the application's, its assets checked against
/// the session's limits and kept once per content in the session's [`KeptStore`].
#[derive(Debug, Clone)]
pub struct SessionAssets {
    /// The application's catalogue.
    pub catalogue: Arc<dyn AssetCatalogue>,
    /// The session's limits on what it is handed.
    pub limits: BlobLimits,
    /// Where the session keeps bytes once per content.
    pub kept: KeptStore,
}

/// The search that finds an id like `id`: its words as the query.
fn search_call(search_tool: &str, id: &str) -> TryCall {
    let mut arguments = Map::new();
    arguments.insert("query".into(), Value::from(words(id).join(" ")));
    TryCall {
        tool: search_tool.to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

impl Assets for SessionAssets {
    fn find(&self, wanted: &Wanted) -> Result<Answer, ToolError> {
        Ok(self.catalogue.find(wanted))
    }

    fn fetch(&self, id: &str, field: &str, search_tool: &str) -> Result<Fetched, ToolError> {
        let named = repr_str(id);
        let find = || WayOut::call(search_call(search_tool, id));
        let (data, mime) = match self.catalogue.get(id) {
            Ok(found) => found,
            Err(CatalogueError::Missing) => {
                let message = format!("no asset {named} in the catalogue; find ids with {search_tool}");
                return Err(ToolError::refusal(Refusal::NotFound, message, find()).at(field));
            }
            Err(CatalogueError::Failed(why)) => {
                let message = format!("the asset catalogue failed on {named}: {why}");
                return Err(ToolError::refusal(Refusal::Refused, message, find()).at(field));
            }
        };
        if !mime.starts_with("image/") {
            let message = format!("asset {named} is {mime}, not an image");
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, find()).at(field));
        }
        if data.len() as u64 > self.limits.max_blob_bytes {
            let message = format!(
                "asset {named} is {} bytes; at most {}",
                data.len(),
                self.limits.max_blob_bytes
            );
            let over = LimitError::over("max_blob_bytes", self.limits.max_blob_bytes, data.len() as u64, message);
            return Err(over.to_tool_error().at(field));
        }
        if mime != "image/svg+xml" {
            if let Err(error) = check_image(&data, &self.limits, &format!("asset {named}")) {
                return Err(error.to_tool_error().at(field));
            }
        }
        let key = sha256(&data);
        let data = match self.kept.get(&key) {
            Some(kept) => kept,
            None => self.kept.keep(key, Arc::from(data)),
        };
        Ok(Fetched { data, mime })
    }
}

#[cfg(test)]
mod search_tests;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[derive(Debug)]
    struct One;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x01\x08\x02\0\0\0";

    impl AssetCatalogue for One {
        fn search(&self, _query: &str, _limit: usize) -> Vec<Asset> {
            Vec::new()
        }

        fn get(&self, id: &str) -> Result<(Vec<u8>, String), CatalogueError> {
            match id {
                "logo" => Ok((PNG.to_vec(), "image/png".to_owned())),
                "notes" => Ok((b"words".to_vec(), "text/plain".to_owned())),
                "broken" => Err(CatalogueError::Failed("unreadable".to_owned())),
                _ => Err(CatalogueError::Missing),
            }
        }
    }

    fn made(limits: BlobLimits) -> SessionAssets {
        SessionAssets {
            catalogue: Arc::new(One),
            limits,
            kept: KeptStore::new(limits.max_total_blob_bytes),
        }
    }

    #[test]
    fn an_asset_is_checked_and_kept_once() {
        let assets = made(BlobLimits::default());
        let first = assets.fetch("logo", "asset", "word_find_asset").unwrap();
        let again = assets.fetch("logo", "asset", "word_find_asset").unwrap();
        assert_eq!(first.mime, "image/png");
        assert!(Arc::ptr_eq(&first.data, &again.data), "one copy per content");
        assert_eq!(assets.kept.bytes(), PNG.len() as u64);
    }

    #[test]
    fn each_refusal_says_why_and_how_to_find_ids() {
        let assets = made(BlobLimits::default());
        let missing = assets.fetch("icon/none", "asset", "word_find_asset").unwrap_err();
        assert_eq!(
            missing.message(),
            "no asset 'icon/none' in the catalogue; find ids with word_find_asset"
        );
        assert_eq!(missing.field(), Some("asset"));
        let call = missing.way_out().and_then(WayOut::try_call).unwrap();
        assert_eq!(call.tool, "word_find_asset");
        assert_eq!(call.arguments["query"], "icon none");
        let text = assets.fetch("notes", "asset", "word_find_asset").unwrap_err();
        assert_eq!(text.message(), "asset 'notes' is text/plain, not an image");
        let broken = assets.fetch("broken", "asset", "word_find_asset").unwrap_err();
        assert_eq!(broken.message(), "the asset catalogue failed on 'broken': unreadable");
        let small = made(BlobLimits {
            max_blob_bytes: 4,
            ..BlobLimits::default()
        });
        let over = small.fetch("logo", "asset", "word_find_asset").unwrap_err();
        assert_eq!(
            over.message(),
            format!("asset 'logo' is {} bytes; at most 4", PNG.len())
        );
        assert_eq!(over.code().as_str(), "limit");
    }
}
