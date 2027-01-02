//! Owns: a slide's text, and its charts', drawn where it is laid out (decision text-eighths-2026-12-29):
//! the layout's letters advance by whole eighths of a point (a chart's as their face says) and are kerned
//! only where the file says so, by PowerPoint's pairs ([`Advances`]), which no viewer does by itself. A run on a line starts and ends
//! where the layout has it and flows between, one spacing shared out over its letters, unkerned
//! where the layout does not kern it; where a letter would then stand further than [`FAR`] from
//! its place, the run is cut there and its rest starts where it was laid out ([`flow`]). (A place
//! for every letter would be exact, and triples a slide full of text.) The run ends where the next
//! starts, kerned over their edge, and a line under it with it.
//!
//! Must not: measure (the port, [`DrawingMeasure::places`], does), or place text whose advances
//! add up otherwise: Word's ([`Advances::Fluid`]).
//!
//! [`DrawingMeasure::places`]: ooxml_text::DrawingMeasure::places

use super::ligatures::{joins, unkerned};
use super::line::{drawn_apart, letter_spacing, right_to_left, Span};
use crate::context::Painter;
use ooxml_drawingml::drawable::RunProperties;
use ooxml_drawingml::layout::Spread;
use ooxml_text::script::{clusters, kept_joined};
use ooxml_text::{letters, Advances, Setting};

/// How far a letter may stand from where it was laid out, px.
const FAR: f64 = 0.4;

/// The run's letters from `from` to `to` (its places' indexes), and what each gains.
struct Piece {
    from: usize,
    to: usize,
    gain: f64,
}

/// How far each start was laid out from where the text flowing has it; cut into pieces no letter of
/// which is further off than [`FAR`] once what the piece's end is off is shared out.
/// `may_cut`: the starts a piece had better begin at (after a space).
fn pieces(off: &[f64], may_cut: &[bool]) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut open = vec![(0, off.len().saturating_sub(1))];
    while let Some((from, to)) = open.pop() {
        let at = |i: usize| off.get(i).copied().unwrap_or(0.0);
        let gain = (at(to) - at(from)) / (to - from).max(1) as f64;
        let miss = |i: usize| (at(i) - at(from) - gain * (i - from) as f64).abs();
        let worst = (from + 1..to).max_by(|a, b| miss(*a).total_cmp(&miss(*b)));
        let Some(worst) = worst.filter(|i| miss(*i) > FAR) else {
            out.push(Piece { from, to, gain });
            continue;
        };
        let after_space = (from + 1..to).filter(|i| may_cut.get(*i) == Some(&true));
        let cut = after_space.min_by_key(|i| i.abs_diff(worst)).unwrap_or(worst);
        open.push((cut, to));
        open.push((from, cut));
    }
    out
}

/// Where each cluster of `text` starts in it, bytes, and [`pieces`] of it.
fn cut_far_letters(text: &str, off: &[f64]) -> (Vec<usize>, Vec<Piece>) {
    let (mut starts, mut after_space, mut space) = (Vec::new(), Vec::new(), false);
    let mut at = 0;
    for cluster in clusters(text) {
        starts.push(at);
        after_space.push(space);
        at += cluster.len();
        space = cluster == " ";
    }
    starts.push(at);
    (starts, pieces(off, &after_space))
}

/// `span`, a run's with the properties `p` set as `set` says, as it is drawn: a slide's cut and spaced
/// so that its letters stand where they were laid out, its advance with the kerning to the text
/// after it, `after` px. Left to flow at the face's own advances: text
/// that is no slide's, in a face the drawing lacks, or of a script whose letters join, and a line
/// ordered from right to left (`whole`).
pub(super) fn flow(
    p: &RunProperties,
    mut span: Span,
    set: &Setting<'_>,
    after: f64,
    (spread, whole): (Option<Spread>, bool),
    painter: &Painter<'_>,
) -> Vec<Span> {
    if set.advances == Advances::Fluid || span.text.is_empty() {
        span.widen(after);
        return vec![span];
    }
    let alone = |c: char| !joins(c) && !kept_joined(c) && !right_to_left(c);
    let own_face = p.font_family.as_deref().is_some_and(|f| !drawn_apart(f, painter));
    if whole || !own_face || !span.text.chars().all(alone) {
        if !set.kerned() {
            unkerned(&mut span.styles);
        }
        span.widen(after);
        return vec![span];
    }
    let measure = painter.measurer;
    let mut places = measure.places(&span.text, set.size, set.style, set.faces, set.advances);
    // a face the layout has no kerning of is not kerned by a viewer either
    if !places.kerned {
        unkerned(&mut span.styles);
    }
    // a line under or through it ends where the next text starts (`kerning-edges.json`, `lines`): its
    // letters are spaced to end there; without one they stay where they are, and the next comes closer
    let lined = p.underline || p.strikethrough;
    if let Some(end) = places.laid.last_mut().filter(|_| lined) {
        *end += after;
    }
    let laid = &places.laid;
    let off: Vec<f64> = laid.iter().zip(&places.flowing).map(|(l, v)| l - v).collect();
    let end = off.len().saturating_sub(1);
    let as_whole = |gain| vec![Piece { from: 0, to: end, gain }];
    // (a character of plain text is a letter)
    let count = if span.text.is_ascii() {
        end
    } else {
        letters(&span.text).count()
    };
    let gain = off.last().map_or(0.0, |end| end / count.max(1) as f64);
    let near = |(i, off): (usize, &f64)| (off - gain * i as f64).abs() <= FAR;
    // a letter of more than one cluster is spaced as one
    let as_one = count != end || off.iter().enumerate().all(near);
    let (starts, cut) = if as_one {
        (vec![0, span.text.len()], as_whole(gain))
    } else {
        cut_far_letters(&span.text, &off)
    };
    let start = |place: usize| if as_one { usize::from(place > 0) } else { place };
    let mut out: Vec<Span> = cut
        .into_iter()
        .filter_map(|piece| {
            let text = span
                .text
                .get(*starts.get(start(piece.from))?..*starts.get(start(piece.to))?)?;
            let mut one = span.with_text(text.to_owned());
            // (with the kerning between it and the next piece)
            let width = laid.get(piece.to)? - laid.get(piece.from)?;
            let extra = spread.map_or(0.0, |s| s.extra(text));
            if set.spacing == 0.0 {
                one.advance = Some(width + extra);
            } else {
                one.extra = extra + width - set.unspaced(text, measure);
            }
            one.letter += piece.gain;
            one.stretched = true;
            one.styles.retain(|a| a.name != "letter-spacing");
            // (five decimals: a line of letters adds it up to under a thousandth of a pixel)
            one.styles.extend(letter_spacing((one.letter * 1e5).round() / 1e5));
            Some(one)
        })
        .collect();
    if let Some(last) = out.last_mut().filter(|_| !lined) {
        last.widen(after);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Off by 0, 1, 0, ... at one place: cut after the space before it, or at it where there is none.
    #[test]
    fn a_run_is_cut_where_a_letter_would_stand_too_far_off() {
        let cuts = |off: &[f64], spaces: &[usize]| -> Vec<(usize, usize)> {
            let may: Vec<bool> = (0..off.len()).map(|i| spaces.contains(&i)).collect();
            pieces(off, &may).iter().map(|p| (p.from, p.to)).collect()
        };
        let even: Vec<f64> = (0..9).map(|i| f64::from(i) * 0.7).collect();
        assert_eq!(cuts(&even, &[4]), [(0, 8)]);
        assert_eq!(
            cuts(&[0.0, 0.0, 0.0, 0.9, 0.9, 0.9, 0.9], &[]),
            [(0, 2), (2, 3), (3, 6)]
        );
        let up: Vec<f64> = (0..9)
            .map(|i| if i < 5 { 0.0 } else { 0.3 * f64::from(i - 4) })
            .collect();
        assert_eq!(cuts(&up, &[4]), [(0, 4), (4, 8)]);
        assert_eq!(cuts(&[0.0], &[]), [(0, 0)]);
    }
}
