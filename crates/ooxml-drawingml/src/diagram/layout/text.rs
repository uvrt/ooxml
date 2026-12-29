//! Owns: the text a `tx` layout node shows, as PowerPoint fits it while it lays a diagram
//! out: its paragraphs (one per paragraph of each presented point), each point's level below
//! the node's own point, the size and spacing the `tx` algorithm gives a level, and the
//! height the paragraphs need wrapped to a width.
//!
//! Measured from PowerPoint 16.106's saves of made-up diagrams (R3c-4b-2's experiments, the
//! `tx` heights of a one-node layout under a growing `h` rule):
//! - a line takes the line spacing (90 %) of the line box of the face that sets it (its
//!   `hhea` ascender, descender and line gap: Calibri and Aptos 1.2207, Arial 1.1499, Georgia
//!   1.1362, Times New Roman 1.1074 of the size; Arabic text in its complex-script face);
//! - the space after a paragraph is its percentage of that line box, and the last
//!   paragraph's is not counted;
//! - the text needs [`TEXT_EXTRA`] of its first paragraph's size more (decision
//!   `smartart-text-extra`: Aptos fits 0.00575–0.0085 of the size, rectangles and rounded
//!   rectangles alike; Calibri, Arial, Georgia and Times New Roman are consistent with it);
//! - the node's own level gets the space after 35 % and no bullet; a level at or past
//!   `stBulletLvl` gets a bullet, the space after `lnSpAfChP` (15 % where unstated) and the
//!   secondary size (`secFontSz`, else 78 % of the primary size, rounded).
//!
//! Must not: choose a node's size or position ([`super::geometry`]), or draw.

use crate::read::text::paragraph_text;
use crate::units::PX_PER_PT;
use ooxml_text::script::HangingMarks;
use ooxml_text::{wrap, Advances, DrawRun, DrawingMeasure, Faces, Setting, Style};
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;

/// What a text needs beyond its lines and spacing, of its first paragraph's size (measured).
pub const TEXT_EXTRA: f64 = 0.007;
/// Line spacing the `tx` algorithm gives every paragraph.
const LINE_SPACING: f64 = 0.9;
/// The space after a paragraph of the node's own level.
const SPACE_AFTER_OWN: f64 = 0.35;
/// The space after a bulleted paragraph where `lnSpAfChP` is not stated.
const SPACE_AFTER_CHILD: f64 = 0.15;
/// The secondary size where `secFontSz` is not stated, of the primary size.
const SECONDARY_SIZE: f64 = 0.78;
/// A bulleted paragraph's indent (`marL`), points: this of its size, plus [`BULLET_INDENT_PT`]
/// (13.5 pt at 16 pt, 22.5 pt at 28 pt).
const BULLET_INDENT: f64 = 0.75;
/// See [`BULLET_INDENT`].
const BULLET_INDENT_PT: f64 = 1.5;
/// The size of text not sized by hand in a node that also shows text sized by hand (`custT`),
/// points, whatever the layout's size (65 or 51 there): probe `smartart_sized_probe.py`'s
/// `bullet-mixed`, `bullet-late` and `bullet-empty` (a point not marked `custT`) and
/// `inset-unsized-first` and `inset-runs` (a `custT` run without `sz`), decision
/// `custT-sized-fields-2026-12-08`; and a `custT` point whose runs state no size, in 25 and
/// 60 mm boxes alike (`unsized-25`, `unsized-60`; decision `custT-unsized-run-2026-12-08`).
/// A `custT` run without `sz` beside runs that state one is drawn at 18 pt, whatever the
/// deck's text styles say (the slides' diagram text chain).
pub const UNFITTED_SIZE: f64 = 36.0;

/// One paragraph of a `tx` node.
#[derive(Debug, Clone, PartialEq)]
pub struct TextParagraph {
    /// Its text (`\n`: a line break).
    pub text: String,
    /// Its level below the node's own point (0: the point itself).
    pub level: usize,
    /// The faces its first run states (`a:latin`, `a:ea`, `a:cs`; theme references left out).
    pub faces: [Option<String>; 3],
    /// Its first run's style (`b`, `i`).
    pub style: Style,
    /// The size it is set in by hand, points: its first run's `sz` where its point is marked
    /// `custT`, [`UNFITTED_SIZE`] where none of that point's runs states one (`None`: the `tx`
    /// algorithm's size, fitted).
    pub size: Option<f64>,
    /// Whether its point is marked `custT` (its text sized by hand).
    pub by_hand: bool,
    /// The largest size its runs are written with where its point is marked `custT`, points:
    /// the largest they state, [`UNFITTED_SIZE`] where none of the point's runs states one
    /// (`None`: this paragraph's state none, or it is not sized by hand).
    pub largest: Option<f64>,
}

/// A run property's face, where it names one (not a theme font, `+mn-lt`).
fn stated_face(properties: Option<&Element>, name: &str) -> Option<String> {
    child(properties?, name)
        .and_then(|e| attr(e, "typeface"))
        .filter(|t| !t.is_empty() && !t.starts_with('+'))
        .map(str::to_owned)
}

/// Whether a run's properties turn the boolean attribute `name` (`b`, `i`) on.
fn on(properties: Option<&Element>, name: &str) -> bool {
    properties
        .and_then(|r| attr(r, name))
        .is_some_and(|v| v == "1" || v == "true")
}

/// The paragraphs of the points a `tx` node presents, each point at `level` below the node's
/// own: the paragraphs of its `dgm:t`, empty ones left out, a point without text keeping one
/// empty line where the node has text (its line adds height: probe `bullet-empty`). A point
/// marked `custT` (its text sized by hand) keeps its runs' size, which no font rule lowers;
/// elsewhere a run's `sz` gives way to the fitted size (probe P1, `wrap-stated-*` and
/// `wrap-custom-14`; pptarena-009's lProcess2, decision `diagram-calibri-wrap-2026-12-06`);
/// beside text sized by hand, text that is not is set at [`UNFITTED_SIZE`].
#[must_use]
pub fn paragraphs<'e>(points: impl IntoIterator<Item = (&'e Element, usize)>) -> Vec<TextParagraph> {
    let mut out = Vec::new();
    for (point, level) in points {
        let Some(body) = child(point, "t") else { continue };
        let by_hand = child(point, "prSet")
            .and_then(|s| attr(s, "custT"))
            .is_some_and(|v| v == "1" || v == "true");
        // a point marked `custT` whose runs state no size is set at [`UNFITTED_SIZE`], which
        // PowerPoint writes into its runs (probe `unsized-25`, decision
        // `custT-unsized-run-2026-12-08`)
        let no_size = by_hand && !states_size(body);
        let before = out.len();
        for p in elements(body).filter(|e| local(e) == "p") {
            let text = paragraph_text(p);
            if text.trim().is_empty() {
                continue;
            }
            let properties = elements(p).find(|r| local(r) == "r").and_then(|r| child(r, "rPr"));
            out.push(TextParagraph {
                text,
                level,
                faces: ["latin", "ea", "cs"].map(|n| stated_face(properties, n)),
                style: Style::new(on(properties, "b"), on(properties, "i")),
                by_hand,
                size: properties
                    .filter(|_| by_hand)
                    .and_then(|r| attr(r, "sz"))
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|v| v / 100.0)
                    .or(no_size.then_some(UNFITTED_SIZE)),
                largest: elements(p)
                    .filter(|r| by_hand && local(r) == "r")
                    .filter_map(|r| attr(child(r, "rPr")?, "sz")?.parse::<f64>().ok())
                    .map(|v| v / 100.0)
                    .reduce(f64::max)
                    .or(no_size.then_some(UNFITTED_SIZE)),
            });
        }
        if out.len() == before {
            out.push(TextParagraph {
                text: String::new(),
                level,
                faces: [None, None, None],
                style: Style::REGULAR,
                size: None,
                by_hand,
                largest: None,
            });
        }
    }
    if out.iter().all(|p| p.text.trim().is_empty()) {
        return Vec::new();
    }
    if out.iter().any(|p| p.by_hand) {
        for p in out.iter_mut().filter(|p| p.size.is_none()) {
            p.size = Some(UNFITTED_SIZE);
        }
    }
    out
}

/// Whether a point's text `body` has a run that states its size (`sz`).
#[must_use]
pub fn states_size(body: &Element) -> bool {
    elements(body)
        .filter(|p| local(p) == "p")
        .flat_map(elements)
        .filter(|r| matches!(local(r), "r" | "fld"))
        .any(|r| child(r, "rPr").and_then(|p| attr(p, "sz")).is_some())
}

/// How a `tx` node's paragraphs are set: its parameters and font sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The primary size, points.
    pub primary: f64,
    /// `secFontSz`, points, where stated.
    pub secondary: Option<f64>,
    /// `stBulletLvl`: the first level bulleted (`None`: none).
    pub bullet_level: Option<usize>,
    /// `lnSpAfChP`, percent, where stated.
    pub space_after_child: Option<f64>,
}

impl TextStyle {
    /// The size `paragraph` is set in, points: its own where it is sized by hand.
    #[must_use]
    pub fn size_of(&self, paragraph: &TextParagraph) -> f64 {
        paragraph.size.unwrap_or_else(|| self.size(paragraph.level))
    }

    /// The size of a paragraph at `level`, points.
    #[must_use]
    pub fn size(&self, level: usize) -> f64 {
        if self.bulleted(level) || level > 0 {
            self.secondary
                .unwrap_or_else(|| (self.primary * SECONDARY_SIZE).round())
        } else {
            self.primary
        }
    }

    fn bulleted(&self, level: usize) -> bool {
        self.bullet_level.is_some_and(|b| level >= b)
    }

    fn space_after(&self, level: usize) -> f64 {
        if self.bulleted(level) {
            self.space_after_child.map_or(SPACE_AFTER_CHILD, |p| p / 100.0)
        } else {
            SPACE_AFTER_OWN
        }
    }
}

/// What `paragraphs` need wrapped to `width` (points): their height and whether every line
/// fits the width, points.
#[must_use]
pub fn needed(
    paragraphs: &[TextParagraph],
    style: &TextStyle,
    width: f64,
    faces: Faces<'_>,
    m: &dyn DrawingMeasure,
) -> (f64, bool) {
    let mut height = 0.0;
    let mut fits = true;
    let count = paragraphs.len();
    if let Some(first) = paragraphs.first() {
        height += TEXT_EXTRA * style.size_of(first);
    }
    for (n, p) in paragraphs.iter().enumerate() {
        let size = style.size_of(p);
        let [latin, east_asian, complex] = &p.faces;
        let faces = Faces {
            latin: latin.as_deref().or(faces.latin),
            east_asian: east_asian.as_deref().or(faces.east_asian),
            complex: complex.as_deref().or(faces.complex),
            symbol: faces.symbol,
        };
        let indent = if style.bulleted(p.level) {
            size * BULLET_INDENT + BULLET_INDENT_PT
        } else {
            0.0
        };
        let available = ((width - indent) * PX_PER_PT).max(0.0);
        let run = DrawRun {
            text: &p.text,
            setting: Setting {
                size,
                style: p.style,
                faces,
                spacing: 0.0,
                advances: Advances::Fluid,
            },
            hanging: HangingMarks::None,
        };
        let line = m.line_box(&p.text, faces).unwrap_or_else(|| m.line_height_ratio(faces)) * size;
        let lines = wrap(&[run], available, m);
        for segments in &lines {
            let used: f64 = segments.iter().map(|s| m.width(&s.text, size, p.style, faces)).sum();
            if used > available * (1.0 + 1e-6) + 1e-6 {
                fits = false;
            }
        }
        height += lines.len().max(1) as f64 * line * LINE_SPACING;
        if n + 1 < count {
            height += style.space_after(p.level) * line;
        }
    }
    (height, fits)
}
