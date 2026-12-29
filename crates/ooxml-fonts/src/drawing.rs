//! Owns: how a drawing names a face its document name does not reach in a rasteriser that
//! files faces as resvg's font database does (docx2svg's `InstalledFonts.drawing_name`,
//! `DrawingName`, ooxml-common's `Face.rasteriser_families`, `Face.css`, `css_match` and
//! `weight_order`): the copy Word draws a family with (Word's bundle first), the family a
//! rasteriser files that file under (name ID 16 where it has one, else 1), and the CSS
//! weight, stretch and style that resolve to that file alone among the installed faces of
//! that family.
//!
//! Must not: lay anything out (the layout's faces are [`crate::WordFonts`]'), or write SVG.

use crate::bold::thickened;
use crate::catalogue::{Catalogue, FaceLoc, Folder, FontScan, Location};
use crate::embedded::EmbeddedPart;
use crate::names::NameRecord;
use crate::sfnt::Face;
use crate::store::FontStore;
use crate::substitutes::FontTable;
use crate::word::{Grade, LayoutFace, WordFontOptions, WordFonts};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// CSS's stretch keywords by `usWidthClass` (1 to 9).
const CSS_STRETCH: [&str; 9] = [
    "ultra-condensed",
    "extra-condensed",
    "condensed",
    "semi-condensed",
    "normal",
    "semi-expanded",
    "expanded",
    "extra-expanded",
    "ultra-expanded",
];

/// How a drawing names a face (`DrawingName`): the family a rasteriser files it under, and
/// the CSS weight, stretch and style that find it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingName {
    /// The family.
    pub family: String,
    /// The weight, a multiple of 100.
    pub weight: u16,
    /// The stretch keyword.
    pub stretch: &'static str,
    /// The style: `normal`, `italic` or `oblique`.
    pub style: &'static str,
    /// Whether bold text in it has a line round its letters ([`crate::bold_line_pt`]): the face
    /// is not bold.
    pub thickened: bool,
}

/// A face as a rasteriser matches it: where it is, and its `(usWeightClass, usWidthClass,
/// style)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CssFace {
    pub(crate) source: String,
    pub(crate) offset: usize,
    pub(crate) css: (u16, u16, &'static str),
}

fn u16_at(t: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*t.get(at)?, *t.get(at + 1)?]))
}

/// `(usWeightClass, usWidthClass, style)` as resvg's database reads them (`Face.css`).
pub(crate) fn css(face: &Face) -> (u16, u16, &'static str) {
    css_of(face.table(b"OS/2"))
}

/// [`css`] of a face whose `OS/2` table is `os2`.
pub(crate) fn css_of(os2: Option<&[u8]>) -> (u16, u16, &'static str) {
    let Some(os2) = os2.filter(|t| t.len() >= 64) else {
        return (400, 5, "normal");
    };
    let weight = u16_at(os2, 4).unwrap_or(400);
    let width = u16_at(os2, 6).unwrap_or(5);
    let selection = u16_at(os2, 62).unwrap_or(0);
    let style = if selection & 0x01 != 0 {
        "italic"
    } else if selection & 0x200 != 0 {
        "oblique"
    } else {
        "normal"
    };
    (weight, if (1..=9).contains(&width) { width } else { 5 }, style)
}

/// The family names a rasteriser files a face under (`rasteriser_families`): name ID 16
/// where it has one, else 1, every language's, the English one first.
pub fn rasteriser_families(face: &Face) -> Vec<String> {
    rasteriser_families_of(&face.names())
}

/// [`rasteriser_families`] of a face whose `name` table's records are `records`.
pub(crate) fn rasteriser_families_of(records: &[NameRecord]) -> Vec<String> {
    let id = if records.iter().any(|r| r.name_id == 16) { 16 } else { 1 };
    let mut chosen: Vec<_> = records.iter().filter(|r| r.name_id == id).collect();
    chosen.sort_by_key(|r| match (r.platform, r.language) {
        (3, 0x409) => 0,
        (1, 0) => 1,
        _ => 2,
    });
    let mut out: Vec<String> = Vec::new();
    for r in chosen {
        if !out.contains(&r.text) {
            out.push(r.text.clone());
        }
    }
    out
}

/// The weights tried for `desired`, best first (CSS Fonts 3, 5.2 step 4d).
fn weight_order(desired: u16, weights: &[u16]) -> Vec<u16> {
    let mut available: Vec<u16> = weights.to_vec();
    available.sort_unstable();
    available.dedup();
    let up = |pred: &dyn Fn(u16) -> bool| available.iter().copied().filter(|w| pred(*w)).collect::<Vec<_>>();
    let down = |pred: &dyn Fn(u16) -> bool| available.iter().rev().copied().filter(|w| pred(*w)).collect::<Vec<_>>();
    let mut out = Vec::new();
    if (400..=500).contains(&desired) {
        out.extend(up(&|w| desired <= w && w <= 500));
        out.extend(down(&|w| w < desired));
        out.extend(up(&|w| w > 500));
    } else if desired < 400 {
        out.extend(down(&|w| w <= desired));
        out.extend(up(&|w| w > desired));
    } else {
        out.extend(up(&|w| w >= desired));
        out.extend(down(&|w| w < desired));
    }
    out
}

/// The faces CSS font matching ends with among `faces` for `(stretch, style, weight)`.
pub(crate) fn css_match(faces: &[CssFace], stretch: u16, style: &str, weight: u16) -> Vec<CssFace> {
    let mut widths: Vec<u16> = faces.iter().map(|f| f.css.1).collect();
    widths.sort_unstable();
    widths.dedup();
    let narrower = widths.iter().rev().copied().find(|w| *w < stretch);
    let wider = widths.iter().copied().find(|w| *w > stretch);
    let chosen = if widths.contains(&stretch) {
        Some(stretch)
    } else if stretch <= 5 {
        narrower.or(wider)
    } else {
        wider.or(narrower)
    };
    let faces: Vec<&CssFace> = faces.iter().filter(|f| Some(f.css.1) == chosen).collect();
    let order: [&str; 3] = match style {
        "italic" => ["italic", "oblique", "normal"],
        "oblique" => ["oblique", "italic", "normal"],
        _ => ["normal", "oblique", "italic"],
    };
    let Some(chosen_style) = order.into_iter().find(|s| faces.iter().any(|f| f.css.2 == *s)) else {
        return Vec::new();
    };
    let faces: Vec<&CssFace> = faces.into_iter().filter(|f| f.css.2 == chosen_style).collect();
    let weights: Vec<u16> = faces.iter().map(|f| f.css.0).collect();
    let Some(&best) = weight_order(weight, &weights).first() else {
        return Vec::new();
    };
    faces.into_iter().filter(|f| f.css.0 == best).cloned().collect()
}

/// The CSS weight a drawing asks for a face of class `class` by: the multiple of 100 nearest
/// to it that `reaches` the face, else the nearest.
pub(crate) fn reaching_weight(class: u16, reaches: impl Fn(u16) -> bool) -> u16 {
    let mut candidates: Vec<u16> = (1..10).map(|k| k * 100).collect();
    candidates.sort_by_key(|w| (w.abs_diff(class), *w));
    let nearest = candidates.first().copied().unwrap_or(400);
    candidates.into_iter().find(|w| reaches(*w)).unwrap_or(nearest)
}

/// The CSS stretch keyword of a `usWidthClass`.
pub(crate) fn css_stretch(width: u16) -> &'static str {
    let at = usize::from(width).saturating_sub(1);
    CSS_STRETCH.get(at).copied().unwrap_or("normal")
}

/// Every installed face as Word draws with it -- the application's folders searched first, then
/// its bundle -- and, read
/// when first asked for, by the family a rasteriser files it under: what does not depend on
/// a document, shared by a session's documents.
pub struct DrawingIndex {
    store: Arc<dyn FontStore>,
    catalogue: Catalogue,
    pool: Mutex<Option<HashMap<String, Vec<CssFace>>>>,
}

impl std::fmt::Debug for DrawingIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrawingIndex").finish_non_exhaustive()
    }
}

impl DrawingIndex {
    /// The faces of `folders` (in Word's order; an application's, then its bundle first here).
    pub fn new(store: Arc<dyn FontStore>, folders: &[Folder]) -> DrawingIndex {
        let scan = Arc::new(FontScan::read(store.as_ref(), folders));
        DrawingIndex::with_scan(store, &scan, folders)
    }

    /// As [`DrawingIndex::new`], over `scan` (which covers `folders`): a session's layout
    /// and drawing index share one scan.
    pub fn with_scan(store: Arc<dyn FontStore>, scan: &Arc<FontScan>, folders: &[Folder]) -> DrawingIndex {
        let mut ordered: Vec<Folder> = folders.to_vec();
        ordered.sort_by_key(|f| match f.location {
            Location::Application => 0,
            Location::WordBundle => 1,
            Location::Folder => 2,
        });
        let catalogue = Catalogue::of(scan, &ordered);
        DrawingIndex {
            store,
            catalogue,
            pool: Mutex::new(None),
        }
    }

    /// Every indexed face by the family a rasteriser files it under, from the scan's
    /// summaries (no file read whole).
    fn read_pool(&self) -> HashMap<String, Vec<CssFace>> {
        let mut out: HashMap<String, Vec<CssFace>> = HashMap::new();
        let mut faces: Vec<FaceLoc> = self.catalogue.faces();
        faces.sort_by(|a, b| {
            self.catalogue
                .file(a.file)
                .cmp(&self.catalogue.file(b.file))
                .then(a.number.cmp(&b.number))
        });
        for at in faces {
            let (Some(path), Some(summary)) = (self.catalogue.file(at.file), self.catalogue.summary(at)) else {
                continue;
            };
            let entry = CssFace {
                source: path.to_owned(),
                offset: summary.offset,
                css: summary.css,
            };
            let mut names: Vec<String> = summary.families.iter().map(|n| n.to_lowercase()).collect();
            names.sort();
            names.dedup();
            for name in names {
                out.entry(name).or_default().push(entry.clone());
            }
        }
        out
    }

    fn pool_of(&self, family: &str) -> Vec<CssFace> {
        let mut pool = self.pool.lock().unwrap_or_else(PoisonError::into_inner);
        pool.get_or_insert_with(|| self.read_pool())
            .get(family)
            .cloned()
            .unwrap_or_default()
    }
}

/// The faces Word draws a document with and how a drawing names them.
pub struct DrawingFonts {
    fonts: WordFonts,
    index: Arc<DrawingIndex>,
}

impl std::fmt::Debug for DrawingFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DrawingFonts").finish_non_exhaustive()
    }
}

impl DrawingFonts {
    /// A document's drawing faces: `index`'s, with its embedded parts and font table.
    pub fn new(
        index: Arc<DrawingIndex>,
        embedded: &[EmbeddedPart],
        font_table: FontTable,
        options: WordFontOptions,
    ) -> DrawingFonts {
        let fonts = WordFonts::with_catalogue(
            Arc::clone(&index.store),
            index.catalogue.clone(),
            embedded,
            font_table,
            options,
        );
        DrawingFonts { fonts, index }
    }

    /// The face Word draws `family` in a style with (docx2svg's `drawing_face`): its bundle's
    /// copy first, then the installed ones, the document's embedded face, its substitute;
    /// `None` where no file holds it (a symbol face's recorded integers).
    pub fn drawing_face(&self, family: &str, bold: bool, italic: bool) -> Option<Arc<Face>> {
        match self.fonts.resolve(family, bold, italic).face? {
            LayoutFace::Sfnt(face) => Some(face),
            LayoutFace::Recorded(_) => None,
        }
    }

    /// How a drawing names `family` in a style; `None` where the document's name and style
    /// already reach the face Word draws, or no face is found.
    pub fn drawing_name(&self, family: &str, bold: bool, italic: bool) -> Option<DrawingName> {
        let resolution = self.fonts.resolve(family, bold, italic);
        let LayoutFace::Sfnt(face) = resolution.face? else {
            return None;
        };
        if resolution.grade == Grade::Missing {
            return None;
        }
        let families = rasteriser_families(&face);
        let first = families.first()?.clone();
        let reached = families.iter().any(|f| f.to_lowercase() == family.to_lowercase());
        let own_style = face.style().ok();
        if own_style == Some((bold, italic)) && reached {
            return None;
        }
        let own = CssFace {
            source: face.source().to_owned(),
            offset: face.offset(),
            css: css(&face),
        };
        let mut pool = vec![own.clone()];
        pool.extend(
            self.index
                .pool_of(&first.to_lowercase())
                .into_iter()
                .filter(|o| (o.source.as_str(), o.offset) != (own.source.as_str(), own.offset)),
        );
        let (weight_class, width, style) = own.css;
        let alone = |w| css_match(&pool, width, style, w) == [own.clone()];
        Some(DrawingName {
            family: first,
            weight: reaching_weight(weight_class, alone),
            stretch: css_stretch(width),
            style,
            thickened: bold && own_style.is_some_and(|(b, _)| !b) && thickened(family, Some(weight_class)),
        })
    }
}
