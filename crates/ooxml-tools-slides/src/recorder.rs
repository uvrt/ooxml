//! Owns: a test editor ([`Recorder`]) that runs each edit on a deck as opened and keeps the
//! parts it wrote, for a tool's tests to run its handler end to end.
//!
//! Must not: commit anything, or be built outside the tests.

use crate::edit::{Content, DeckEdit, DeckEditor, Edited, Working};
use ooxml_opc::Package;
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::ToolError;
use std::sync::Mutex;

/// What an edit wrote: each part, `None` where it removed it.
pub(crate) type Parts = Vec<(String, Option<Vec<u8>>)>;

/// An editor running each edit on the deck as opened, keeping the parts it wrote.
pub(crate) struct Recorder {
    package: Package,
    parts: Mutex<Parts>,
}

impl Recorder {
    /// An editor of `package`.
    pub(crate) fn new(package: Package) -> Recorder {
        Recorder {
            package,
            parts: Mutex::new(Vec::new()),
        }
    }

    /// The parts the last edit wrote.
    pub(crate) fn parts(&self) -> Parts {
        self.parts.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

impl DeckEditor for Recorder {
    fn run(&self, edit: &dyn DeckEdit) -> Result<Edited, ToolError> {
        let deck = Deck::read(self.package.clone()).map_err(|e| ToolError::internal(e.to_string(), "recorder"))?;
        let mut working = Working::new(deck, SeenIds::opened(self.package.clone()));
        let out = edit.prepare(&mut working)?;
        let parts = working
            .finish()?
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
        let mut working = Working::new(deck, SeenIds::opened(self.package.clone()));
        edit.prepare(&mut working)
    }
}
