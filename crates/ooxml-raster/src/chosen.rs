//! Owns: a drawing's text drawn in the very face its layout measured it in ([`Chosen`]): the font
//! folders' tables are asked which file they took for a name and a style
//! (`ooxml_fonts::FolderTables::drawn_by`), and that file draws. fontdb files a face under its
//! typographic family (name ID 16) alone, so a family's Display or Text cut and its regular are
//! one to it, and the first loaded drew both.
//!
//! Must not: choose a face itself. A name the tables do not have, or a style they do not name, is
//! resvg's selector's to answer, and so is a face the document brings, which goes before the
//! folders'.

use crate::withheld::{query_of, source_path};
use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::FolderTables;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A set's faces by the files a layout chooses among.
#[derive(Debug)]
pub(crate) struct Chosen {
    tables: Arc<FolderTables>,
    /// Each face by its file and its number there: the weights it is filed at.
    filed: HashMap<(String, usize), Vec<(u16, fontdb::ID)>>,
    /// The families the document brings, as family keys.
    brought: HashSet<String>,
    /// The names the set files its faces under.
    names: HashSet<String>,
}

impl Chosen {
    pub(crate) fn new(tables: Arc<FolderTables>, database: &fontdb::Database) -> Chosen {
        let mut filed: HashMap<(String, usize), Vec<(u16, fontdb::ID)>> = HashMap::new();
        let (mut brought, mut names) = (HashSet::new(), HashSet::new());
        for face in database.faces() {
            let families = face.families.iter().map(|(name, _)| name);
            match source_path(&face.source) {
                Some(path) => {
                    let at = (path.to_owned(), usize::try_from(face.index).unwrap_or(usize::MAX));
                    filed.entry(at).or_default().push((face.weight.0, face.id));
                }
                None => brought.extend(families.clone().map(|name| family_key(name))),
            }
            names.extend(families.cloned());
        }
        Chosen {
            tables,
            filed,
            brought,
            names,
        }
    }

    /// The face `font`'s text was laid out in; `None` where resvg's selector is to choose.
    fn face(&self, font: &usvg::Font) -> Option<fontdb::ID> {
        let asked = query_of(font);
        for family in font.families() {
            let usvg::FontFamily::Named(name) = family else {
                return None;
            };
            if self.brought.contains(&family_key(name)) {
                return None;
            }
            let style = (asked.weight, asked.stretch, asked.style != "normal");
            if let Some((path, number)) = self.tables.drawn_by(name, style) {
                let filed = self.filed.get(&(path.to_owned(), number))?;
                let at = filed.iter().find(|(weight, _)| *weight == asked.weight);
                return at.or_else(|| filed.first()).map(|(_, id)| *id);
            }
            if self.names.contains(name) {
                return None;
            }
        }
        None
    }

    /// usvg's font selector: the face laid out in, else resvg's choice.
    pub(crate) fn selector(self: Arc<Self>) -> usvg::FontSelectionFn<'static> {
        let otherwise = usvg::FontResolver::default_font_selector();
        Box::new(move |font, database| self.face(font).or_else(|| otherwise(font, database)))
    }
}
