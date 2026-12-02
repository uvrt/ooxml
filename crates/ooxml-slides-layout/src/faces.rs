//! Owns: the faces a deck carries (`p:embeddedFontLst`), as pptx2svg 0.3.10 reads them
//! (`fonts.embedded.extract_embedded_fonts`): each cut's part reached through the
//! presentation part's font relationship, decoded (`ooxml_fonts::decode_eot`), its
//! embedding permissions checked on the header and on the decoded face's `OS/2`, and each
//! family's measure table built from the cuts that survive (`ooxml_fonts::metrics_from_faces`),
//! keyed as the measure looks a family up (`ooxml_fonts::substitutes::family_key`). Every cut
//! that cannot be used is kept with why ([`Problem`]), for the caller to report.
//!
//! The measure a deck's text is laid out with in PowerPoint's order ([`deck_measure`]): its
//! faces, then the recorded symbol tables, then the Office tables.
//!
//! Must not: measure a line, choose between the deck's face and another (the lookup order is
//! `ooxml_fonts`'), or write a face anywhere.

use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::{
    decode_eot, embedding_refusal, face_fs_type, layered_tables, metrics_from_faces, EotError, OfficeFace,
    SourceTables, POWERPOINT_LOOKUP,
};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// A font relationship's type.
const REL_FONT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/font";

/// Why an embedded cut is not used (0.3.10's problem codes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The relationship reaches no font part (`font-embedded-unreadable`).
    Unreadable,
    /// The face's permissions refuse it (`font-embedded-restricted`).
    Restricted(String),
    /// The part could not be decoded or read as a face (`font-embedded-undecodable`).
    Undecodable(String),
}

impl Problem {
    /// 0.3.10's warning code.
    pub fn code(&self) -> &'static str {
        match self {
            Problem::Unreadable => "font-embedded-unreadable",
            Problem::Restricted(_) => "font-embedded-restricted",
            Problem::Undecodable(_) => "font-embedded-undecodable",
        }
    }
}

/// One cut of an embedded family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// The TrueType file it decoded to, or why it is not used.
    pub face: Result<Arc<[u8]>, Problem>,
}

/// One `p:embeddedFont` read.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedFamily {
    /// The typeface as the deck writes it.
    pub typeface: String,
    /// Its cuts.
    pub cuts: Vec<Cut>,
    /// The measure table built from its usable cuts (`None`: none usable).
    pub table: Option<Arc<OfficeFace>>,
}

/// The faces a deck carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeckFaces {
    /// Each family read, in document order.
    pub families: Vec<EmbeddedFamily>,
}

impl DeckFaces {
    /// The measure tables by family key: the first family of a key wins.
    pub fn tables(&self) -> BTreeMap<String, Arc<OfficeFace>> {
        let mut out = BTreeMap::new();
        for f in &self.families {
            if let Some(t) = &f.table {
                out.entry(family_key(&f.typeface)).or_insert_with(|| Arc::clone(t));
            }
        }
        out
    }
}

fn cut(deck: &Deck, rel: &str) -> Result<Arc<[u8]>, Problem> {
    let package = deck.package();
    let part = package
        .relationships(deck.presentation())
        .ok()
        .and_then(|rels| rels.get(rel).cloned())
        .filter(|r| r.rel_type == REL_FONT)
        .and_then(|r| r.target_part)
        .ok_or(Problem::Unreadable)?;
    let payload = package.read(&part).ok().flatten().ok_or(Problem::Unreadable)?;
    let font = decode_eot(&payload).map_err(|e| match e {
        EotError::Refused(why) => Problem::Restricted(why.to_owned()),
        other => Problem::Undecodable(other.to_string()),
    })?;
    let fs_type = face_fs_type(&font).map_err(|e| Problem::Undecodable(e.to_string()))?;
    if let Some(why) = embedding_refusal(fs_type) {
        return Err(Problem::Restricted(why.to_owned()));
    }
    Ok(Arc::from(font))
}

/// The faces `deck` carries, the families `wanted` names alone (by family key) where given:
/// decoding costs a fraction of a second a face, and a template embeds families no slide
/// uses.
pub fn deck_faces(deck: &Deck, wanted: Option<&HashSet<String>>) -> DeckFaces {
    let mut families = Vec::new();
    for entry in &deck.properties().embedded_fonts {
        let family = entry.typeface.trim();
        if family.is_empty() || wanted.is_some_and(|w| !w.contains(&family_key(family))) {
            continue;
        }
        let cuts: Vec<Cut> = entry
            .cuts
            .iter()
            .map(|(bold, italic, rel)| Cut {
                bold: *bold,
                italic: *italic,
                face: cut(deck, rel),
            })
            .collect();
        let usable: Vec<((bool, bool), &[u8])> = cuts
            .iter()
            .filter_map(|c| c.face.as_ref().ok().map(|f| ((c.bold, c.italic), &f[..])))
            .collect();
        let table = (!usable.is_empty())
            .then(|| metrics_from_faces(family, &usable).ok())
            .flatten()
            .map(Arc::new);
        families.push(EmbeddedFamily {
            typeface: entry.typeface.clone(),
            cuts,
            table,
        });
    }
    DeckFaces { families }
}

/// The measure `deck`'s text is laid out with: its embedded faces, then the recorded symbol
/// tables, in PowerPoint's order (the host's faces not in use), a missing family as PowerPoint
/// measures it (`POWERPOINT.missing_face`).
#[must_use]
pub fn deck_measure(deck: &Deck) -> TableMeasurer {
    let tables = SourceTables {
        embedded: deck_faces(deck, None).tables(),
        recorded_symbols: true,
        ..SourceTables::default()
    };
    TableMeasurer::for_rules(&POWERPOINT).with_tables(Arc::new(layered_tables(&POWERPOINT_LOOKUP, &tables)))
}
