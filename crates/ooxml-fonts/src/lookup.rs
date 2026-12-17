//! Owns: the order an application looks a family's face up in, as data -- Word's
//! ([`WORD_LOOKUP`], what [`crate::WordFonts`] walks) and PowerPoint's
//! ([`POWERPOINT_LOOKUP`]) -- and the measure tables PowerPoint's order gives a deck
//! ([`layered_tables`]: pptx2svg 0.3.10's `DefaultTextMeasurer` overlay, the first source
//! that has a family's table wins).
//!
//! PowerPoint takes a family the host has installed from the host, not from the deck, even
//! where the deck embeds it and the embedded copy claims a newer version: measured,
//! `crates/ooxml-oracle/powerpoint/observations/font-embedded-vs-installed.json`. That is a
//! condition on the embedded source ([`EmbeddedWhen::NotOnHost`]), in force only where the
//! host's faces are in use.
//!
//! Must not: read a font file or a deck, or build a table (`crate::measured` does).

use crate::office::OfficeFace;
use crate::recorded::recorded_families;
use crate::substitutes::family_key;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// When a document's embedded face is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmbeddedWhen {
    /// Whenever the document embeds the family.
    Always,
    /// Unless the host has the family installed (and the host's faces are in use).
    NotOnHost,
}

/// Where a family's face is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceSource {
    /// The document's embedded faces.
    Embedded(EmbeddedWhen),
    /// The installed faces Word indexes (its bundle, the system's, the user's).
    Installed,
    /// The font bundle's faces laid out from its own files ([`crate::OfficeTables::bundle_faces`]):
    /// ahead of any other copy of the family.
    Bundle,
    /// Folders the caller names (`OOXML_FONT_DIRS`, `ConvertOptions.font_dirs`).
    UserFolders,
    /// The host's installed faces, where they are in use.
    Host,
    /// The substitutes named for an absent family.
    Substitutes,
    /// The advances recorded for an absent Symbol or Wingdings.
    RecordedSymbols,
    /// A default or generic substitute (an approximation, reported).
    Fallbacks,
}

/// Word's order (docx2svg's `InstalledFonts.face`).
pub const WORD_LOOKUP: [FaceSource; 5] = [
    FaceSource::Installed,
    FaceSource::Embedded(EmbeddedWhen::Always),
    FaceSource::Substitutes,
    FaceSource::RecordedSymbols,
    FaceSource::Fallbacks,
];

/// PowerPoint's order (pptx2svg 0.3.10's measure overlay), the bundle's faces ahead of the
/// caller's folders and the host's (decision from-file-faces-2026-12-17: the bundle wins over
/// another copy of the family).
pub const POWERPOINT_LOOKUP: [FaceSource; 5] = [
    FaceSource::Embedded(EmbeddedWhen::NotOnHost),
    FaceSource::Bundle,
    FaceSource::UserFolders,
    FaceSource::Host,
    FaceSource::RecordedSymbols,
];

/// The tables each source has, by family key.
#[derive(Debug, Clone, Default)]
pub struct SourceTables {
    /// The document's embedded families' tables.
    pub embedded: BTreeMap<String, Arc<OfficeFace>>,
    /// The bundle's faces laid out from its files ([`crate::OfficeTables::bundle_faces`]).
    pub bundle: BTreeMap<String, Arc<OfficeFace>>,
    /// The caller's folders' tables.
    pub user_folders: BTreeMap<String, Arc<OfficeFace>>,
    /// The host's tables; `None` where the host's faces are not in use.
    pub host: Option<BTreeMap<String, Arc<OfficeFace>>>,
    /// Whether the recorded symbol tables are a source.
    pub recorded_symbols: bool,
}

/// The measure tables `order` gives from `tables`, by family key: each family any source
/// has, its table from the first source in `order` that has one.
pub fn layered_tables(order: &[FaceSource], tables: &SourceTables) -> HashMap<String, Arc<OfficeFace>> {
    let mut keys: BTreeSet<String> = tables
        .embedded
        .keys()
        .chain(tables.bundle.keys())
        .chain(tables.user_folders.keys())
        .cloned()
        .collect();
    keys.extend(tables.host.iter().flat_map(|h| h.keys().cloned()));
    if tables.recorded_symbols {
        keys.extend(recorded_families().map(family_key));
    }
    keys.into_iter()
        .filter_map(|key| {
            let found = order.iter().find_map(|source| in_source(*source, tables, &key))?;
            Some((key, found))
        })
        .collect()
}

fn in_source(source: FaceSource, tables: &SourceTables, key: &str) -> Option<Arc<OfficeFace>> {
    match source {
        FaceSource::Embedded(when) => {
            let on_host = tables.host.as_ref().is_some_and(|h| h.contains_key(key));
            if when == EmbeddedWhen::NotOnHost && on_host {
                return None;
            }
            tables.embedded.get(key).cloned()
        }
        FaceSource::Bundle => tables.bundle.get(key).cloned(),
        FaceSource::UserFolders => tables.user_folders.get(key).cloned(),
        FaceSource::Host => tables.host.as_ref().and_then(|h| h.get(key).cloned()),
        FaceSource::RecordedSymbols if tables.recorded_symbols => {
            crate::measured::recorded_symbol_metrics(key).map(Arc::new)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(name: &str) -> Arc<OfficeFace> {
        Arc::new(OfficeFace {
            name: name.to_owned(),
            units_per_em: 1000,
            ..OfficeFace::default()
        })
    }

    #[test]
    fn an_installed_family_beats_the_embedded_copy_only_with_the_host_in_use() {
        let mut tables = SourceTables {
            embedded: BTreeMap::from([("lato".to_owned(), face("embedded"))]),
            ..SourceTables::default()
        };
        let pick = |t: &SourceTables| layered_tables(&POWERPOINT_LOOKUP, t)["lato"].name.clone();
        assert_eq!(pick(&tables), "embedded");
        tables.host = Some(BTreeMap::from([("lato".to_owned(), face("host"))]));
        assert_eq!(pick(&tables), "host");
        tables.user_folders = BTreeMap::from([("lato".to_owned(), face("user"))]);
        // the host's copy keeps the deck's out; the caller's folders come before the host
        assert_eq!(pick(&tables), "user");
        // the bundle's face comes before both (from-file-faces-2026-12-17)
        tables.bundle = BTreeMap::from([("lato".to_owned(), face("bundle"))]);
        assert_eq!(pick(&tables), "bundle");
    }

    #[test]
    fn an_absent_symbol_face_is_laid_out_from_its_recorded_advances() {
        let tables = SourceTables {
            recorded_symbols: true,
            ..SourceTables::default()
        };
        let found = layered_tables(&POWERPOINT_LOOKUP, &tables);
        assert!(found.contains_key("symbol") && found.contains_key("wingdings"));
        assert!(!found.contains_key("lato"));
    }
}
