//! Owns: the measured tables PowerPoint's text is measured with -- the face packs
//! `data/faces-common.bin` (ooxml-common's `text.metrics.METRICS` and its OpenType kern classes)
//! and `data/faces-office.bin` (the faces PowerPoint has, measured from their files), each face
//! decoded when first asked for -- each face's
//! units per em, ascender, descender and line gap, advance widths upright and bold, and kern
//! class matrix -- and which table a family is measured with (`office_metrics_for`,
//! ooxml-common's `fontmap.metrics_for`).
//!
//! Must not: sum advances into a width (the text engine does, through its port), or read a
//! font file.

use crate::substitutes::{family_key, peeled, substitution_for};
use ooxml_base::Style;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Kern values by character pair.
pub type CharPairs = HashMap<(char, char), i32>;

/// One face's kern classes and cells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct KernClasses {
    left: HashMap<char, u32>,
    right: HashMap<char, u32>,
    cells: HashMap<(u32, u32), i32>,
    /// Pairs by character, for a table built from a face read at run time (ooxml-common's
    /// `KernPairs`) in place of the classes.
    pairs: HashMap<(char, char), i32>,
}

impl KernClasses {
    /// A table of pairs by character.
    pub(crate) fn of_pairs(pairs: HashMap<(char, char), i32>) -> KernClasses {
        KernClasses {
            pairs,
            ..KernClasses::default()
        }
    }

    fn adjustment(&self, left: char, right: char) -> i32 {
        if !self.pairs.is_empty() {
            return self.pairs.get(&(left, right)).copied().unwrap_or(0);
        }
        let (Some(l), Some(r)) = (self.left.get(&left), self.right.get(&right)) else {
            return 0;
        };
        self.cells.get(&(*l, *r)).copied().unwrap_or(0)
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
    /// The advance of a character with no entry.
    pub default_width: u32,
    /// The advance of an East Asian character.
    pub cjk_width: u32,
    /// Bold equivalents.
    pub bold_default_width: u32,
    /// Bold equivalents.
    pub bold_cjk_width: u32,
    /// Whether the face is a variable one.
    pub variable: bool,
    pub(crate) widths: HashMap<char, u32>,
    pub(crate) bold_widths: HashMap<char, u32>,
    pub(crate) kerning: Option<KernClasses>,
    pub(crate) bold_kerning: Option<KernClasses>,
    pub(crate) legacy_kerning: Option<KernClasses>,
    pub(crate) legacy_bold_kerning: Option<KernClasses>,
}

/// One of a face's kern tables (ooxml-common's `kerning.KERNING_TABLES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernTable {
    /// The OpenType `kern` feature (`GPOS`).
    Feature,
    /// The legacy `kern` table of the face the table stands for.
    Legacy,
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
    /// PowerPoint's (measured): a static face's legacy table, a variable face's feature.
    pub const POWERPOINT: KerningSource = KerningSource {
        static_face: KernTable::Legacy,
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

/// The rows of a table a style is read from: the upright or the bold ones. A table holds no
/// italic rows yet: an italic style is read from the rows of its weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    Upright,
    Bold,
}

impl Cut {
    fn of(style: Style) -> Cut {
        if style.bold {
            Cut::Bold
        } else {
            Cut::Upright
        }
    }
}

impl OfficeFace {
    /// The measured advance of `ch` in `style`, where the table has one.
    pub fn advance(&self, ch: char, style: Style) -> Option<u32> {
        self.widths(style).get(&ch).copied()
    }

    /// Every character's advance in `style`.
    pub fn widths(&self, style: Style) -> &HashMap<char, u32> {
        match Cut::of(style) {
            Cut::Bold => &self.bold_widths,
            Cut::Upright => &self.widths,
        }
    }

    /// The legacy `kern` pairs by character, upright and bold, of a table built from a face
    /// read at run time (`None`: it has no legacy pairs).
    pub fn legacy_pairs(&self) -> Option<(&CharPairs, Option<&CharPairs>)> {
        let upright = self.legacy_kerning.as_ref()?;
        Some((&upright.pairs, self.legacy_bold_kerning.as_ref().map(|b| &b.pairs)))
    }

    /// Whether the table has bold advances.
    pub fn has_bold_widths(&self) -> bool {
        !self.bold_widths.is_empty()
    }

    /// Whether the bold table says nothing the upright one does not (no bold cut).
    pub fn bold_is_indistinguishable(&self) -> bool {
        self.bold_widths == self.widths && self.bold_cjk_width == self.cjk_width
    }

    /// Whether the face kerns (its OpenType kern feature).
    pub fn kerns(&self) -> bool {
        self.kerning.is_some()
    }

    /// The OpenType kern adjustment between two characters, font units; the bold classes
    /// when `style` is bold and the face has them.
    pub fn kern(&self, left: char, right: char, style: Style) -> i32 {
        let table = match (&self.bold_kerning, &self.kerning) {
            (Some(b), _) if Cut::of(style) == Cut::Bold => Some(b),
            (_, upright) => upright.as_ref(),
        };
        table.map_or(0, |t| t.adjustment(left, right))
    }

    /// Whether `source` names a table this face has (`kern_table(source) is not None`).
    pub fn kerns_from(&self, source: KerningSource) -> bool {
        self.tables(source).0.is_some()
    }

    /// The adjustment between two characters from the table `source` names for this face,
    /// font units; its bold classes when `style` is bold and the table has them. 0 where it
    /// names none.
    pub fn kern_from(&self, source: KerningSource, left: char, right: char, style: Style) -> i32 {
        let (upright, bold_table) = self.tables(source);
        let table = match (bold_table, upright) {
            (Some(b), _) if Cut::of(style) == Cut::Bold => Some(b),
            (_, upright) => upright,
        };
        table.map_or(0, |t| t.adjustment(left, right))
    }

    fn tables(&self, source: KerningSource) -> (Option<&KernClasses>, Option<&KernClasses>) {
        let which = if self.variable {
            source.variable_face
        } else {
            source.static_face
        };
        match which {
            KernTable::Feature => (self.kerning.as_ref(), self.bold_kerning.as_ref()),
            KernTable::Legacy => (self.legacy_kerning.as_ref(), self.legacy_bold_kerning.as_ref()),
            KernTable::None => (None, None),
        }
    }
}

/// A packed face: its deflated rows, and the table they give once decoded.
struct Packed {
    blob: &'static [u8],
    face: OnceLock<Option<OfficeFace>>,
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
            "widths" => face.widths = advances(rest.first().copied().unwrap_or("")),
            "bold-widths" => face.bold_widths = advances(rest.first().copied().unwrap_or("")),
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
    face.default_width = u(4);
    face.cjk_width = u(5);
    face.bold_default_width = u(6);
    face.bold_cjk_width = u(7);
    face.variable = n(8) == 1;
}

fn code(hex: &str) -> Option<char> {
    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
}

fn advances(field: &str) -> HashMap<char, u32> {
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
    let (legacy, kind) = match kind.strip_prefix("legacy-") {
        Some(rest) => (true, rest),
        None => (false, kind),
    };
    let (bold, what) = match kind.strip_prefix("bold-") {
        Some(rest) => (true, rest),
        None => (false, kind),
    };
    let table = match (legacy, bold) {
        (false, false) => &mut face.kerning,
        (false, true) => &mut face.bold_kerning,
        (true, false) => &mut face.legacy_kerning,
        (true, true) => &mut face.legacy_bold_kerning,
    };
    let table = table.get_or_insert_with(KernClasses::default);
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
        .get_or_init(|| crate::pack::rows(packed.blob).and_then(|rows| parse(&rows).remove(name)))
        .as_ref()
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

    #[test]
    fn table_advances() {
        assert_eq!(table_advance("Calibri", false, false, ' '), Some((463, 2048)));
        assert_eq!(table_advance("ARIAL", true, false, '\u{b5}').map(|a| a.0), Some(1180));
        assert_eq!(table_advance("Calibri", false, true, ' '), None);
        assert_eq!(table_advance("Carlito", false, false, ' '), None);
    }
}
