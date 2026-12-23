//! Owns: a paragraph's borders and shading on a page, the body's and a table cell's alike
//! ([`ParagraphPart`]: what each says of its own), on whole device pixels
//! (docx2svg's `_paragraph_rules` and `paragraph_rects`, measured there): side borders
//! `w:space` and 6 px outside the text edges, top and bottom borders `w:space` beyond the
//! first and last lines' text rows, a `w:between` border where the paragraph shares its box
//! with the one above, and the shading inside the borders.
//!
//! Must not: decide where the paragraph's lines are (the geometry has).

use super::spans::{colour, shading};
use super::Rule;
use crate::borders::{border_box, border_of, box_neighbours, drawn};
use crate::naming::ItemName;
use crate::px::Px;
use ooxml_base::Q;
use ooxml_word_model::value::{Border, Props, Value};

/// A paragraph's border lines, and its shading, which goes under them.
pub(super) type BoxRules = (Vec<Rule>, Option<Rule>);

/// How far outside the text a border box is drawn beyond its `w:space`, device px.
const OUTSET: i64 = 6;

/// A paragraph's lines in one place -- a text column of a page, a cell's part of one --
/// and what is beside them there: what its borders and shading are drawn from.
pub(super) struct ParagraphPart {
    /// It, among its set's paragraphs.
    pub(super) block: usize,
    /// The paragraph before it and the one after it, where a paragraph is.
    pub(super) beside: [Option<usize>; 2],
    /// The edges its text is laid out between, its indents not taken off.
    pub(super) column: (Px, Px),
    /// Its first line's text row's top and its last's bottom.
    pub(super) band: (i64, i64),
    /// Its lines' boxes' top and bottom: from below the space after of the one above to below
    /// its own.
    pub(super) room: (Px, Px),
    /// Its first line is here.
    pub(super) starts: bool,
    /// Its last line is here.
    pub(super) ends: bool,
}

/// A paragraph's part on a page: its text edges, its first and last lines' text rows, its
/// lines' boxes' extent, and which of its edges are on this page and drawn, or inside the box
/// it shares with the paragraph above or below: there the box goes on over the space between
/// them, each paragraph's own ([`ParagraphPart::room`]; Word, measured:
/// `cell-boxes-word.json`, `equal_spaced`, `gaps`, `body_gaps`).
pub(super) struct ParagraphBox<'a> {
    pub(super) pp: &'a Props,
    /// What names the paragraph.
    pub(super) name: ItemName,
    pub(super) left: Px,
    pub(super) right: Px,
    pub(super) band: (i64, i64),
    pub(super) room: (Px, Px),
    pub(super) top_side: bool,
    pub(super) shared_above: bool,
    pub(super) shared_below: bool,
    pub(super) bottom_side: bool,
}

/// Whether `pp` is in one box with the paragraphs beside it: their borders and indents are the
/// same, or none has borders, their indents are the same and all are shaded.
pub(super) fn shares(pp: &Props, beside: [Option<&Props>; 2]) -> (bool, bool) {
    let shaded = |q: &Props| shading(q.get("shd")).is_some();
    let [previous, following] = beside;
    if shaded(pp) && box_neighbours(pp, Some(pp), None) == (false, false) {
        let same = |q: Option<&Props>| q.is_some_and(|q| shaded(q) && border_box(q) == border_box(pp));
        return (same(previous), same(following));
    }
    box_neighbours(pp, previous, following)
}

/// A border line's drawn width: `w:sz` eighths of a point, truncated to whole px.
fn width_px(b: &Border) -> i64 {
    Px::points(Q::new(i128::from(b.size), 8)).floor().max(1)
}

/// A border's `w:space` as drawn: whole px, truncated.
fn space_px(b: Option<&Border>) -> i64 {
    b.map_or(0, |b| Px::points(Q::from_integer(i128::from(b.space))).floor())
}

fn side(pp: &Props, name: &str) -> Option<Border> {
    border_of(pp, name).filter(|b| drawn(Some(b))).cloned()
}

/// `left` and `right` of the paragraph's text: its column's edges less its indents, a hanging
/// first line's start the left one (Word, measured: `cell-boxes-word.json`, `body_hanging`).
pub(super) fn text_edges(pp: &Props, column: (Px, Px)) -> (Px, Px) {
    let int = |k: &str| pp.get(k).and_then(Value::int).unwrap_or(0);
    // Right to left it hangs on the other side: not measured, left as it was.
    let hanging = if pp.get("bidi").is_some_and(Value::truthy) {
        0
    } else {
        int("ind.hanging").max(0)
    };
    (
        column.0 + Px::twips(int("ind.left") - hanging),
        column.1 - Px::twips(int("ind.right")),
    )
}

fn line(kind: &'static str, b: &Border, name: &ItemName, x: (i64, i64), y: i64) -> Rule {
    Rule {
        kind,
        name: name.clone(),
        x: Px::int(x.0),
        y: Px::int(y),
        width: Px::int(x.1 - x.0),
        height: Px::int(width_px(b)),
        color: Some(colour(b.color.as_deref()).unwrap_or_else(|| "000000".to_owned())),
        style: b.style.as_deref().map(str::to_owned),
    }
}

/// The paragraph's border lines and shading: the shading goes under the page's other rules.
pub(super) fn paragraph_rects(p: &ParagraphBox<'_>) -> BoxRules {
    let (top, left, bottom, right, between) = (
        side(p.pp, "top"),
        side(p.pp, "left"),
        side(p.pp, "bottom"),
        side(p.pp, "right"),
        side(p.pp, "between"),
    );
    let any = [&top, &left, &bottom, &right, &between].iter().any(|s| s.is_some());
    let fill = shading(p.pp.get("shd"));
    if !any && fill.is_none() {
        return (Vec::new(), None);
    }
    let text_left = p.left.round_half_up();
    let text_right = p.right.floor();
    let inner_left = left.as_ref().map(|b| text_left - space_px(Some(b)) - OUTSET);
    let inner_right = right.as_ref().map(|b| text_right + space_px(Some(b)) + OUTSET);
    let outer_left = match (&left, inner_left) {
        (Some(b), Some(i)) => i - width_px(b),
        _ => text_left - OUTSET,
    };
    let outer_right = match (&right, inner_right) {
        (Some(b), Some(i)) => i + width_px(b),
        _ => text_right + OUTSET,
    };
    let span = (outer_left, outer_right);
    let mut out = Vec::new();
    let (mut box_top, mut box_bottom) = p.band;
    match (&top, &between) {
        (Some(b), _) if p.top_side => {
            let inner = p.band.0 - space_px(Some(b));
            out.push(line("border-top", b, &p.name, span, inner - width_px(b)));
            box_top = inner;
        }
        (_, between) if p.shared_above => {
            box_top = p.room.0.round_half_up();
            if let Some(b) = between {
                let inside = (inner_left.unwrap_or(outer_left), inner_right.unwrap_or(outer_right));
                out.push(line("border-between", b, &p.name, inside, box_top));
                box_top += width_px(b);
            }
        }
        _ => {}
    }
    let outer_top = match &top {
        Some(b) if p.top_side => box_top - width_px(b),
        _ if p.shared_above => p.room.0.round_half_up(),
        _ => box_top,
    };
    let mut outer_bottom = box_bottom;
    match &bottom {
        Some(b) if p.bottom_side => {
            let inner = p.band.1 + space_px(Some(b));
            out.push(line("border-bottom", b, &p.name, span, inner));
            box_bottom = inner;
            outer_bottom = inner + width_px(b);
        }
        _ if p.shared_below || (!p.bottom_side && any) => {
            box_bottom = p.room.1.round_half_up();
            outer_bottom = box_bottom;
        }
        _ => {}
    }
    let sides = [
        ("border-left", &left, inner_left, true),
        ("border-right", &right, inner_right, false),
    ];
    out.extend(side_rules(&p.name, &sides, (outer_top, outer_bottom)));
    let shaded = fill.map(|fill| Rule {
        kind: "paragraph-shading",
        name: p.name.clone(),
        x: Px::int(inner_left.unwrap_or(text_left - OUTSET)),
        y: Px::int(box_top),
        width: Px::int(inner_right.unwrap_or(text_right + OUTSET) - inner_left.unwrap_or(text_left - OUTSET)),
        height: Px::int(box_bottom - box_top),
        color: Some(fill),
        style: None,
    });
    (out, shaded)
}

/// The side borders: each `(kind, border, inner edge, drawn outward of it)` from the box's
/// outer top to its outer bottom.
fn side_rules(
    name: &ItemName,
    sides: &[(&'static str, &Option<Border>, Option<i64>, bool)],
    (top, bottom): (i64, i64),
) -> Vec<Rule> {
    let mut out = Vec::new();
    for (kind, b, inner, outward) in sides {
        if let (Some(b), Some(inner)) = (b, inner) {
            let w = width_px(b);
            let x0 = if *outward { inner - w } else { *inner };
            out.push(Rule {
                kind,
                name: name.clone(),
                x: Px::int(x0),
                y: Px::int(top),
                width: Px::int(w),
                height: Px::int(bottom - top),
                color: Some(colour(b.color.as_deref()).unwrap_or_else(|| "000000".to_owned())),
                style: b.style.as_deref().map(str::to_owned),
            });
        }
    }
    out
}
