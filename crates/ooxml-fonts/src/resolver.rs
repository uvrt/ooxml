//! Owns: the one answer to a face name in a deck ([`FaceResolver`], [`NamedFace`]): the table
//! its text is measured with, how a drawing asks for the same face (the `font-family` names,
//! each style's weight), whether the drawing has to place each glyph where the layout put it,
//! and whether the face is the one asked for or a stand-in. The layout, the drawing, the
//! checks and the facts about a deck's faces all ask here, so none can differ from another
//! (decision named-weights-drawn-2026-12-24).
//!
//! The order: the deck's embedded face; the font bundle's, a weight of its variable faces
//! included; the application's folders' ([`FolderTables`]); the table measured from Office;
//! the family's upright, for a weight nothing holds; Calibri, for a family nothing knows
//! (`powerpoint/observations/named-weights.json`).
//!
//! Must not: read a font file (the bundle's and the folders' readers do), or serve Word,
//! whose order is [`crate::WordFonts`]'.

use crate::bold::{has_bold, thickened};
use crate::css::{generic, quoted, typographic_family, weight_named};
use crate::folders::{has_own_table, style_slot, CutName, FolderTables};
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
    /// Calibri: the family is not known.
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
}

impl NamedFace {
    /// The table its text is measured with.
    #[must_use]
    pub fn table(&self) -> Option<&OfficeFace> {
        self.table.as_ref().map(|t| match t {
            Table::Held(t) => t.as_ref(),
            Table::Office(t) => *t,
        })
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
        (self.standing == Standing::Missing).then_some(STAND_IN)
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
    folders: Option<Arc<FolderTables>>,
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
            && match (&self.folders, &other.folders) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }
}

impl FaceResolver {
    /// The faces of a deck whose embedded families' tables are `embedded` (by family key),
    /// with the bundle's and the Office tables, and the application's `folders`.
    #[must_use]
    pub fn new(
        embedded: BTreeMap<String, Arc<OfficeFace>>,
        office: Arc<OfficeTables>,
        folders: Option<Arc<FolderTables>>,
    ) -> FaceResolver {
        FaceResolver {
            embedded,
            office,
            folders,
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
        };
        let held = self.embedded.get(&key).or_else(|| self.office.bundle_faces().get(&key));
        if let Some(table) = held {
            return own(Arc::clone(table), drawn_names(family));
        }
        // a face measured from Office keeps that table; a file of it draws it
        let measured = has_own_table(family);
        let file = (!measured)
            .then(|| self.office.files().weight(family))
            .flatten()
            .or_else(|| self.folders.as_ref()?.cuts(family));
        if let Some(file) = &file {
            let mut names = drawn_names(family);
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&file.family)) {
                names.insert(1, file.family.clone());
            }
            return NamedFace {
                table: self
                    .measured(family)
                    .filter(|_| measured)
                    .or(Some(Table::Held(Arc::clone(&file.table)))),
                cuts: file.cuts,
                ..own(Arc::clone(&file.table), names)
            };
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
                apart: apart(&table, row),
                standing: if exact { Standing::Substitute } else { Standing::Drawn },
                table: Some(table),
                names,
            };
        }
        if let Some(table) = self.upright(family) {
            return NamedFace {
                apart: apart(&table, row),
                table: Some(table),
                names,
                cuts: PLAIN,
                standing: Standing::Upright,
            };
        }
        let calibri = self.embedded.get(&family_key(STAND_IN)).cloned().map(Table::Held);
        let mut names = names;
        names.extend(drawn_names(STAND_IN));
        NamedFace {
            table: calibri.or_else(|| self.measured(STAND_IN)),
            names,
            cuts: PLAIN,
            apart: false,
            standing: Standing::Missing,
        }
    }

    /// The table measured from Office for the face `family` names: that cut's, else its row's.
    /// The tables of the bundle's faces whose files are Thin unvaried hold the Thin's widths
    /// as the regular's: those are read from the file at the weight drawn.
    fn measured(&self, family: &str) -> Option<Table> {
        let table = office::office_cut(family).or_else(|| office::office_metrics_for(family))?;
        let file = self.office.files().unlike_default(&table.name);
        Some(file.map_or(Table::Office(table), |f| Table::Held(Arc::clone(&f.table))))
    }

    /// The table of `family`'s upright, its weight peeled off: its row's, the very face's, or
    /// a folder's.
    fn upright(&self, family: &str) -> Option<Table> {
        let row = substitution_for(family).map(|r| family_key(&r.metrics));
        row.and_then(|key| self.office.bundle_faces().get(&key).cloned())
            .map(Table::Held)
            .or_else(|| office::office_metrics_for(family).map(Table::Office))
            .or_else(|| office::office_own_face(family).map(Table::Office))
            .or_else(|| {
                peeled(family, |key| self.folders.as_ref()?.cuts(key)).map(|f| Table::Held(Arc::clone(&f.table)))
            })
    }

    /// How a drawing asks for the held cuts nearest to the weight `family` names: the first of
    /// `names` a file is held of, at the weight it has nearest; by the style alone for a name
    /// that names no weight. Bold in a face with no bold is that same cut, thickened where
    /// PowerPoint thickens the face named.
    fn nearest_cuts(&self, family: &str, names: &[String], table: &Table) -> [CutName; 4] {
        let table = match table {
            Table::Held(t) => t.as_ref(),
            Table::Office(t) => *t,
        };
        let own_bold = has_bold(family, table);
        let Some(wanted) = weight_named(family) else {
            return by_style(family, own_bold);
        };
        let held = |name: &String| {
            let mut weights = self.office.files().weights(name);
            weights.extend(self.folders.iter().flat_map(|f| f.weights(name)));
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
