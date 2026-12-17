//! Owns: the faces a deck carries (`p:embeddedFontLst`), as pptx2svg 0.3.10 reads them
//! (`fonts.embedded.extract_embedded_fonts`): each cut's part reached through the
//! presentation part's font relationship, decoded (`ooxml_fonts::decode_eot`), its
//! embedding permissions checked on the header and on the decoded face's `OS/2`, and each
//! family's measure table built from the cuts that survive (`ooxml_fonts::metrics_from_faces`),
//! keyed as the measure looks a family up (`ooxml_fonts::substitutes::family_key`). Every cut
//! that cannot be used is kept with why ([`Problem`]), for the caller to report.
//!
//! The measure a deck's text is laid out with in PowerPoint's order ([`deck_measure`]): its
//! faces, then the application's font folders' (`font_dirs`, `OOXML_FONT_DIRS`: the tables
//! [`FolderTables`] gives the families a slide's text names, [`slide_families`]), then the
//! recorded symbol tables, then the Office tables.
//!
//! A deck's embedded faces kept across its versions ([`FaceMemo`], [`KeptFaces`]: what they
//! measure and which families they draw): by the typefaces and cuts the deck lists and each cut's
//! font part's content ([`PartIdentity`]), so that a version whose edit wrote no font part
//! decodes none again; and what a measure is made from ([`MeasureKey`]), what a text body
//! laid out with it is kept by.
//!
//! Must not: measure a line, choose between the deck's face and another (the lookup order is
//! `ooxml_fonts`'), or write a face anywhere (a drawn cut is relabelled in memory).

use crate::resolve::{Element, Kind, ResolvedSlide};
use crate::text::ResolvedBody;
use ooxml_base::{Digest, DigestKey, Digester};
use ooxml_drawingml::drawable::RunProperties;
use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::{
    decode_eot, embedding_refusal, face_fs_type, layered_tables, metrics_from_faces, relabel, EotError, FolderTables,
    OfficeFace, OfficeTables, SourceTables, POWERPOINT_LOOKUP,
};
use ooxml_opc::PartIdentity;
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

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

    /// The TrueType files of every usable cut, in the deck's order, each relabelled as the
    /// cut of the family the deck lists it under (`ooxml_fonts::relabel`; a cut that cannot
    /// be relabelled as decoded): what its text is drawn with, ahead of the host's files and
    /// folders, as pptx2svg 0.3.10 handed them to resvg.
    pub fn drawn(&self) -> Vec<Arc<[u8]>> {
        self.families
            .iter()
            .flat_map(|f| f.cuts.iter().map(move |c| (f.typeface.trim(), c)))
            .filter_map(|(family, c)| {
                let face = c.face.as_ref().ok()?;
                Some(relabel(face, family, c.bold, c.italic).map_or_else(|_| Arc::clone(face), Arc::from))
            })
            .collect()
    }
}

/// What the digest of a deck's drawn faces is made with.
const DRAWN: DigestKey = DigestKey::new(0x6f6f_786d_6c2d_6661, 0x6365_732d_6472_6177);

/// A deck's embedded faces as one version has them, kept by [`FaceMemo`]: their measure
/// tables, the families they can draw and a digest of the cuts they draw with (what a drawn
/// slide's key carries, so that a version drawing with other faces never reads another's
/// picture). The cuts themselves are not kept: a raster that draws with them holds them,
/// within the document's cache budget.
#[derive(Debug, Default)]
pub struct KeptFaces {
    /// The measure tables by family key ([`DeckFaces::tables`]).
    pub tables: FaceTables,
    /// The families with a usable cut, by family key.
    pub drawable: HashSet<String>,
    /// A digest of [`DeckFaces::drawn`], each cut's bytes in order.
    pub digest: Digest,
}

impl KeptFaces {
    /// `faces`' tables, the families they can draw and the digest of their cuts.
    #[must_use]
    pub fn of(faces: &DeckFaces) -> KeptFaces {
        let mut digester = Digester::new(DRAWN);
        for cut in faces.drawn() {
            digester.field(&cut);
        }
        let drawable = faces
            .families
            .iter()
            .filter(|f| f.cuts.iter().any(|c| c.face.is_ok()))
            .map(|f| family_key(&f.typeface))
            .collect();
        KeptFaces {
            tables: faces.tables(),
            drawable,
            digest: digester.finish(),
        }
    }

    /// Of the families a drawing names (`SlideSvg::families`), those these faces draw, by
    /// family key: what a raster loads of the deck's faces for it, as pptx2svg 0.3.10 loaded
    /// the embedded families the slides it drew asked for.
    #[must_use]
    pub fn wanted<'a>(&self, families: impl IntoIterator<Item = &'a String>) -> BTreeSet<String> {
        families
            .into_iter()
            .map(|f| family_key(f))
            .filter(|key| self.drawable.contains(key))
            .collect()
    }
}

/// The cuts of `deck`'s embedded families `wanted` names (by family key), decoded and
/// relabelled ([`DeckFaces::drawn`]).
#[must_use]
pub fn drawn_faces(deck: &Deck, wanted: &BTreeSet<String>) -> Vec<Arc<[u8]>> {
    let wanted: HashSet<String> = wanted.iter().cloned().collect();
    deck_faces(deck, Some(&wanted)).drawn()
}

/// The font part the presentation's relationship `rel` reaches, where it is a font's.
fn cut_part(deck: &Deck, rel: &str) -> Option<String> {
    deck.package()
        .relationships(deck.presentation())
        .ok()
        .and_then(|rels| rels.get(rel).cloned())
        .filter(|r| r.rel_type == REL_FONT)
        .and_then(|r| r.target_part)
}

fn cut(deck: &Deck, rel: &str) -> Result<Arc<[u8]>, Problem> {
    let part = cut_part(deck, rel).ok_or(Problem::Unreadable)?;
    let payload = deck.package().read(&part).ok().flatten().ok_or(Problem::Unreadable)?;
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

/// The measure tables by family key of a deck's embedded faces ([`DeckFaces::tables`]).
pub type FaceTables = BTreeMap<String, Arc<OfficeFace>>;

/// What a deck's faces are made from: each family listed, its typeface and its cuts' styles
/// and font parts' contents (`None`: the relationship reaches no font part).
type FacesKey = Vec<(String, Vec<(bool, bool, Option<PartIdentity>)>)>;

fn faces_key(deck: &Deck) -> FacesKey {
    let package = deck.package();
    deck.properties()
        .embedded_fonts
        .iter()
        .map(|entry| {
            let cuts = entry
                .cuts
                .iter()
                .map(|(bold, italic, rel)| {
                    let part = cut_part(deck, rel).and_then(|p| package.part(&p).map(|v| v.identity()));
                    (*bold, *italic, part)
                })
                .collect();
            (entry.typeface.clone(), cuts)
        })
        .collect()
}

/// A deck's embedded faces, kept across its versions (an open deck's, which its session
/// holds): those of the last version read, by what they were made from ([`FacesKey`]). A
/// version that lists other faces, or whose font parts are other contents, replaces them; one
/// that changed neither (a text edit) reads them without decoding a face. One version's at a
/// time, so what it holds is bounded by the deck's own font parts, decoded.
#[derive(Debug, Default)]
pub struct FaceMemo(Mutex<Option<(FacesKey, Arc<KeptFaces>)>>);

impl FaceMemo {
    /// `deck`'s embedded faces ([`KeptFaces::of`] [`deck_faces`]`(deck, None)`).
    pub fn kept(&self, deck: &Deck) -> Arc<KeptFaces> {
        let key = faces_key(deck);
        if let Some((kept, faces)) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            if *kept == key {
                return Arc::clone(faces);
            }
        }
        // decoded outside the lock: another version's measure is not kept waiting
        let faces = Arc::new(KeptFaces::of(&deck_faces(deck, None)));
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((key, Arc::clone(&faces)));
        faces
    }

    /// `deck`'s embedded faces' measure tables ([`deck_faces`]`(deck, None).tables()`).
    pub fn tables(&self, deck: &Deck) -> FaceTables {
        self.kept(deck).tables.clone()
    }
}

/// The measure `deck`'s text is laid out with: its embedded faces, then the bundle's faces
/// laid out from its files, then the application's font folders' tables of the families
/// `slide`'s text names (`folders`: the folders and the slide measured; `None`: no folder),
/// then the recorded symbol tables, in PowerPoint's order (the host's faces not in use), then
/// the Office tables (`office`'s), a missing family as PowerPoint measures it
/// (`POWERPOINT.missing_face`).
#[must_use]
pub fn deck_measure(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    folders: Option<(&FolderTables, &ResolvedSlide)>,
) -> TableMeasurer {
    measure_with(deck_faces(deck, None).tables(), office, folders)
}

/// [`deck_measure`] with `deck`'s embedded faces' tables read from `faces`.
#[must_use]
pub fn deck_measure_kept(
    deck: &Deck,
    faces: &FaceMemo,
    office: &Arc<OfficeTables>,
    folders: Option<(&FolderTables, &ResolvedSlide)>,
) -> TableMeasurer {
    measure_with(faces.tables(deck), office, folders)
}

/// [`deck_measure_kept`] with what it is made from ([`MeasureKey`]): what a text body laid
/// out with it is kept by ([`crate::laid::LayoutMemo`]).
#[must_use]
pub fn deck_measure_keyed(
    deck: &Deck,
    faces: &FaceMemo,
    office: &Arc<OfficeTables>,
    folders: Option<(&FolderTables, &ResolvedSlide)>,
) -> (TableMeasurer, MeasureKey) {
    let key = measure_key(faces.tables(deck), office, folders);
    (measure_of(&key), key)
}

/// What a measure is made from: the deck's embedded faces' tables and the font folders'
/// tables of the families the slide names (the recorded symbol tables, the Office tables and
/// the lookup order are the same for every measure [`deck_measure`] makes). Two measures made
/// from the same tables measure alike. Tables are compared by identity: a key holds the
/// tables it names, so a table's address is never another's while the key is kept, and the
/// tables a session keeps ([`FaceMemo`], [`FolderTables`]) are the same tables from one
/// version to the next.
#[derive(Debug, Clone)]
pub struct MeasureKey {
    embedded: FaceTables,
    office: Arc<OfficeTables>,
    user_folders: FaceTables,
}

impl PartialEq for MeasureKey {
    fn eq(&self, other: &MeasureKey) -> bool {
        same_tables(&self.embedded, &other.embedded)
            && self.office == other.office
            && same_tables(&self.user_folders, &other.user_folders)
    }
}

fn same_tables(a: &FaceTables, b: &FaceTables) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((name_a, a), (name_b, b))| name_a == name_b && Arc::ptr_eq(a, b))
}

fn measure_with(
    embedded: FaceTables,
    office: &Arc<OfficeTables>,
    folders: Option<(&FolderTables, &ResolvedSlide)>,
) -> TableMeasurer {
    measure_of(&measure_key(embedded, office, folders))
}

fn measure_key(
    embedded: FaceTables,
    office: &Arc<OfficeTables>,
    folders: Option<(&FolderTables, &ResolvedSlide)>,
) -> MeasureKey {
    let user_folders = folders.map_or_else(BTreeMap::new, |(tables, slide)| {
        tables.layout_tables(slide_families(slide).iter().map(String::as_str))
    });
    MeasureKey {
        embedded,
        office: Arc::clone(office),
        user_folders,
    }
}

fn measure_of(key: &MeasureKey) -> TableMeasurer {
    let tables = SourceTables {
        embedded: key.embedded.clone(),
        bundle: key.office.bundle_faces().clone(),
        user_folders: key.user_folders.clone(),
        recorded_symbols: true,
        ..SourceTables::default()
    };
    TableMeasurer::for_rules(&POWERPOINT, Arc::clone(&key.office))
        .with_tables(Arc::new(layered_tables(&POWERPOINT_LOOKUP, &tables)))
}

/// Every family `slide`'s text names once resolved, its theme's pointers expanded: each run's
/// and each paragraph end's Latin, East Asian and complex script faces and each bullet's face,
/// in shapes, tables and groups (pptx2svg 0.3.10's `resolved_families`, which names an East
/// Asian face only for a run with East Asian text in it: a superset, measured the same, as a
/// run's East Asian face measures only its East Asian characters).
#[must_use]
pub fn slide_families(slide: &ResolvedSlide) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for element in &slide.elements {
        element_families(element, &mut out);
    }
    out
}

fn element_families(element: &Element, out: &mut BTreeSet<String>) {
    match &element.kind {
        Kind::Shape(s) => body_families(s.text.as_ref(), out),
        Kind::Table(t) => {
            for cell in t.rows.iter().flat_map(|r| &r.cells) {
                body_families(cell.text.as_ref(), out);
            }
        }
        Kind::Group { children, .. } => {
            for child in children {
                element_families(child, out);
            }
        }
        // 0.1 resolved a diagram's cached drawing as a group of its shapes
        Kind::Diagram(look) => {
            for child in &look.children {
                element_families(child, out);
            }
        }
        Kind::Connector { .. } | Kind::Picture { .. } | Kind::Frame(_) => {}
    }
}

fn run_families(p: &RunProperties, out: &mut BTreeSet<String>) {
    let faces = [&p.font_family, &p.font_family_ea, &p.font_family_cs, &p.font_family_sym];
    out.extend(faces.into_iter().flatten().filter(|f| !f.is_empty()).cloned());
}

fn body_families(body: Option<&ResolvedBody>, out: &mut BTreeSet<String>) {
    for paragraph in body.map_or(&[][..], |b| &b.paragraphs[..]) {
        for run in &paragraph.runs {
            run_families(&run.properties, out);
        }
        if let Some(end) = &paragraph.end {
            run_families(end, out);
        }
        if let Some(face) = paragraph.properties.bullet_font.as_ref().filter(|f| !f.is_empty()) {
            out.insert(face.clone());
        }
    }
}
