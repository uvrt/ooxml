//! Owns: a test editor ([`Recorder`]) that runs each edit on a deck as opened and keeps the
//! parts it wrote and the ids it drew (also where it was refused), for a tool's tests to run
//! its handler end to end.
//!
//! Must not: commit anything, or be built outside the tests.

use crate::checks::Measuring;
use crate::edit::{Content, DeckEdit, DeckEditor, Edited, Working};
use ooxml_opc::Package;
use ooxml_slides::{Deck, Seen, SeenIds};
use ooxml_tools::ToolError;
use std::collections::BTreeSet;
use std::sync::Mutex;

/// How a test's edit measures: at one moment, with no folder of fonts.
pub(crate) fn still() -> Measuring<'static> {
    Measuring::at(crate::clock_at(""), ooxml_fonts::testing::repo_office())
}

/// What an edit wrote: each part, `None` where it removed it.
pub(crate) type Parts = Vec<(String, Option<Vec<u8>>)>;

/// An editor running each edit on the deck as opened, keeping the parts it wrote.
pub(crate) struct Recorder {
    package: Package,
    parts: Mutex<Parts>,
    drawn: Mutex<Seen>,
    there: Mutex<BTreeSet<String>>,
}

impl Recorder {
    /// An editor of `package`.
    pub(crate) fn new(package: Package) -> Recorder {
        Recorder {
            package,
            parts: Mutex::new(Vec::new()),
            drawn: Mutex::new(Seen::default()),
            there: Mutex::new(BTreeSet::new()),
        }
    }

    /// The ids the last edit drew, kept by the ledger also where it was refused.
    pub(crate) fn drawn(&self) -> Seen {
        self.drawn.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// The parts the last edit relates to and did not make, which its commit depends on.
    pub(crate) fn there(&self) -> BTreeSet<String> {
        self.there.lock().map(|t| t.clone()).unwrap_or_default()
    }

    /// The parts the last edit wrote.
    pub(crate) fn parts(&self) -> Parts {
        self.parts.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

impl DeckEditor for Recorder {
    fn run(&self, edit: &dyn DeckEdit) -> Result<Edited, ToolError> {
        let deck = Deck::read(self.package.clone()).map_err(|e| ToolError::internal(e.to_string(), "recorder"))?;
        let mut working = Working::new(
            deck,
            SeenIds::opened(self.package.clone()),
            ooxml_fonts::testing::repo_office_tables(),
        );
        let out = match edit.prepare(&mut working) {
            Ok(out) => out,
            Err(error) => {
                if let Ok(mut drawn) = self.drawn.lock() {
                    *drawn = working.into_drawn();
                }
                return Err(error);
            }
        };
        let writes = working.finish(still())?;
        if let Ok(mut drawn) = self.drawn.lock() {
            *drawn = writes.drawn;
        }
        if let Ok(mut there) = self.there.lock() {
            *there = writes.reads.there;
        }
        let parts = writes
            .parts
            .into_iter()
            .map(|(name, content)| {
                let bytes = match content {
                    Content::Tree(tree) => Some(tree.write()),
                    Content::Bytes(bytes) => Some(bytes.to_vec()),
                    Content::Removed => None,
                };
                (name, bytes)
            })
            .collect();
        if let Ok(mut kept) = self.parts.lock() {
            *kept = parts;
        }
        Ok(Edited { out, changed: true })
    }

    fn preview(&self, edit: &dyn DeckEdit) -> Result<serde_json::Value, ToolError> {
        let deck = Deck::read(self.package.clone()).map_err(|e| ToolError::internal(e.to_string(), "recorder"))?;
        let mut working = Working::new(
            deck,
            SeenIds::opened(self.package.clone()),
            ooxml_fonts::testing::repo_office_tables(),
        );
        edit.prepare(&mut working)
    }
}
