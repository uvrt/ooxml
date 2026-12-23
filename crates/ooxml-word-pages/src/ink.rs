//! Owns: what a page's text is drawn in and over, as a check reads it ([`Ink`]): each line's
//! text spans with the colour they are drawn in, whether Word chose it (automatic), and the
//! topmost fill behind them -- the span's highlight, then its run shading, then the
//! paragraph's shading and the cell's whose rectangle holds the span's centre (as painted),
//! then its text box's fill, then a drawing behind the text (not told: `unknown`), then the
//! page. Probe C1 (lane ph4-wf) measured the order: highlight over run shading, over
//! paragraph shading, over cell shading.
//!
//! Must not: judge a contrast (`layout_facts::contrast` does), or paint.

use ooxml_base::Q;
use ooxml_word_layout::geometry::text_box::BoxFill;
use ooxml_word_layout::paint::drawings::{DrawingSlot, Layer};
use ooxml_word_layout::paint::text_box::TextBoxPaint;
use ooxml_word_layout::paint::{PaintedLine, Rule, Span, SpanKind};
use ooxml_word_layout::px::Px;

/// What text is drawn over.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Behind {
    /// A fill of this colour (`RRGGBB`), named by what it is: `highlight`, `run shading`,
    /// `paragraph shading`, `cell shading`, `text box` or `page`.
    Fill(&'static str, String),
    /// A drawing behind the text: what it shows is not told.
    Unknown,
}

/// Text of one line drawn in one colour over one fill, at one size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ink {
    /// Its colour as drawn, `RRGGBB`.
    pub colour: String,
    /// Whether Word chose the colour (the text's colour is automatic).
    pub automatic: bool,
    /// What is behind it.
    pub behind: Behind,
    /// Its size, half points.
    pub half_points: i64,
    /// Bold.
    pub bold: bool,
    /// Its characters that are not white space.
    pub chars: usize,
}

/// What is under a set of lines beside each span's own highlight and shading: the
/// paragraph and cell shading painted with them, the drawings behind the text, and what is
/// at the bottom (a text box's fill, else the page).
pub struct Under<'a> {
    /// The rules painted with the lines (shading among them).
    pub rules: &'a [Rule],
    /// The drawings behind the text.
    pub behind_text: Vec<&'a DrawingSlot>,
    /// At the bottom: a text box's fill (unknown where not one colour), or the page's colour.
    pub bottom: Behind,
}

impl<'a> Under<'a> {
    /// What is under a page's body, headers and footers: its rules, its drawings behind the
    /// text, and the page (white).
    #[must_use]
    pub fn page(rules: &'a [Rule], drawings: &'a [DrawingSlot]) -> Under<'a> {
        Under {
            rules,
            behind_text: drawings.iter().filter(|d| d.layer == Layer::Behind).collect(),
            bottom: Behind::Fill("page", "FFFFFF".to_owned()),
        }
    }
}

impl<'a> Under<'a> {
    /// What is under a text box's lines: its own rules, and its fill (the page where it has
    /// none).
    #[must_use]
    pub fn text_box(paint: &'a TextBoxPaint) -> Under<'a> {
        Under {
            rules: &paint.rules,
            behind_text: Vec::new(),
            bottom: match &paint.fill {
                BoxFill::Clear => Behind::Fill("page", "FFFFFF".to_owned()),
                BoxFill::Solid(colour) => Behind::Fill("text box", colour.clone()),
                BoxFill::Other => Behind::Unknown,
            },
        }
    }
}

/// The kinds of rule that are shading behind text, topmost first, and what each is called.
const SHADING: [(&str, &str); 3] = [
    ("cell-paragraph-shading", "paragraph shading"),
    ("paragraph-shading", "paragraph shading"),
    ("cell-shading", "cell shading"),
];

/// `line`'s inks: its text and label spans with characters that are not white space,
/// those of one colour, fill, size and weight together, in the order first drawn.
#[must_use]
pub fn inks(line: &PaintedLine, under: &Under<'_>) -> Vec<Ink> {
    let mut out: Vec<Ink> = Vec::new();
    for span in line
        .spans
        .iter()
        .filter(|s| matches!(s.kind, SpanKind::Text | SpanKind::Label))
    {
        let chars = span.chars.iter().filter(|c| !c.is_whitespace()).count();
        if chars == 0 {
            continue;
        }
        let ink = Ink {
            colour: span
                .color
                .clone()
                .unwrap_or_else(|| "000000".to_owned())
                .to_ascii_uppercase(),
            automatic: span.automatic,
            behind: behind(span, under),
            half_points: span.half_points,
            bold: span.bold,
            chars,
        };
        match out.iter_mut().find(|i| same(i, &ink)) {
            Some(found) => found.chars += chars,
            None => out.push(ink),
        }
    }
    out
}

fn same(a: &Ink, b: &Ink) -> bool {
    a.colour == b.colour
        && a.automatic == b.automatic
        && a.behind == b.behind
        && a.half_points == b.half_points
        && a.bold == b.bold
}

/// The topmost fill behind `span`.
fn behind(span: &Span, under: &Under<'_>) -> Behind {
    if let Some(colour) = span.highlight {
        return Behind::Fill("highlight", colour.to_ascii_uppercase());
    }
    if let Some(colour) = &span.shading {
        return Behind::Fill("run shading", colour.to_ascii_uppercase());
    }
    let (x, y) = centre(span);
    let holds =
        |left: Px, top: Px, width: Px, height: Px| left <= x && x < left + width && top <= y && y < top + height;
    for (kind, named) in SHADING {
        let found = under
            .rules
            .iter()
            .rev()
            .filter(|r| r.kind == kind && holds(r.x, r.y, r.width, r.height))
            .find_map(|r| r.color.as_deref());
        if let Some(colour) = found {
            return Behind::Fill(named, colour.to_ascii_uppercase());
        }
    }
    if under.behind_text.iter().any(|d| holds(d.x, d.y, d.width, d.height)) {
        return Behind::Unknown;
    }
    under.bottom.clone()
}

/// Where a span's fill is read: across its glyphs, a third of its size above its baseline.
fn centre(span: &Span) -> (Px, Px) {
    let start = span.x(0).unwrap_or(span.end);
    let x = start + (span.end - start).scale(1, 2).unwrap_or(Px::ZERO);
    let y = Px::int(span.y) - Px::points(Q::new(i128::from(span.half_points), 6));
    (x, y)
}
