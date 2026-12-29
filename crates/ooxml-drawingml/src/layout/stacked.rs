//! Owns: a `wordArtVert` body laid out as PowerPoint lays it out
//! (`powerpoint/observations/text-wordartvert.json`, `text-vertical.json`): its characters
//! upright and stacked down the box, each in a square cell of 7/6 of its face's ascender and
//! descender at its size, its first baseline 7/6 of the ascender below the cell's top; a
//! paragraph's characters wrapped into lines down the box's height by the text engine's
//! DrawingML rule set (a space a cell, a space past the edge hanging and kept in its line), each
//! line a column as wide as its widest cell, the columns left to right, placed across the box by
//! the body's anchor (`text-wordartvert-anchors.json`: `t` from the left inset, `ctr` centred,
//! `b` against the right inset); a paragraph's mark takes a cell below its last line, except the
//! body's last paragraph's.
//!
//! Must not: draw, or measure a glyph's width (a stacked character takes its cell, whatever
//! its width).

use super::metrics::{default_font_size, faces, setting, size_or};
use super::Dims;
use crate::drawable::{RunProperties, TextBody};
use crate::units::PX_PER_PT;
use ooxml_text::script::{is_cjk, HangingMarks};
use ooxml_text::{wrap, Advances, DrawRun, DrawingMeasure, Faces, Setting, Style};

/// The cell a stacked character takes, as a share of its face's ascender and descender.
pub const STACKED_CELL: f64 = 7.0 / 6.0;

/// One character of a stacked line.
#[derive(Debug, Clone, PartialEq)]
pub struct StackedGlyph {
    /// The run it is in (its index in the paragraph).
    pub run: usize,
    /// The character.
    pub text: String,
    /// Its baseline, px below the box's top.
    pub baseline: f64,
    /// Its cell's side, px.
    pub cell: f64,
    /// Its size, points.
    pub size: f64,
    /// How far right of its column's middle it stands, px: superscript, where subscript stands
    /// left (`powerpoint/observations/text-superscript.json`, `stacked-30000`).
    pub aside: f64,
}

/// One stacked line: a column of characters.
#[derive(Debug, Clone, PartialEq)]
pub struct StackedLine {
    /// The paragraph's index in the body.
    pub paragraph: usize,
    /// Its left edge, px from the box's left.
    pub x: f64,
    /// Its width (its widest cell), px.
    pub width: f64,
    /// The height it takes, px: its cells, and its paragraph's mark's where it ends a
    /// paragraph that is not the last.
    pub height: f64,
    /// Its characters, top to bottom.
    pub glyphs: Vec<StackedGlyph>,
}

/// A `wordArtVert` body stacked.
#[derive(Debug, Clone, PartialEq)]
pub struct Stacked {
    /// The box and its insets, px (not turned).
    pub dims: Dims,
    /// The lines, left to right.
    pub lines: Vec<StackedLine>,
    /// The height the tallest line takes, px.
    pub text_height: f64,
    /// The width the lines take, px.
    pub text_width: f64,
}

/// The faces `ch` is measured with: the East Asian face for an East Asian character.
fn faces_for<'f>(ch: char, run: Faces<'f>) -> Faces<'f> {
    if is_cjk(ch) && run.east_asian.is_some() {
        Faces {
            latin: run.east_asian,
            ..run
        }
    } else {
        run
    }
}

/// A character's cell and its baseline below the cell's top, px, at `size` points.
fn cell(ch: char, size: f64, run: Faces<'_>, m: &dyn DrawingMeasure) -> (f64, f64) {
    let faces = faces_for(ch, run);
    let (ascender, descender) = m.em_box(faces).unwrap_or_else(|| {
        let ascender = m.ascender_ratio(faces);
        (ascender, (m.line_height_ratio(faces) - ascender).max(0.0))
    });
    let em = size * crate::units::PX_PER_PT * STACKED_CELL;
    (em * (ascender + descender), em * ascender)
}

/// The rule set's measure for stacked text: a unit as tall as its characters' cells.
struct Cells<'m>(&'m dyn DrawingMeasure);

impl DrawingMeasure for Cells<'_> {
    fn width(&self, text: &str, size_pt: f64, _style: Style, faces: Faces<'_>) -> f64 {
        text.chars().map(|ch| cell(ch, size_pt, faces, self.0).0).sum()
    }
    fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
        0.0
    }
    fn line_height_ratio(&self, faces: Faces<'_>) -> f64 {
        self.0.line_height_ratio(faces)
    }
    fn ascender_ratio(&self, faces: Faces<'_>) -> f64 {
        self.0.ascender_ratio(faces)
    }
}

/// Each line of a paragraph's characters as the rule set wraps them down `available` px: its
/// characters, `(run, char)`, with the spaces a break hangs kept at its end.
fn wrapped_lines(runs: &[DrawRun<'_>], available: f64, m: &dyn DrawingMeasure) -> Vec<Vec<(usize, char)>> {
    // the paragraph's characters in order, to find the spaces a break hangs
    let all: Vec<(usize, char)> = runs
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.text.chars().map(move |c| (i, c)))
        .collect();
    let wrapped = wrap(runs, available, &Cells(m));
    let count = wrapped.len();
    let mut cursor = 0;
    let mut out = Vec::with_capacity(count);
    for (number, segments) in wrapped.iter().enumerate() {
        let mut placed: Vec<(usize, char)> = segments
            .iter()
            .flat_map(|s| s.text.chars().map(move |c| (s.run, c)))
            .collect();
        // skip to where this line's text starts, then hang the spaces that follow it
        if let Some(&first) = placed.first() {
            while cursor < all.len() && all.get(cursor) != Some(&first) {
                cursor += 1;
            }
        }
        cursor += placed.len();
        if number + 1 < count {
            while let Some(&space) = all.get(cursor).filter(|c| c.1 == ' ') {
                placed.push(space);
                cursor += 1;
            }
        }
        out.push(placed);
    }
    out
}

/// `stack` moved down its box to the middle of its insets (`anchorCtr`,
/// text-wordartvert-anchors.json: the tallest column centred top to bottom).
pub fn centre_down(stack: &mut Stacked) {
    let d = stack.dims;
    let shift = (d.height - d.top - d.bottom - stack.text_height) / 2.0;
    for line in &mut stack.lines {
        for glyph in &mut line.glyphs {
            glyph.baseline += shift;
        }
    }
}

/// The columns placed across the box by `anchor`, `room` the width they leave
/// (text-wordartvert-anchors.json): `t` at the left inset, `ctr` centred, `b` against the
/// right inset.
fn place_across(lines: &mut [StackedLine], anchor: &str, room: f64) {
    let shift = match anchor {
        "ctr" => room / 2.0,
        "b" => room,
        _ => return,
    };
    for line in lines {
        line.x += shift;
    }
}

/// How far right of its column's middle a letter of a run of `size` points stands, px.
fn aside(p: &RunProperties, size: f64) -> f64 {
    p.raised().map_or(0.0, |share| share * size * PX_PER_PT)
}

/// `body` stacked in the box `d` (px), its sizes multiplied by `scale`.
pub fn stack(body: &TextBody, d: Dims, scale: f64, m: &dyn DrawingMeasure) -> Stacked {
    let default = default_font_size(&body.paragraphs);
    let available = d.height - d.top - d.bottom;
    let mut lines = Vec::new();
    let mut x = d.left;
    let mut tallest: f64 = 0.0;
    let last = body.paragraphs.len().saturating_sub(1);
    for (index, paragraph) in body.paragraphs.iter().enumerate() {
        let runs: Vec<DrawRun<'_>> = paragraph
            .runs
            .iter()
            .map(|r| DrawRun {
                text: &r.text,
                // (stacked letters gain no spacing: text-spacing.json, wordArtVert@600)
                setting: Setting {
                    spacing: 0.0,
                    advances: Advances::Fluid,
                    ..setting(&r.properties, size_or(&r.properties, default) * scale)
                },
                // unmeasured for stacked (vertical) text: nothing hangs, as before
                hanging: HangingMarks::None,
            })
            .collect();
        let mark = paragraph
            .end_properties
            .as_ref()
            .or_else(|| paragraph.runs.last().map(|r| &r.properties))
            .map_or_else(
                || cell(' ', default * scale, Faces::default(), m).0,
                |p| cell(' ', size_or(p, default) * scale, faces(p), m).0,
            );
        let wrapped = wrapped_lines(&runs, available, m);
        let count = wrapped.len();
        for (number, placed) in wrapped.into_iter().enumerate() {
            let mut y = d.top;
            let mut width: f64 = 0.0;
            let mut glyphs = Vec::with_capacity(placed.len());
            for (run_index, ch) in placed {
                let (Some(run), Some(source)) = (runs.get(run_index), paragraph.runs.get(run_index)) else {
                    continue;
                };
                let (side, ascent) = cell(ch, run.setting.size, run.setting.faces, m);
                glyphs.push(StackedGlyph {
                    run: run_index,
                    text: ch.to_string(),
                    baseline: y + ascent,
                    cell: side,
                    size: run.setting.size,
                    aside: aside(&source.properties, size_or(&source.properties, default) * scale),
                });
                y += side;
                width = width.max(side);
            }
            if glyphs.is_empty() {
                width = mark;
            }
            if number + 1 == count && index != last {
                y += mark;
            }
            tallest = tallest.max(y - d.top);
            lines.push(StackedLine {
                paragraph: index,
                x,
                width,
                height: y - d.top,
                glyphs,
            });
            x += width;
        }
    }
    let text_width = x - d.left;
    place_across(
        &mut lines,
        &body.properties.anchor,
        d.width - d.left - d.right - text_width,
    );
    Stacked {
        dims: d,
        lines,
        text_height: tallest,
        text_width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawable::{BodyProperties, Paragraph, RunProperties, TextRun};

    /// A face of Carlito's metrics (ascender 1950, descender 550 in 2048).
    struct Calibri;

    impl DrawingMeasure for Calibri {
        fn width(&self, text: &str, size_pt: f64, _: Style, _: Faces<'_>) -> f64 {
            text.chars().count() as f64 * size_pt * 0.5
        }
        fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            0.0
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            0.95
        }
        fn em_box(&self, _: Faces<'_>) -> Option<(f64, f64)> {
            Some((1950.0 / 2048.0, 550.0 / 2048.0))
        }
    }

    fn body(texts: &[&str]) -> TextBody {
        TextBody {
            paragraphs: texts
                .iter()
                .map(|t| Paragraph {
                    runs: vec![TextRun {
                        text: (*t).into(),
                        properties: RunProperties {
                            font_size: Some(18.0),
                            ..RunProperties::default()
                        },
                    }],
                    ..Paragraph::default()
                })
                .collect(),
            properties: BodyProperties::default(),
        }
    }

    fn pt(px: f64) -> f64 {
        (px * 0.75 * 100.0).round() / 100.0
    }

    /// `powerpoint/observations/text-wordartvert.json`: 80 x 300 pt boxes, insets 7.2/3.6 pt,
    /// Calibri 18 pt.
    #[test]
    fn stacks_as_powerpoint_stacks_them() {
        let d = Dims {
            width: 80.0 / 0.75,
            height: 300.0 / 0.75,
            left: 9.6,
            right: 9.6,
            top: 4.8,
            bottom: 4.8,
        };
        let one = stack(&body(&["AAAA"]), d, 1.0, &Calibri);
        let line = &one.lines[0];
        assert_eq!((pt(line.width), pt(line.height)), (25.63, 102.54));
        // the first baseline 20 pt below the inset (the PDF: 63.6 - 43.6)
        assert_eq!(pt(line.glyphs[0].baseline - d.top), 20.0);
        // a break hangs its space in the line; the next line's starts after it
        let wraps = stack(&body(&["AB CD EF GH IJ KL MN"]), d, 1.0, &Calibri);
        let texts: Vec<String> = wraps
            .lines
            .iter()
            .map(|l| l.glyphs.iter().map(|g| g.text.as_str()).collect())
            .collect();
        assert_eq!(texts, ["AB CD EF GH ", "IJ KL MN"]);
        assert_eq!(pt(wraps.lines[1].x - wraps.lines[0].x), 25.63);
        // a paragraph's mark takes a cell, but the last one's
        let two = stack(&body(&["Ab", "Cd"]), d, 1.0, &Calibri);
        let heights: Vec<f64> = two.lines.iter().map(|l| pt(l.height)).collect();
        assert_eq!(heights, [76.9, 51.27]);
    }

    /// The anchor places the columns across the box: the shifts PowerPoint draws
    /// (text-wordartvert-anchors.json: one column 19.98 and 39.97 pt right of `t`'s for `ctr`
    /// and `b`, two columns 7.17 pt for `ctr`).
    #[test]
    fn the_anchor_places_the_columns_across_the_box() {
        let d = Dims {
            width: 80.0 / 0.75,
            height: 300.0 / 0.75,
            left: 9.6,
            right: 9.6,
            top: 4.8,
            bottom: 4.8,
        };
        let anchored = |texts: &[&str], anchor: &str| {
            let mut b = body(texts);
            b.properties.anchor = anchor.into();
            stack(&b, d, 1.0, &Calibri).lines[0].x - d.left
        };
        assert_eq!(anchored(&["AAAA"], "t"), 0.0);
        assert_eq!(pt(anchored(&["AAAA"], "ctr")), 19.98);
        assert_eq!(pt(anchored(&["AAAA"], "b")), 39.97);
        assert_eq!(pt(anchored(&["AA", "BB"], "ctr")), 7.17);
    }

    /// `anchorCtr` centres the stack top to bottom: "AAAA" (102.54 pt) in a 300 pt box with
    /// insets 3.6 pt moves 95.13 pt down, as PowerPoint draws box G
    /// (text-wordartvert-anchors.json: 138.75 against 43.6).
    #[test]
    fn anchor_ctr_centres_the_stack_down() {
        let d = Dims {
            width: 80.0 / 0.75,
            height: 300.0 / 0.75,
            left: 9.6,
            right: 9.6,
            top: 4.8,
            bottom: 4.8,
        };
        let plain = stack(&body(&["AAAA"]), d, 1.0, &Calibri);
        let mut centred = plain.clone();
        centre_down(&mut centred);
        let moved = centred.lines[0].glyphs[0].baseline - plain.lines[0].glyphs[0].baseline;
        assert_eq!(pt(moved), 95.13);
    }
}
