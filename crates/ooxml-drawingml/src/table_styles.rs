//! Owns: a table style's model ([`TableStyle`]: its background and its conditional regions,
//! each region's fill, text and edges), a deck's list of them ([`TableStyles`]), and
//! PowerPoint's built-in styles: their names ([`BUILTIN`], [`builtin_name`]) and what each
//! draws ([`builtin`], from `data/table-styles.tsv`), in the same model a deck's own style is read into
//! ([`crate::read::table_style`]), so a resolver cannot tell the two apart; and how PowerPoint
//! draws a table without a style ([`plain`]), as one more.
//!
//! **Why the catalogue exists.** PowerPoint writes no definition of a built-in style into a
//! deck, not even for the style a table in it uses (`names`' measurement), so a table naming
//! one would draw as a bare grid without it.
//!
//! **Where it comes from.** Our own PowerPoint measurements, not transcribed from any
//! specification or third-party source. `data/table-styles.tsv` was written once
//! (2026-12-04) from frozen pptx2svg 0.3.10's catalogue (ooxml-common's
//! `drawingml/table_styles.py` at reference 2441c66d), whose numbers
//! `tools/derive_table_styles.py` measured from PowerPoint 16.x: one slide per candidate GUID
//! with three tables exposing every region, exported over a white and a black background so
//! a colour's alpha is solved for, the fills, line colours and widths, text colours and bold
//! read back from the render and named by matching against 546 swatches of known OOXML
//! expressions. A GUID PowerPoint does not know renders like "No Style, Table Grid", which is
//! how wrong candidates were dropped. The borders that sweep did not read -- every "Light
//! Style 2" style's 1 pt lines round the table, along each odd banded row and down each odd
//! banded column -- were measured apart in PowerPoint 16 (production feedback round 3) and
//! are in the file. "No Style" and "Light Style" are in the master's text and background colours
//! (`tx1`, `bg1`), the others in the theme's `dk1` and `lt1`: PowerPoint for Windows,
//! `observations/windows/table-builtins.json`. "Themed Style 1" and "Themed Style 2" draw on the theme's format scheme,
//! so the file keeps them as `a:tblStyle` definitions written from their own measurement
//! (`crates/ooxml-drawingml/tools/derive_themed_table_styles.py`: five themes built to tell the indices and `phClr`
//! apart), read like a deck's style. With 0.3.10 gone the file is the source of truth: a
//! re-measurement edits it, and only it; the tests pin one style of each family to its
//! measured values.
//!
//! Must not: resolve a colour or a reference, or choose which style a table uses (the
//! format's resolver).

mod catalogue;
mod names;

pub use names::{builtin_name, BUILTIN};

use crate::source::{EffectList, Fill, Outline, StyleRef};
use ooxml_colour::SourceColour;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// A table style's conditional region (`CT_TableStyle`'s children), lowest precedence first:
/// the order they are laid over one another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Region {
    /// `a:wholeTbl`.
    WholeTable,
    /// `a:band2V`.
    Band2V,
    /// `a:band1V`.
    Band1V,
    /// `a:band2H`.
    Band2H,
    /// `a:band1H`.
    Band1H,
    /// `a:lastCol`.
    LastCol,
    /// `a:firstCol`.
    FirstCol,
    /// `a:lastRow`.
    LastRow,
    /// `a:firstRow`.
    FirstRow,
    /// `a:swCell`.
    SwCell,
    /// `a:seCell`.
    SeCell,
    /// `a:nwCell`.
    NwCell,
    /// `a:neCell`.
    NeCell,
}

impl Region {
    /// How many there are.
    pub const COUNT: usize = 13;

    /// Every region, lowest precedence first.
    pub const ALL: [Region; Region::COUNT] = [
        Region::WholeTable,
        Region::Band2V,
        Region::Band1V,
        Region::Band2H,
        Region::Band1H,
        Region::LastCol,
        Region::FirstCol,
        Region::LastRow,
        Region::FirstRow,
        Region::SwCell,
        Region::SeCell,
        Region::NwCell,
        Region::NeCell,
    ];

    /// Its precedence: its place in [`Region::ALL`].
    #[must_use]
    pub fn rank(self) -> usize {
        self as usize
    }

    /// Its element's local name (`wholeTbl`).
    #[must_use]
    pub fn local(self) -> &'static str {
        match self {
            Region::WholeTable => "wholeTbl",
            Region::Band2V => "band2V",
            Region::Band1V => "band1V",
            Region::Band2H => "band2H",
            Region::Band1H => "band1H",
            Region::LastCol => "lastCol",
            Region::FirstCol => "firstCol",
            Region::LastRow => "lastRow",
            Region::FirstRow => "firstRow",
            Region::SwCell => "swCell",
            Region::SeCell => "seCell",
            Region::NwCell => "nwCell",
            Region::NeCell => "neCell",
        }
    }

    /// The region whose element is named `local`.
    #[must_use]
    pub fn from_local(local: &str) -> Option<Region> {
        Region::ALL.into_iter().find(|r| r.local() == local)
    }
}

/// One edge of a region: a line of its own, or a theme line style by index (`a:lnRef`).
#[derive(Debug, Clone, PartialEq)]
pub enum Border {
    /// `a:ln`.
    Line(Box<Outline>),
    /// `a:lnRef`.
    Reference(StyleRef),
}

/// A region's edges: its four sides are its own boundary, the inside lines those within it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Borders {
    /// `a:left`.
    pub left: Option<Border>,
    /// `a:right`.
    pub right: Option<Border>,
    /// `a:top`.
    pub top: Option<Border>,
    /// `a:bottom`.
    pub bottom: Option<Border>,
    /// `a:insideH`.
    pub inside_h: Option<Border>,
    /// `a:insideV`.
    pub inside_v: Option<Border>,
}

/// `a:tcTxStyle`: what a region does to its cells' runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegionText {
    /// `b` (`def` none).
    pub bold: Option<bool>,
    /// `i` (`def` none).
    pub italic: Option<bool>,
    /// The Latin face, or the theme's (`+mj-lt`, `+mn-lt`) its `a:fontRef` names.
    pub latin: Option<String>,
    /// The East Asian face.
    pub east_asian: Option<String>,
    /// The complex-script face.
    pub complex_script: Option<String>,
    /// The colour.
    pub colour: Option<SourceColour>,
}

/// One region of a table style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegionStyle {
    /// `a:tcStyle/a:fill`.
    pub fill: Option<Fill>,
    /// `a:tcStyle/a:fillRef`: a theme fill style.
    pub fill_ref: Option<StyleRef>,
    /// `a:tcTxStyle`.
    pub text: Option<RegionText>,
    /// `a:tcStyle/a:tcBdr`.
    pub borders: Borders,
}

/// `a:tblBg`: what a style draws under the whole table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableBackground {
    /// `a:fill`.
    pub fill: Option<Fill>,
    /// `a:fillRef`.
    pub fill_ref: Option<StyleRef>,
    /// `a:effect/a:effectLst`.
    pub effects: Option<EffectList>,
    /// `a:effectRef`.
    pub effect_ref: Option<StyleRef>,
}

/// A table style.
#[derive(Debug, Clone, PartialEq)]
pub struct TableStyle {
    /// `styleId`, as written.
    pub id: String,
    /// `styleName`.
    pub name: Option<String>,
    /// `a:tblBg`.
    pub background: Option<TableBackground>,
    /// Each region, by [`Region::rank`].
    pub regions: [Option<RegionStyle>; Region::COUNT],
}

impl TableStyle {
    /// Region `region`, where the style states it.
    #[must_use]
    pub fn region(&self, region: Region) -> Option<&RegionStyle> {
        self.regions.get(region.rank()).and_then(Option::as_ref)
    }
}

/// A deck's `a:tblStyleLst`, without its `def`: that is a new table's style, not the one of a
/// table that names none ([`plain`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableStyles {
    /// The deck's own styles, in order.
    pub styles: Vec<Arc<TableStyle>>,
}

impl TableStyles {
    /// The deck's own style `id` (any case, as PowerPoint takes it: `table-plain.json`; the last
    /// of that id, as 0.3.10 keeps them).
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Arc<TableStyle>> {
        self.styles.iter().rev().find(|s| s.id.eq_ignore_ascii_case(id))
    }
}

/// The line PowerPoint draws on an edge that nothing states, of a deck's own style or of a table
/// without one: 1 pt, black whatever the theme's colours are.
#[must_use]
pub fn unstated_edge() -> Border {
    Border::Line(Box::new(Outline {
        width: Some(12_700.0),
        fill: Some(Fill::Solid(SourceColour::Srgb {
            hex: "000000".into(),
            transforms: Vec::new(),
            linear: None,
        })),
        ..Outline::default()
    }))
}

/// A table without a style, or with one nobody has, as PowerPoint for Windows draws it
/// (`table-plain.json`): [`unstated_edge`] on every edge, no fill, text in the theme's body face
/// and text colour, and no region for a flag to show. Not "No Style, Table Grid", whose lines are
/// in the text colour.
#[must_use]
pub fn plain() -> Arc<TableStyle> {
    static PLAIN: OnceLock<Arc<TableStyle>> = OnceLock::new();
    let style = || {
        let edge = || Some(unstated_edge());
        let whole = RegionStyle {
            text: Some(RegionText {
                latin: Some("+mn-lt".to_owned()),
                colour: Some(catalogue::scheme_colour("tx1")),
                ..RegionText::default()
            }),
            borders: Borders {
                left: edge(),
                right: edge(),
                top: edge(),
                bottom: edge(),
                inside_h: edge(),
                inside_v: edge(),
            },
            ..RegionStyle::default()
        };
        let mut regions: [Option<RegionStyle>; Region::COUNT] = Default::default();
        if let Some(slot) = regions.get_mut(Region::WholeTable.rank()) {
            *slot = Some(whole);
        }
        Arc::new(TableStyle {
            id: String::new(),
            name: None,
            background: None,
            regions,
        })
    };
    Arc::clone(PLAIN.get_or_init(style))
}

/// The built-in style `guid` names (any case), as PowerPoint draws it; `None` for a GUID that
/// is not one. The file is indexed once; a style is read the first time it is asked for
/// and kept (not every style at the first table: they hold about 1.4 MB together).
#[must_use]
pub fn builtin(guid: &str) -> Option<Arc<TableStyle>> {
    /// The index and each GUID's style once read.
    type Kept = (catalogue::Index, HashMap<String, OnceLock<Option<Arc<TableStyle>>>>);
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let (index, styles) = KEPT.get_or_init(|| {
        let index = catalogue::Index::read();
        let styles = index.guids().map(|g| (g.to_owned(), OnceLock::new())).collect();
        (index, styles)
    });
    let guid = guid.to_uppercase();
    styles
        .get(&guid)?
        .get_or_init(|| index.style(&guid, builtin_name).map(Arc::new))
        .clone()
}

#[cfg(test)]
mod tests;
