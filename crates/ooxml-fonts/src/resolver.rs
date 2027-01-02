//! Owns: the one answer to a face name in a deck ([`FaceResolver`], [`NamedFace`]): the table
//! its text is measured with, how a drawing asks for the same face (the `font-family` names,
//! each style's weight), whether the drawing has to place each glyph where the layout put it,
//! and whether the face is the one asked for or a stand-in. The layout, the drawing, the
//! checks and the facts about a deck's faces all ask here, so none can differ from another
//! (decision named-weights-drawn-2026-12-24).
//!
//! The order: the deck's embedded face; the application's folders' (decision
//! application-fonts-first-2026-12-29: before the bundle's and before the Office tables, by face,
//! as [`OfficeTables`] holds them); the font bundle's, a weight of its variable faces included;
//! the table measured from Office; the family's upright, for a weight nothing holds; Calibri, for
//! a family nothing knows (`powerpoint/observations/named-weights.json`), or Arial for the one
//! PowerPoint for Windows draws in it ([`stand_in_for`]).
//!
//! Must not: read a font file (the bundle's and the folders' readers do), or serve Word,
//! whose order is [`crate::WordFonts`]'.

use crate::bold::{has_bold, thickened};
use crate::css::{generic, quoted, typographic_family, weight_named};
use crate::folders::{has_own_table, style_slot, CutName, FileCuts};
use crate::measured::recorded_symbol_metrics;
use crate::office::{self, OfficeFace};
use crate::substitutes::{family_key, peeled, substitution_for, OfficeSubstitution};
use crate::symbols::symbol_face;
use crate::tables::OfficeTables;
use ooxml_base::Style;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, PoisonError, RwLock};

/// The family PowerPoint draws a face it does not know in.
const STAND_IN: &str = "Calibri";
/// The families PowerPoint for Windows, which has none of them, draws in Arial instead, all four
/// cuts (`powerpoint/observations/windows/cuts.json`, decision text-reach-cuts-2027-01-01), by key.
/// Here and not in the substitution table, which Word and Excel read too: they are not measured.
const IN_ARIAL: [&str; 1] = ["helvetica neue"];

/// The family that stands in for `family`, which nothing knows.
fn stand_in_for(family: &str) -> &'static str {
    if IN_ARIAL.contains(&family_key(family).as_str()) {
        "Arial"
    } else {
        STAND_IN
    }
}

/// A cut asked for by its style alone.
const PLAIN: [CutName; 4] = {
    const fn cut(weight: u16, italic: bool) -> CutName {
        CutName {
            weight,
            stretch: "normal",
            italic,
            slanted: false,
            thickened: false,
        }
    }
    [cut(400, false), cut(400, true), cut(700, false), cut(700, true)]
};

/// [`PLAIN`] of a family that has a bold (`own_bold`), or none: then its regular, thickened
/// where bold text in it is.
fn by_style(family: &str, own_bold: bool) -> [CutName; 4] {
    if own_bold || !thickened(family, None) {
        return PLAIN;
    }
    let [regular, italic, ..] = PLAIN;
    [regular, italic, thick(regular), thick(italic)]
}

fn thick(cut: CutName) -> CutName {
    CutName { thickened: true, ..cut }
}

/// A measure table, held or compiled in.
#[derive(Debug, Clone)]
enum Table {
    Held(Arc<OfficeFace>),
    Office(&'static OfficeFace),
}

impl Table {
    /// As a slide's text is set by it.
    fn face(&self) -> &OfficeFace {
        match self {
            Table::Held(t) => t.on_slides(),
            Table::Office(t) => t,
        }
    }
}

/// What a name gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The face it names: the deck's, the bundle's or a folder's.
    Own,
    /// The substitute the Office table names for the family.
    Substitute,
    /// Another cut or face, drawn at the widths of the face named, which are known.
    Drawn,
    /// The family's upright, its widths and its shapes: the weight named is held nowhere.
    Upright,
    /// Calibri, or for a few Arial ([`NamedFace::stand_in`]): the family is not known.
    Missing,
}

/// A face name's answer.
#[derive(Debug)]
pub struct NamedFace {
    table: Option<Table>,
    /// The `font-family` names, the one asked for first, without the generic family.
    pub names: Vec<String>,
    cuts: [CutName; 4],
    /// Whether the face drawn has other advances than the ones laid out, so that each glyph
    /// is placed.
    pub apart: bool,
    /// What the name gets.
    pub standing: Standing,
    /// Whether some face of it is the application's: the characters it has are its file's, not
    /// the ones known of the family.
    pub supplied: bool,
}

impl NamedFace {
    /// The table its text is measured with.
    #[must_use]
    pub fn table(&self) -> Option<&OfficeFace> {
        self.table.as_ref().map(Table::face)
    }

    /// Whether the file its table was read from has `ch` (every character a file maps is in its
    /// table); `None` where the file is not the face's own (a stand-in's), for a table measured
    /// from Office, and for a symbol face, whose table is by its codes.
    #[must_use]
    pub fn file_has(&self, ch: char) -> Option<bool> {
        match self.table.as_ref()? {
            Table::Held(t) if self.standing == Standing::Own && symbol_face(&t.name).is_none() => {
                Some(t.advance(ch, Style::REGULAR).is_some())
            }
            _ => None,
        }
    }

    /// How a drawing asks for a style of it.
    #[must_use]
    pub fn cut(&self, bold: bool, italic: bool) -> CutName {
        self.cuts.get(style_slot(bold, italic)).copied().unwrap_or(PLAIN[0])
    }

    /// The face its text is drawn in where nothing is known of the family (`None`: a face or a
    /// cut of its own, or its substitute): the characters it has are that face's.
    #[must_use]
    pub fn stand_in(&self) -> Option<&'static str> {
        let asked = self.names.first().filter(|_| self.standing == Standing::Missing)?;
        Some(stand_in_for(asked))
    }

    /// Whether its text is laid out with the widths of the face named, or its substitute's.
    #[must_use]
    pub fn known(&self) -> bool {
        !matches!(self.standing, Standing::Upright | Standing::Missing)
    }
}

/// A deck's face names answered, each once.
pub struct FaceResolver {
    embedded: BTreeMap<String, Arc<OfficeFace>>,
    office: Arc<OfficeTables>,
    found: RwLock<HashMap<String, Arc<NamedFace>>>,
}

impl std::fmt::Debug for FaceResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FaceResolver").finish_non_exhaustive()
    }
}

/// Two answer alike where they are made from the same faces: tables are compared by identity,
/// which a session keeps from one version of a deck to the next.
impl PartialEq for FaceResolver {
    fn eq(&self, other: &FaceResolver) -> bool {
        self.office == other.office
            && self.embedded.len() == other.embedded.len()
            && self
                .embedded
                .iter()
                .all(|(name, table)| other.embedded.get(name).is_some_and(|t| Arc::ptr_eq(table, t)))
    }
}

impl FaceResolver {
    /// The faces of a deck whose embedded families' tables are `embedded` (by family key),
    /// with the application's, the bundle's and the Office tables (`office`).
    #[must_use]
    pub fn new(embedded: BTreeMap<String, Arc<OfficeFace>>, office: Arc<OfficeTables>) -> FaceResolver {
        FaceResolver {
            embedded,
            office,
            found: RwLock::default(),
        }
    }

    /// Whether the deck embeds `family`.
    #[must_use]
    pub fn embeds(&self, family: &str) -> bool {
        self.embedded.contains_key(&family_key(family))
    }

    /// The answer for `family`.
    #[must_use]
    pub fn face(&self, family: &str) -> Arc<NamedFace> {
        if let Some(found) = self.found.read().unwrap_or_else(PoisonError::into_inner).get(family) {
            return Arc::clone(found);
        }
        let face = Arc::new(self.resolve(family));
        let mut found = self.found.write().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(found.entry(family.to_owned()).or_insert(face))
    }

    /// The `font-family` stack of `chain`, the names a text falls back through (empty names
    /// and theme pointers left out): each with its own names, a stand-in for the first alone;
    /// `None` where no name is left.
    #[must_use]
    pub fn stack(&self, chain: &[&str]) -> Option<String> {
        let mut names: Vec<String> = Vec::new();
        for name in chain.iter().filter(|n| !n.is_empty() && !n.starts_with('+')) {
            let face = self.face(name);
            let own = match face.standing {
                Standing::Missing if !names.is_empty() => 1,
                _ => face.names.len(),
            };
            for name in face.names.iter().take(own) {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        let last = generic(names.first()?);
        Some(quoted(&names, last))
    }

    fn resolve(&self, family: &str) -> NamedFace {
        let key = family_key(family);
        let own = |table: Arc<OfficeFace>, names| NamedFace {
            cuts: by_style(family, table.has_bold_widths()),
            table: Some(Table::Held(table)),
            names,
            apart: false,
            standing: Standing::Own,
            supplied: false,
        };
        if let Some(table) = self.embedded.get(&key) {
            return own(Arc::clone(table), drawn_names(family));
        }
        let from_file = |file: &FileCuts, supplied| {
            let mut names = drawn_names(family);
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&file.family)) {
                names.insert(1, file.family.clone());
            }
            NamedFace {
                cuts: file.cuts,
                supplied,
                ..own(Arc::clone(&file.table), names)
            }
        };
        if let Some(file) = self.office.supplied(family) {
            return from_file(file, true);
        }
        if let Some(table) = self.office.bundle_faces().get(&key) {
            return own(Arc::clone(table), drawn_names(family));
        }
        // a face measured from Office keeps that table
        let weight = (!has_own_table(family)).then(|| self.office.files().weight(family));
        if let Some(file) = weight.flatten() {
            return from_file(&file, false);
        }
        let row = substitution_for(family);
        let exact = row.is_some_and(|r| family_key(&r.office) == key);
        if let Some(table) = recorded_symbol_metrics(&key) {
            let standing = Standing::Substitute;
            return NamedFace {
                standing,
                ..own(Arc::new(table), drawn_names(family))
            };
        }
        let names = drawn_names(family);
        if let Some(table) = self
            .measured(family)
            .filter(|_| exact || office::office_cut(family).is_some())
        {
            return NamedFace {
                cuts: self.nearest_cuts(family, &names, &table),
                apart: apart(&table, row) || self.drawn_wider(&table, &names),
                standing: if exact { Standing::Substitute } else { Standing::Drawn },
                table: Some(table),
                names,
                supplied: false,
            };
        }
        if let Some(table) = self.upright(family) {
            return NamedFace {
                apart: apart(&table, row) || self.drawn_wider(&table, &names),
                table: Some(table),
                names,
                cuts: PLAIN,
                standing: Standing::Upright,
                supplied: false,
            };
        }
        self.stood_in(family, names)
    }

    /// The face that stands in for `family`, which nothing knows, after the `names` it has itself.
    fn stood_in(&self, family: &str, mut names: Vec<String>) -> NamedFace {
        let stand_in = stand_in_for(family);
        let embedded = self.embedded.get(&family_key(stand_in)).cloned().map(Table::Held);
        let supplied = self.office.supplied(stand_in).filter(|_| embedded.is_none());
        let file = supplied.map(|file| Table::Held(Arc::clone(&file.table)));
        let table = embedded.or(file).or_else(|| self.measured(stand_in));
        names.extend(drawn_names(stand_in));
        NamedFace {
            apart: supplied.is_none() && table.as_ref().is_some_and(|t| self.drawn_wider(t, &names)),
            table,
            names,
            cuts: supplied.map_or(PLAIN, |file| file.cuts),
            standing: Standing::Missing,
            supplied: false,
        }
    }

    /// Whether the first of `names` the application supplies has other advances than `table`,
    /// which the text is laid out with: a stand-in of its own version (its Carlito, for Calibri).
    fn drawn_wider(&self, table: &Table, names: &[String]) -> bool {
        let drawn = names.iter().find_map(|name| self.office.supplied(name));
        drawn.is_some_and(|file| {
            let (a, b) = (table.face(), file.table.as_ref());
            let styles = [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC];
            styles.into_iter().any(|style| {
                (' '..='~').any(|ch| match (a.advance(ch, style), b.advance(ch, style)) {
                    (Some(x), Some(y)) => {
                        u64::from(x) * u64::from(b.units_per_em) != u64::from(y) * u64::from(a.units_per_em)
                    }
                    _ => false,
                })
            })
        })
    }

    /// The table measured from Office for the face `family` names: that cut's, else its row's.
    /// The tables of the bundle's faces whose files are Thin unvaried hold the Thin's widths
    /// as the regular's: those are read from the file at the weight drawn.
    fn measured(&self, family: &str) -> Option<Table> {
        let table = office::office_cut(family).or_else(|| office::office_metrics_for(family))?;
        let file = self.office.files().unlike_default(&table.name);
        Some(file.map_or(Table::Office(table), |f| Table::Held(Arc::clone(&f.table))))
    }

    /// The table of `family`'s upright, its weight peeled off: the application's, its row's, or
    /// the very face's.
    fn upright(&self, family: &str) -> Option<Table> {
        let row = substitution_for(family).map(|r| family_key(&r.metrics));
        peeled(family, |key| self.office.supplied(key))
            .map(|file| Table::Held(Arc::clone(&file.table)))
            .or_else(|| {
                let own = self.office.bundle_faces().get(&row?)?;
                Some(Table::Held(Arc::clone(own)))
            })
            .or_else(|| office::office_metrics_for(family).map(Table::Office))
            .or_else(|| office::office_own_face(family).map(Table::Office))
    }

    /// How a drawing asks for the held cuts nearest to the weight `family` names: the first of
    /// `names` a file is held of, at the weight it has nearest; by the style alone for a name
    /// that names no weight. Bold in a face with no bold is that same cut, thickened where
    /// PowerPoint thickens the face named.
    fn nearest_cuts(&self, family: &str, names: &[String], table: &Table) -> [CutName; 4] {
        let own_bold = has_bold(family, table.face());
        let Some(wanted) = weight_named(family) else {
            return by_style(family, own_bold);
        };
        let held = |name: &String| {
            let weights = self.office.weights(name);
            (!weights.is_empty()).then_some(weights)
        };
        let Some(weights) = names.iter().find_map(held) else {
            return by_style(family, own_bold);
        };
        let nearest = |wanted: u16| {
            let at = weights.iter().map(|(least, most)| wanted.clamp(*least, *most));
            at.min_by_key(|w| w.abs_diff(wanted)).unwrap_or(400)
        };
        let bold = if own_bold { 700.max(wanted) } else { wanted };
        let mut cuts = PLAIN;
        for (cut, wanted) in cuts.iter_mut().zip([wanted, wanted, bold, bold]) {
            cut.weight = nearest(wanted);
        }
        if !own_bold && thickened(family, None) {
            let [regular, italic, bold, bold_italic] = cuts;
            cuts = [regular, italic, thick(bold), thick(bold_italic)];
        }
        cuts
    }
}

/// The names a drawing asks for `family` by: its own, the family a rasteriser files a weight
/// of it under, its substitute.
fn drawn_names(family: &str) -> Vec<String> {
    let row = substitution_for(family).map(|r| r.substitute.as_str());
    let mut out = vec![family.to_owned()];
    for name in [typographic_family(family), row].into_iter().flatten() {
        if !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
    }
    out
}

/// Whether text measured with `table` is drawn in a face with other advances: the substitute
/// of a row whose table it is not, or is measured to other widths; any other where the family
/// has no row.
fn apart(table: &Table, row: Option<&OfficeSubstitution>) -> bool {
    let Table::Office(table) = table else {
        return false;
    };
    row.is_none_or(|row| {
        let own = family_key(&table.name) == family_key(&row.metrics);
        !own || !(row.same_metrics || family_key(&row.metrics) == family_key(&row.substitute))
    })
}
