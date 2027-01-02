//! Owns: the measured tables PowerPoint's text is measured with -- the face packs
//! `data/faces-common.bin` (`office_tables.text.metrics.METRICS` and its OpenType kern classes,
//! with each face's italic cuts) and `data/faces-office.bin` (the faces PowerPoint has, measured
//! from their files, italic cuts included), both written by `tools/extract_font_metrics.py`, each
//! face decoded when first asked for -- each face's
//! units per em, ascender, descender and line gap, and per cut (upright, bold, italic, bold
//! italic: [`Cut`]) its advance widths and kern pairs, a style taking the nearest cut a table
//! has -- and which table a family is measured with (`office_metrics_for`, ooxml-common's
//! `fontmap.metrics_for`).
//!
//! Must not: sum advances into a width (the text engine does, through its port), or read a
//! font file.

use crate::gpos::PairKerning;
use crate::substitutes::{family_key, peeled, substitution_for};
use ooxml_base::Style;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Kern values by character pair.
pub type CharPairs = HashMap<(char, char), i32>;

/// One face's kern pairs, in one of their forms.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum KernClasses {
    /// A class matrix, as the face packs hold it.
    Classes(ClassMatrix),
    /// A class matrix several cuts share, each value times the number ([`crate::on_slides`]).
    Shared(Arc<ClassMatrix>, f64),
    /// Pairs by character, for a table built from a face read at run time (ooxml-common's
    /// `KernPairs`).
    Pairs(CharPairs),
    /// A face's `GPOS` pair adjustments read per glyph, for a face laid out from its file.
    Glyphs(GlyphKerning),
}

impl Eq for KernClasses {}

/// Kern classes and the cells between them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ClassMatrix {
    left: HashMap<char, u32>,
    right: HashMap<char, u32>,
    cells: HashMap<(u32, u32), i32>,
}

/// A face's `GPOS` `kern` feature, reached through its character map: the adjustment between
/// two characters is the one between their glyphs, rescaled to the table's em where the cut's
/// em differs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GlyphKerning {
    glyphs: Arc<HashMap<char, u16>>,
    pairs: Arc<PairKerning>,
    scale: f64,
}

impl Eq for GlyphKerning {}

impl GlyphKerning {
    /// `pairs` reached through `glyphs`, each value times `scale`.
    pub(crate) fn new(glyphs: HashMap<char, u16>, pairs: PairKerning, scale: f64) -> GlyphKerning {
        GlyphKerning {
            glyphs: Arc::new(glyphs),
            pairs: Arc::new(pairs),
            scale,
        }
    }

    fn adjustment(&self, left: char, right: char) -> i32 {
        let (Some(&l), Some(&r)) = (self.glyphs.get(&left), self.glyphs.get(&right)) else {
            return 0;
        };
        let units = self.pairs.pair(l, r);
        if units == 0 {
            return 0;
        }
        // a kern value fits far inside i32
        #[allow(clippy::cast_possible_truncation)]
        let units = units as i32;
        scaled(units, self.scale)
    }
}

/// `units` times `scale`, to the nearest.
fn scaled(units: i32, scale: f64) -> i32 {
    if scale == 1.0 {
        return units;
    }
    // a kern value fits far inside i32
    #[allow(clippy::cast_possible_truncation)]
    let scaled = (f64::from(units) * scale).round_ties_even() as i32;
    scaled
}

impl ClassMatrix {
    fn adjustment(&self, left: char, right: char) -> i32 {
        let (Some(l), Some(r)) = (self.left.get(&left), self.right.get(&right)) else {
            return 0;
        };
        self.cells.get(&(*l, *r)).copied().unwrap_or(0)
    }
}

impl KernClasses {
    fn adjustment(&self, left: char, right: char) -> i32 {
        match self {
            KernClasses::Pairs(pairs) => pairs.get(&(left, right)).copied().unwrap_or(0),
            KernClasses::Classes(m) => m.adjustment(left, right),
            KernClasses::Shared(m, scale) => scaled(m.adjustment(left, right), *scale),
            KernClasses::Glyphs(g) => g.adjustment(left, right),
        }
    }
}

/// One cut's rows of a table: its advances, the advance of a character with no entry and of
/// an East Asian one, and its kern tables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CutRows {
    pub(crate) widths: HashMap<char, u32>,
    /// The advances of the letters it is drawn with, where they are not those it is set by
    /// ([`crate::on_slides`]).
    pub(crate) drawn: HashMap<char, u32>,
    pub(crate) default_width: u32,
    pub(crate) cjk_width: u32,
    /// The OpenType `kern` feature's pairs.
    pub(crate) kerning: Option<KernClasses>,
    /// The legacy `kern` table's pairs of the face the table stands for.
    pub(crate) legacy_kerning: Option<KernClasses>,
    /// That table's pairs as the face's own file on Windows has them, where it was read and differs.
    pub(crate) windows_kerning: Option<KernClasses>,
    /// The characters that do not kern by [`KernTable::Windows`] though `legacy_kerning` has pairs of them, sorted.
    pub(crate) unkerned: Vec<char>,
    /// How far the cut reaches up and down as Windows reads it, the table's font units, where it
    /// was read from a file ([`crate::reach::of_file`], else its `hhea` metrics).
    pub(crate) reach: Option<(u32, u32)>,
}

impl CutRows {
    /// Whether `left` or `right` is a character Windows does not kern.
    fn leaves_unkerned(&self, left: char, right: char) -> bool {
        [left, right].iter().any(|ch| self.unkerned.binary_search(ch).is_ok())
    }
}

/// One measured face.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfficeFace {
    /// The table's name (`Carlito`, `Aptos`).
    pub name: String,
    /// Units per em.
    pub units_per_em: u32,
    /// `hhea` ascender, font units.
    pub ascender: i32,
    /// `hhea` descender, font units (negative).
    pub descender: i32,
    /// The Office face's line gap, font units, where it was measured.
    pub line_gap: Option<i32>,
    /// Whether the face is a variable one.
    pub variable: bool,
    /// Each cut's rows, in [`Cut`]'s order; a cut with no advances has none of its own.
    pub(crate) cuts: [CutRows; 4],
    /// The table a slide's text is set by, where that is another ([`crate::on_slides`]).
    pub(crate) slides: Option<Arc<OfficeFace>>,
}

/// One of a face's kern tables (ooxml-common's `kerning.KERNING_TABLES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernTable {
    /// The OpenType `kern` feature (`GPOS`).
    Feature,
    /// The legacy `kern` table of the face the table stands for.
    Legacy,
    /// The legacy table as PowerPoint for Windows kerns by it: of the characters that share a
    /// glyph the last one alone, and by the pairs of the file on Windows where they were read
    /// (decision text-kerning-windows-2027-01-01).
    Windows,
    /// No kerning.
    None,
}

/// Which of a face's kern pairs an application lays a line out with
/// (ooxml-common's `kerning.KerningSource`): one table for a static face, one for a
/// variable one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KerningSource {
    /// The table a static face is kerned from.
    pub static_face: KernTable,
    /// The table a variable face is kerned from.
    pub variable_face: KernTable,
}

impl KerningSource {
    /// The OpenType feature for every face: the shared default.
    pub const FEATURE: KerningSource = KerningSource {
        static_face: KernTable::Feature,
        variable_face: KernTable::Feature,
    };
    /// PowerPoint's (measured): a static face's legacy table as on Windows, a variable face's feature.
    pub const POWERPOINT: KerningSource = KerningSource {
        static_face: KernTable::Windows,
        variable_face: KernTable::Feature,
    };
    /// Word's, where a run kerns at all: the legacy table, nothing for a variable face.
    pub const WORD: KerningSource = KerningSource {
        static_face: KernTable::Legacy,
        variable_face: KernTable::None,
    };
    /// No kerning.
    pub const NONE: KerningSource = KerningSource {
        static_face: KernTable::None,
        variable_face: KernTable::None,
    };
}

/// A table's cut: the rows a style is read from where the table has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cut {
    Upright,
    Bold,
    Italic,
    BoldItalic,
}

impl Cut {
    /// The cut `style` names.
    pub(crate) fn of(style: Style) -> Cut {
        match (style.bold, style.italic) {
            (false, false) => Cut::Upright,
            (true, false) => Cut::Bold,
            (false, true) => Cut::Italic,
            (true, true) => Cut::BoldItalic,
        }
    }

    /// The cuts a style's rows are looked for in, in order, where the table lacks its own:
    /// a bold italic from the bold, then the italic, then the upright; an italic or a bold
    /// from the upright (decision italic-advances-2026-12-16; the fallbacks are not
    /// measured from PowerPoint: an italic laid out from the upright is drawn slanted).
    pub(crate) fn order(self) -> &'static [Cut] {
        match self {
            Cut::Upright => &[Cut::Upright],
            Cut::Bold => &[Cut::Bold, Cut::Upright],
            Cut::Italic => &[Cut::Italic, Cut::Upright],
            Cut::BoldItalic => &[Cut::BoldItalic, Cut::Bold, Cut::Italic, Cut::Upright],
        }
    }
}

impl OfficeFace {
    /// How far it reaches above its baseline and below it in `style` (its nearest cut's), in ems:
    /// as the cut's file says for Windows, else the upright's, else the table's `hhea` ascender and descender.
    #[must_use]
    pub fn reaches(&self, style: Style) -> (f64, f64) {
        let own = (self.ascender.unsigned_abs(), self.descender.unsigned_abs());
        let upright = self.rows(Cut::Upright).reach;
        let (up, down) = self.measured(style).reach.or(upright).unwrap_or(own);
        let em = f64::from(self.units_per_em);
        (f64::from(up) / em, f64::from(down) / em)
    }

    /// The rows of `cut`.
    pub(crate) fn rows(&self, cut: Cut) -> &CutRows {
        let [upright, bold, italic, bold_italic] = &self.cuts;
        match cut {
            Cut::Upright => upright,
            Cut::Bold => bold,
            Cut::Italic => italic,
            Cut::BoldItalic => bold_italic,
        }
    }

    /// The rows of `cut`, to fill.
    pub(crate) fn rows_mut(&mut self, cut: Cut) -> &mut CutRows {
        let [upright, bold, italic, bold_italic] = &mut self.cuts;
        match cut {
            Cut::Upright => upright,
            Cut::Bold => bold,
            Cut::Italic => italic,
            Cut::BoldItalic => bold_italic,
        }
    }

    /// The rows `style` is measured with: its cut's where the table has its advances, else
    /// the nearest cut's that it has ([`Cut::order`]).
    fn measured(&self, style: Style) -> &CutRows {
        Cut::of(style)
            .order()
            .iter()
            .map(|cut| self.rows(*cut))
            .find(|rows| !rows.widths.is_empty())
            .unwrap_or_else(|| self.rows(Cut::Upright))
    }

    /// Whether the table has advances of its own for `style`'s cut.
    #[must_use]
    pub fn has_cut(&self, style: Style) -> bool {
        !self.rows(Cut::of(style)).widths.is_empty()
    }

    /// The measured advance of `ch` in `style`, where the table has one.
    pub fn advance(&self, ch: char, style: Style) -> Option<u32> {
        self.widths(style).get(&ch).copied()
    }

    /// The advance of the letter `ch` is drawn with in `style`, where the table has one: another than
    /// [`OfficeFace::advance`] where a slide sets a face by Windows' version of it.
    #[must_use]
    pub fn drawn_advance(&self, ch: char, style: Style) -> Option<u32> {
        let rows = self.measured(style);
        rows.drawn.get(&ch).or_else(|| rows.widths.get(&ch)).copied()
    }

    /// The table a slide's text in this face is set by: Windows' version's numbers where the face is
    /// read from the font package's own file and Windows has another version, else this one.
    #[must_use]
    pub fn on_slides(&self) -> &OfficeFace {
        self.slides.as_deref().unwrap_or(self)
    }

    /// Every character's advance in `style` (its nearest cut's, [`Cut::order`]).
    pub fn widths(&self, style: Style) -> &HashMap<char, u32> {
        &self.measured(style).widths
    }

    /// The advance of a character with no entry, in `style`.
    #[must_use]
    pub fn default_width(&self, style: Style) -> u32 {
        self.measured(style).default_width
    }

    /// The advance of an East Asian character, in `style`.
    #[must_use]
    pub fn cjk_width(&self, style: Style) -> u32 {
        self.measured(style).cjk_width
    }

    /// The legacy `kern` pairs by character, upright and bold, of a table built from a face
    /// read at run time (`None`: it has no legacy pairs).
    pub fn legacy_pairs(&self) -> Option<(&CharPairs, Option<&CharPairs>)> {
        let pairs = |cut: Cut| match self.rows(cut).legacy_kerning.as_ref()? {
            KernClasses::Pairs(pairs) => Some(pairs),
            KernClasses::Classes(_) | KernClasses::Shared(..) | KernClasses::Glyphs(_) => None,
        };
        Some((pairs(Cut::Upright)?, pairs(Cut::Bold)))
    }

    /// Whether the table has bold advances.
    pub fn has_bold_widths(&self) -> bool {
        self.has_cut(Style::BOLD)
    }

    /// Whether the bold table says nothing the upright one does not (no bold cut).
    pub fn bold_is_indistinguishable(&self) -> bool {
        let (bold, upright) = (self.rows(Cut::Bold), self.rows(Cut::Upright));
        bold.widths == upright.widths && bold.cjk_width == upright.cjk_width
    }

    /// Whether the face kerns (its OpenType kern feature).
    pub fn kerns(&self) -> bool {
        self.rows(Cut::Upright).kerning.is_some()
    }

    /// The OpenType kern adjustment between two characters, font units; the classes of
    /// `style`'s cut where the table has them, else its nearest cut's ([`Cut::order`]).
    pub fn kern(&self, left: char, right: char, style: Style) -> i32 {
        self.kern_in(KernTable::Feature, left, right, style)
    }

    /// Whether `source` names a table this face has (`kern_table(source) is not None`).
    pub fn kerns_from(&self, source: KerningSource) -> bool {
        self.table(self.which(source), Cut::Upright).is_some()
    }

    /// The adjustment between two characters from the table `source` names for this face,
    /// font units; that of `style`'s cut where the table has one, else its nearest cut's
    /// ([`Cut::order`]). 0 where it names none.
    pub fn kern_from(&self, source: KerningSource, left: char, right: char, style: Style) -> i32 {
        self.kern_in(self.which(source), left, right, style)
    }

    fn kern_in(&self, which: KernTable, left: char, right: char, style: Style) -> i32 {
        self.kern_order(style)
            .iter()
            .find_map(|cut| Some((self.table(which, *cut)?, self.rows(*cut))))
            .map_or(0, |(table, rows)| match table.adjustment(left, right) {
                units if units != 0 && which == KernTable::Windows && rows.leaves_unkerned(left, right) => 0,
                units => units,
            })
    }

    /// The cuts `style`'s kern pairs are looked for in: an italic cut measured with its own
    /// advances is kerned from its own tables alone, as its file is (no table: no kerning);
    /// one that falls back takes its fallback's ([`Cut::order`]). The upright and bold keep
    /// the order they had before the italic cuts' rows (decision italic-office-cuts-2026-12-17).
    fn kern_order(&self, style: Style) -> &'static [Cut] {
        match Cut::of(style) {
            Cut::Italic if self.has_cut(style) => &[Cut::Italic],
            Cut::BoldItalic if self.has_cut(style) => &[Cut::BoldItalic],
            cut => cut.order(),
        }
    }

    fn which(&self, source: KerningSource) -> KernTable {
        if self.variable {
            source.variable_face
        } else {
            source.static_face
        }
    }

    fn table(&self, which: KernTable, cut: Cut) -> Option<&KernClasses> {
        let rows = self.rows(cut);
        match which {
            KernTable::Feature => rows.kerning.as_ref(),
            KernTable::Legacy => rows.legacy_kerning.as_ref(),
            KernTable::Windows => rows.windows_kerning.as_ref().or(rows.legacy_kerning.as_ref()),
            KernTable::None => None,
        }
    }
}

/// A packed face: its deflated rows, and the table they give once decoded (boxed: an
/// `OfficeFace` held in place is about 1 KB, which every one of the thousands of packed
/// faces kept, decoded or not -- 3.2 MB for the index alone).
struct Packed {
    blob: &'static [u8],
    face: OnceLock<Option<Box<OfficeFace>>>,
    /// Whether it is one of the common tables (`faces-common.bin`).
    common: bool,
}

/// Every packed face by name: the common tables, then the faces PowerPoint has (the latter
/// never name one of the former; the generator keeps them apart).
fn packed() -> &'static HashMap<String, Packed> {
    static PACKED: OnceLock<HashMap<String, Packed>> = OnceLock::new();
    PACKED.get_or_init(|| {
        [
            (include_bytes!("../data/faces-common.bin").as_slice(), true),
            (include_bytes!("../data/faces-office.bin"), false),
        ]
        .into_iter()
        .flat_map(|(pack, common)| crate::pack::index(pack).into_iter().map(move |found| (found, common)))
        .map(|((name, blob), common)| {
            (
                name,
                Packed {
                    blob,
                    face: OnceLock::new(),
                    common,
                },
            )
        })
        .collect()
    })
}

/// The names of every measured table.
pub(crate) fn face_names() -> impl Iterator<Item = &'static str> {
    packed().keys().map(String::as_str)
}

fn parse(text: &str) -> HashMap<String, OfficeFace> {
    let mut out: HashMap<String, OfficeFace> = HashMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let (Some(&kind), Some(&name)) = (fields.first(), fields.get(1)) else {
            continue;
        };
        let rest = fields.get(2..).unwrap_or(&[]);
        let face = out.entry(name.to_owned()).or_insert_with(|| OfficeFace {
            name: name.to_owned(),
            ..OfficeFace::default()
        });
        match kind {
            "face" => read_face(face, rest),
            "widths" => face.rows_mut(Cut::Upright).widths = advances(rest.first().copied().unwrap_or("")),
            "bold-widths" => face.rows_mut(Cut::Bold).widths = advances(rest.first().copied().unwrap_or("")),
            "italic-widths" => face.rows_mut(Cut::Italic).widths = advances(rest.first().copied().unwrap_or("")),
            "bold-italic-widths" => {
                face.rows_mut(Cut::BoldItalic).widths = advances(rest.first().copied().unwrap_or(""));
            }
            "unkerned" => {
                for (rows, field) in face.cuts.iter_mut().zip(rest) {
                    rows.unkerned = field.split(',').filter_map(code).collect();
                }
            }
            _ => read_kern(face, kind, rest),
        }
    }
    out
}

fn read_face(face: &mut OfficeFace, fields: &[&str]) {
    let n = |i: usize| fields.get(i).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let u = |i: usize| u32::try_from(n(i)).unwrap_or(0);
    face.units_per_em = u(0);
    face.ascender = i32::try_from(n(1)).unwrap_or(0);
    face.descender = i32::try_from(n(2)).unwrap_or(0);
    face.line_gap = fields.get(3).and_then(|v| v.parse().ok());
    let upright = face.rows_mut(Cut::Upright);
    upright.default_width = u(4);
    upright.cjk_width = u(5);
    let bold = face.rows_mut(Cut::Bold);
    bold.default_width = u(6);
    bold.cjk_width = u(7);
    face.variable = n(8) == 1;
    // the italic cuts' default and East Asian widths, where the face has them (`-` for a cut
    // it has no file of)
    for (cut, at) in [(Cut::Italic, 9), (Cut::BoldItalic, 11)] {
        let rows = face.rows_mut(cut);
        rows.default_width = u(at);
        rows.cjk_width = u(at + 1);
    }
}

fn code(hex: &str) -> Option<char> {
    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
}

pub(crate) fn advances(field: &str) -> HashMap<char, u32> {
    field
        .split(' ')
        .filter_map(|pair| {
            let (c, a) = pair.split_once(':')?;
            Some((code(c)?, a.parse().ok()?))
        })
        .collect()
}

fn classes(fields: &[&str]) -> HashMap<char, u32> {
    let mut out = HashMap::new();
    for (i, group) in fields.iter().enumerate() {
        let class = u32::try_from(i + 1).unwrap_or(u32::MAX);
        for ch in group.split(',').filter_map(code) {
            out.insert(ch, class);
        }
    }
    out
}

fn read_kern(face: &mut OfficeFace, kind: &str, fields: &[&str]) {
    let (which, kind) = [("legacy-", KernTable::Legacy), ("windows-", KernTable::Windows)]
        .into_iter()
        .find_map(|(prefix, which)| Some((which, kind.strip_prefix(prefix)?)))
        .unwrap_or((KernTable::Feature, kind));
    let (cut, what) = [
        ("bold-italic-", Cut::BoldItalic),
        ("italic-", Cut::Italic),
        ("bold-", Cut::Bold),
    ]
    .into_iter()
    .find_map(|(prefix, cut)| Some((cut, kind.strip_prefix(prefix)?)))
    .unwrap_or((Cut::Upright, kind));
    let rows = face.rows_mut(cut);
    let table = match which {
        KernTable::Legacy => &mut rows.legacy_kerning,
        KernTable::Windows => &mut rows.windows_kerning,
        KernTable::Feature | KernTable::None => &mut rows.kerning,
    };
    let KernClasses::Classes(table) = table.get_or_insert_with(|| KernClasses::Classes(ClassMatrix::default())) else {
        return;
    };
    read_matrix(table, what, fields);
}

/// Reads one row of a class matrix, of the kind `what`, into `table`.
pub(crate) fn read_matrix(table: &mut ClassMatrix, what: &str, fields: &[&str]) {
    match what {
        "kern-left" => table.left = classes(fields),
        "kern-right" => table.right = classes(fields),
        "kern-cells" => {
            table.cells = fields
                .first()
                .copied()
                .unwrap_or("")
                .split(' ')
                .filter_map(|cell| {
                    let mut parts = cell.split(':');
                    let l = parts.next()?.parse().ok()?;
                    let r = parts.next()?.parse().ok()?;
                    Some(((l, r), parts.next()?.parse().ok()?))
                })
                .collect();
        }
        _ => {}
    }
}

/// A measured table by its name.
pub(crate) fn office_face(name: &str) -> Option<&'static OfficeFace> {
    let packed = packed().get(name)?;
    packed
        .face
        .get_or_init(|| {
            crate::pack::rows(packed.blob)
                .and_then(|rows| parse(&rows).remove(name))
                .map(Box::new)
        })
        .as_deref()
}

/// The measured table of the very face `family` names, by its key and then with weight
/// qualifiers peeled off ("Poppins Light" -> Poppins's), or `None`. Unlike
/// `office_metrics_for` this reaches the tables no substitution row points at: the open
/// faces Office downloads from its cloud catalog (decision missing-face-calibri-2026-12-02).
pub(crate) fn office_own_face(family: &str) -> Option<&'static OfficeFace> {
    let own = |family: &str| peeled(family, face_by_key);
    own(family).or_else(|| own(english_family(family)?))
}

/// The measured table whose name has `key` as its family key.
fn face_by_key(key: &str) -> Option<&'static OfficeFace> {
    static BY_KEY: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let by_key = BY_KEY.get_or_init(|| face_names().map(|name| (family_key(name), name)).collect());
    by_key.get(key).and_then(|name| office_face(name))
}

/// The measured table of the cut `family` names, by its key alone (no qualifier peeled):
/// a weight's or width's own GDI family ("Calibri Light", "Poppins Medium", "Arial Narrow"),
/// in English or as the face names itself in another language (`data/face-names.tsv`), or
/// any other face the Office tables hold under that name. `None` where none is held: a full
/// name such as "DM Sans Bold" is no cut's family (decision named-weights-2026-12-03).
pub(crate) fn office_cut(family: &str) -> Option<&'static OfficeFace> {
    face_by_key(&family_key(family)).or_else(|| face_by_key(&family_key(english_family(family)?)))
}

/// The family a face PowerPoint has names itself in English, for its name in another language
/// (`data/face-names.tsv`: `微软雅黑` -> Microsoft YaHei; PowerPoint draws such a run in that
/// face, `powerpoint/observations/localised-names.json`); `None` for any other name.
#[must_use]
pub fn english_family(name: &str) -> Option<&'static str> {
    static BY_KEY: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let by_key = BY_KEY.get_or_init(|| {
        include_str!("../data/face-names.tsv")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once('\t'))
            .map(|(other, family)| (family_key(other), family))
            .collect()
    });
    by_key.get(&family_key(name)).copied()
}

/// The measured table of the very face `family` names, for a caller that must know that
/// face's own widths or say it cannot (ooxml-common's `fontmap.own_metrics`: a spreadsheet's
/// fitted column widths, where a near face is a wrong width): a common table of its own
/// (Aptos Narrow, Carlito), or a Latin clone's measured to the same widths with no caveat
/// (Calibri -> Carlito, Arial -> Arimo). `None` for Calibri Light, Aptos Light, an East Asian
/// face reached by another name, and the faces only PowerPoint's own tables hold.
pub(crate) fn own_metrics(family: &str) -> Option<&'static OfficeFace> {
    if family.is_empty() {
        return None;
    }
    let key = family_key(family);
    static COMMON: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let common = COMMON.get_or_init(|| {
        packed()
            .iter()
            .filter(|(_, p)| p.common)
            .map(|(name, _)| (family_key(name), name.as_str()))
            .collect()
    });
    if let Some(name) = common.get(&key) {
        return office_face(name);
    }
    let row = substitution_for(family)?;
    (row.same_metrics && !row.caveat && !row.east_asian && family_key(&row.office) == key)
        .then(|| office_face(&row.metrics))
        .flatten()
}

/// The table a family is measured with (its substitution row's), or `None` when nothing
/// is known of it.
pub(crate) fn office_metrics_for(family: &str) -> Option<&'static OfficeFace> {
    substitution_for(family).and_then(|row| office_face(&row.metrics))
}

/// The faces [`table_advance`] answers for, lowercased, with their tables (docx2svg's
/// `measure.TABLES`).
const ADVANCE_TABLES: [(&str, &str); 6] = [
    ("calibri", "Carlito"),
    ("arial", "Arimo"),
    ("times new roman", "Tinos"),
    ("courier new", "Cousine"),
    ("cambria", "Cambria"),
    ("aptos", "Aptos"),
];

/// Where the installed face (Word's bundle and the macOS copy agree) differs from its table:
/// Arimo is a metric clone of Arial, not a copy (docx2svg's `measure._OVERRIDES`).
const ADVANCE_OVERRIDES: [(&str, bool, char, u32); 2] =
    [("arial", false, '\u{2c6}', 682), ("arial", true, '\u{b5}', 1180)];

/// The advance of `ch` in `family` (upright or bold) from the measured tables, and their
/// units per em, for the six faces they hold (docx2svg's `TableAdvances.advance`); `None`
/// for another face, an italic one, or a character the table lacks.
#[must_use]
pub fn table_advance(family: &str, bold: bool, italic: bool, ch: char) -> Option<(u32, u32)> {
    let key = family.to_lowercase();
    let (_, name) = ADVANCE_TABLES.iter().find(|(face, _)| *face == key)?;
    if italic {
        return None;
    }
    let table = office_face(name)?;
    if bold && !table.has_bold_widths() {
        return None;
    }
    let advance = ADVANCE_OVERRIDES
        .iter()
        .find(|(face, b, c, _)| *face == key && *b == bold && *c == ch)
        .map(|(.., advance)| *advance)
        .or_else(|| table.advance(ch, Style::new(bold, false)))?;
    Some((advance, table.units_per_em))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `powerpoint/observations/localised-names.json`: PowerPoint draws a run naming `微软雅黑`
    /// in Microsoft YaHei, `等线` in DengXian, `맑은 고딕` in Malgun Gothic.
    #[test]
    fn a_face_named_in_another_language_is_measured_as_the_face_it_names() {
        assert_eq!(english_family("微软雅黑"), Some("Microsoft YaHei"));
        assert_eq!(english_family("맑은 고딕"), Some("Malgun Gothic"));
        assert_eq!(english_family("Calibri"), None);
        assert_eq!(
            office_own_face("微软雅黑").map(|f| f.name.as_str()),
            Some("Microsoft YaHei")
        );
        assert_eq!(office_own_face("等线").map(|f| f.name.as_str()), Some("DengXian"));
        assert_eq!(crate::covers("微软雅黑", '漢'), Some(true));
    }

    /// A row of `data/windows-advances.tsv`: a face, its cut and that cut's advances, in the face's units.
    fn stated(line: &str) -> (&OfficeFace, Cut, Vec<(char, u32)>) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [name, cut, em, advances] = cells.try_into().expect(line);
        let cut = match cut {
            "regular" => Cut::Upright,
            "bold" => Cut::Bold,
            "italic" => Cut::Italic,
            "bold_italic" => Cut::BoldItalic,
            _ => panic!("{line}"),
        };
        let face = office_face(name).expect(name);
        assert_eq!(em.parse(), Ok(face.units_per_em), "{name}");
        let pair = |pair: &str| {
            let (point, advance) = pair.split_once(':')?;
            let ch = char::from_u32(u32::from_str_radix(point, 16).ok()?)?;
            Some((ch, advance.parse().ok()?))
        };
        (face, cut, advances.split(' ').map(|p| pair(p).expect(p)).collect())
    }

    /// `data/windows-advances.tsv`: each row is of a face and cut the tables have, and what it
    /// says is what they hold; a character they have not is one the fallback's rows have.
    #[test]
    fn the_advances_measured_on_windows_are_the_tables() {
        let rows = include_str!("../data/windows-advances.tsv").lines();
        let mut held = 0;
        let added = |line: &&str| line.split('\t').nth(1) == Some("added");
        for (face, cut, advances) in rows.filter(|line| !line.starts_with('#') && !added(line)).map(stated) {
            let widths = &face.rows(cut).widths;
            assert!(!widths.is_empty(), "{} {cut:?}", face.name);
            for (ch, advance) in advances {
                match widths.get(&ch) {
                    Some(ours) => assert_eq!(*ours, advance, "{} {cut:?} {ch}", face.name),
                    None => assert_eq!(crate::covers(&face.name, ch), Some(true), "{} {ch}", face.name),
                }
                held += usize::from(widths.contains_key(&ch));
            }
        }
        assert!(held > 300, "{held}");
    }

    /// Its `added` rows: characters a face has on Windows and not on the Mac, which the fallback's
    /// rows have at that advance.
    #[test]
    fn the_characters_windows_adds_are_the_fallbacks() {
        let rows = include_str!("../data/windows-advances.tsv").lines();
        let mut added = 0;
        for cells in rows.map(|line| line.split('\t').collect::<Vec<_>>()) {
            let [name, "added", em, advances] = cells[..] else {
                continue;
            };
            for (point, advance) in advances.split(' ').map(|pair| pair.split_once(':').unwrap()) {
                let ch = char::from_u32(u32::from_str_radix(point, 16).unwrap()).unwrap();
                let held = crate::script_advance(name, ch, false).unwrap();
                let held = (held.advance.to_string(), held.units_per_em.to_string());
                assert_eq!(held, (advance.to_owned(), em.to_owned()), "{name} {ch}");
                added += 1;
            }
        }
        assert!(added >= 3, "{added}");
    }

    #[test]
    fn tables_are_read() {
        let carlito = office_face("Carlito").unwrap();
        assert_eq!(
            (carlito.units_per_em, carlito.ascender, carlito.descender),
            (2048, 1950, -550)
        );
        assert_eq!(carlito.advance(' ', Style::REGULAR), Some(463));
        assert!(carlito.kerns());
        assert_eq!(office_metrics_for("Calibri").unwrap().name, "Carlito");
        assert!(office_metrics_for("No Such Face").is_none());
    }

    #[test]
    fn own_metrics_is_the_very_face_or_none() {
        // ooxml-common's own_metrics, asked of the frozen 0.1 (lane ph4-xf, 2026-12-09)
        let own = |f: &str| own_metrics(f).map(|t| t.name.as_str());
        for (family, table) in [
            ("Calibri", Some("Carlito")),
            (" calibri ", Some("Carlito")),
            ("Calibri Light", None),
            ("Arial", Some("Arimo")),
            ("Helvetica", Some("Arimo")),
            ("Times", Some("Tinos")),
            ("Courier New", Some("Cousine")),
            ("Cambria", Some("Cambria")),
            ("Aptos Narrow", Some("Aptos Narrow")),
            ("Aptos Light", None),
            ("Liberation Sans", None),
            ("Consolas", Some("Consolas")),
            ("MS Gothic", None),
            ("Verdana", None),
            ("Segoe UI", None),
            ("", None),
        ] {
            assert_eq!(own(family), table, "{family}");
        }
    }

    #[test]
    fn every_packed_face_decodes_to_its_own_table() {
        // both packs are read, and a face is decoded from its own blob only
        let names: Vec<_> = face_names().collect();
        assert!(names.contains(&"Carlito") && names.contains(&"Tahoma") && names.contains(&"DM Sans"));
        for name in names {
            let face = office_face(name);
            assert!(face.is_some(), "{name} does not decode");
            let face = face.unwrap();
            assert_eq!(face.name, name);
            assert!(face.units_per_em > 0, "{name}");
        }
        assert_eq!(office_own_face("Tahoma Bold").map(|f| f.name.as_str()), Some("Tahoma"));
    }

    #[test]
    fn a_named_cut_is_found_by_its_own_name_alone() {
        // a weight's GDI family has a table of its own (named-weights-2026-12-03)
        let cut = |name: &str| office_cut(name).map(|f| f.name.as_str());
        assert_eq!(cut("Calibri Light"), Some("Calibri Light"));
        assert_eq!(cut("poppins medium"), Some("Poppins Medium"));
        assert_eq!(cut("Segoe UI Semibold"), Some("Segoe UI Semibold"));
        // in another language, through the cut's own name
        assert_eq!(cut("等线 Light"), Some("DengXian Light"));
        // a full name is no cut's family; nothing is peeled here
        assert_eq!(cut("DM Sans Bold"), None);
        assert_eq!(cut("Inter SemiBold"), None);
    }

    /// A pack's italic rows: the italic cuts' advances and kern classes, and their default and
    /// East Asian widths at the end of the `face` line (`-` for a cut the face has no file of).
    #[test]
    fn italic_rows_are_read_into_their_cuts() {
        let text = "face\tMade Up\t1000\t800\t-200\t0\t500\t1000\t520\t1000\t0\t480\t990\t-\t-\n\
                    widths\tMade Up\t41:600 56:600\n\
                    italic-widths\tMade Up\t41:580 56:570\n\
                    legacy-italic-kern-left\tMade Up\t41\n\
                    legacy-italic-kern-right\tMade Up\t56\n\
                    legacy-italic-kern-cells\tMade Up\t1:1:-60\n";
        let face = parse(text).remove("Made Up").expect("parsed");
        assert!(face.has_cut(Style::ITALIC) && !face.has_cut(Style::BOLD_ITALIC));
        assert_eq!(face.advance('A', Style::ITALIC), Some(580));
        assert_eq!(
            (face.default_width(Style::ITALIC), face.cjk_width(Style::ITALIC)),
            (480, 990)
        );
        assert_eq!(face.kern_from(KerningSource::POWERPOINT, 'A', 'V', Style::ITALIC), -60);
        assert_eq!(face.kern_from(KerningSource::POWERPOINT, 'A', 'V', Style::REGULAR), 0);
        // the bold italic it has no file of: the italic's advances (no bold rows either)
        assert_eq!(face.advance('A', Style::BOLD_ITALIC), Some(580));
        assert!(face.rows(Cut::Upright).kerning.is_none(), "no stray upright table");
    }

    /// An italic cut with advances of its own is kerned from its own tables alone (no table: no
    /// kerning, as its file); a cut that falls back kerns as its fallback; the bold keeps its
    /// order (decision italic-office-cuts-2026-12-17).
    #[test]
    fn an_italic_cut_of_its_own_is_kerned_from_its_own_tables() {
        let pairs = |v: i32| Some(KernClasses::Pairs(HashMap::from([(('A', 'V'), v)])));
        let mut face = OfficeFace {
            name: "Made Up".into(),
            units_per_em: 1000,
            ..OfficeFace::default()
        };
        face.rows_mut(Cut::Upright).widths = HashMap::from([('A', 600), ('V', 600)]);
        face.rows_mut(Cut::Upright).legacy_kerning = pairs(-80);
        face.rows_mut(Cut::Bold).widths = HashMap::from([('A', 640), ('V', 640)]);
        let kern = |face: &OfficeFace, style| face.kern_from(KerningSource::POWERPOINT, 'A', 'V', style);
        assert_eq!(kern(&face, Style::BOLD), -80);
        assert_eq!(kern(&face, Style::ITALIC), -80, "no italic cut: the upright's pairs");
        face.rows_mut(Cut::Italic).widths = HashMap::from([('A', 580), ('V', 580)]);
        assert_eq!(kern(&face, Style::ITALIC), 0, "an italic cut with no table of its own");
        face.rows_mut(Cut::Italic).legacy_kerning = pairs(-60);
        assert_eq!(kern(&face, Style::ITALIC), -60);
        // no bold italic of its own: its fallbacks' order (bold, italic, upright)
        assert_eq!(kern(&face, Style::BOLD_ITALIC), -60);
    }

    /// Slides alone kern by what Windows has otherwise: a stand-in's table by the Office face's
    /// characters (Calibri's hyphen shares its glyph with U+2010; Carlito's has one of its own), a face whose
    /// file there has other pairs by those, in each of its cuts.
    #[test]
    fn slides_kern_as_windows_does_and_word_by_the_measured_table() {
        let kern = |name: &str, (left, right), style| {
            let face = office_metrics_for(name).expect(name);
            [KerningSource::POWERPOINT, KerningSource::WORD].map(|source| face.kern_from(source, left, right, style))
        };
        let upright = Style::REGULAR;
        for style in [upright, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC] {
            let [slides, word] = kern("Calibri", ('T', '-'), style);
            assert!(slides == 0 && word < 0, "{slides} {word}");
        }
        for (face, pair) in [("Calibri", ('A', 'V')), ("Arial", ('Y', '-')), ("Arial", ('A', ' '))] {
            let [slides, word] = kern(face, pair, upright);
            assert!(slides == word && word < 0, "{face} {pair:?}");
        }
        for face in ["Arial", "Times New Roman"] {
            let [slides, word] = kern(face, ('Y', ';'), upright);
            assert!(slides == 0 && word < 0, "{face}");
        }
        let mut cuts = 0;
        let lines = include_str!("../data/windows-pairs.tsv").lines();
        for line in lines.filter(|line| !line.starts_with('#')) {
            let cells: Vec<Vec<&str>> = line.split('\t').map(|cell| cell.split(' ').collect()).collect();
            let (name, cut) = line.split_once('\t').unwrap();
            let style = Style::new(cut.starts_with("bold"), cut.contains("italic\t"));
            let face = office_face(name).expect(name);
            let [_, _, em, left, right, matrix] = &cells[..] else {
                let silent: Vec<char> = cells[3][0].split(',').filter_map(code).collect();
                assert_eq!(
                    (cells[2][0], &face.rows(Cut::of(style)).unkerned),
                    ("unkerned", &silent)
                );
                continue;
            };
            assert_eq!(face.units_per_em.to_string(), em[0], "{name}");
            for cell in matrix.iter().step_by(7) {
                let [l, r, units] = [0, 1, 2].map(|i| cell.split(':').nth(i).unwrap().parse::<i32>().unwrap());
                let first = |of: &[&str], at: i32| {
                    let class = of[usize::try_from(at).unwrap() - 1];
                    code(class.split(',').next().unwrap()).unwrap()
                };
                let (a, b) = (first(left, l), first(right, r));
                let slides = face.kern_from(KerningSource::POWERPOINT, a, b, style);
                assert_eq!(slides, units, "{name} {style:?} {a}{b}");
            }
            cuts += 1;
        }
        assert_eq!(cuts, 18);
    }

    /// The italic cuts measured from the faces' own italic files: the clones' (Carlito, Arimo,
    /// Tinos, Cousine, Caladea), the measured-only Office faces' and the faces PowerPoint has;
    /// a face whose italic is not on the measuring Mac (Segoe UI: Office's cloud cache had
    /// dropped it) keeps the upright, drawn slanted.
    #[test]
    fn the_packs_hold_italic_cuts() {
        for name in [
            "Carlito",
            "Arimo",
            "Tinos",
            "Cousine",
            "Caladea",
            "Cambria",
            "Aptos",
            "Aptos Narrow",
            "Garamond",
            "Georgia",
            "Palatino Linotype",
            "Perpetua",
            "Gill Sans MT",
            "Verdana",
            "Calibri Light",
        ] {
            let face = office_face(name).expect(name);
            assert!(face.has_cut(Style::ITALIC), "{name}");
            if name != "Cousine" {
                assert_ne!(face.widths(Style::ITALIC), face.widths(Style::REGULAR), "{name}");
            }
        }
        for name in ["Carlito", "Cambria", "Aptos", "Garamond"] {
            assert!(office_face(name).expect(name).has_cut(Style::BOLD_ITALIC), "{name}");
        }
        let segoe = office_face("Segoe UI").expect("Segoe UI");
        assert!(!segoe.has_cut(Style::ITALIC) && !segoe.has_cut(Style::BOLD_ITALIC));
        assert_eq!(segoe.widths(Style::ITALIC), segoe.widths(Style::REGULAR));
    }

    /// A substitution row draws an italic cut wherever its table has one: no row whose table
    /// measures an italic is drawn slanted (`has_italic_cut`).
    #[test]
    fn a_row_whose_table_has_an_italic_cut_draws_one() {
        for row in crate::substitutes::office_substitutions() {
            if office_face(&row.metrics).is_some_and(|face| face.has_cut(Style::ITALIC)) {
                assert!(row.has_italic_cut, "{}", row.office);
            }
        }
    }

    #[test]
    fn table_advances() {
        assert_eq!(table_advance("Calibri", false, false, ' '), Some((463, 2048)));
        assert_eq!(table_advance("ARIAL", true, false, '\u{b5}').map(|a| a.0), Some(1180));
        assert_eq!(table_advance("Calibri", false, true, ' '), None);
        assert_eq!(table_advance("Carlito", false, false, ' '), None);
    }
}
