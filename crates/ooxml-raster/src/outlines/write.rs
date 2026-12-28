//! Owns: a text's glyph references written compactly -- consecutive spans of one paint and
//! one scale joined (a renderer that places every character, as docx2svg does, makes a span
//! of each), each group at its first glyph's place and the rest at offsets in font units
//! that resvg puts exactly where the glyph's own transform would (single precision); a
//! glyph turned or skewed carries its own matrix.
//!
//! Must not: choose a glyph or its place (usvg's layout did).

use super::glyphs::num;
use super::paint::matrix;
use usvg::tiny_skia_path::Transform;

/// A piece of a text's outlines: markup as it is, or glyph references of one paint.
#[derive(Debug, Clone)]
pub(crate) enum Piece {
    Markup(String),
    Run {
        /// The paint attributes (` fill="#..."`).
        paint: String,
        /// Each glyph's definition id and its transform (font units, y down, to the text's
        /// user space).
        placed: Vec<(String, Transform)>,
    },
}

/// A transform's linear part, bit for bit.
fn linear(ts: &Transform) -> [u32; 4] {
    [ts.sx.to_bits(), ts.kx.to_bits(), ts.ky.to_bits(), ts.sy.to_bits()]
}

/// Whether two glyphs neither turned nor skewed differ in scale: of faces with other units per
/// em (a character drawn in a fallback face among its face's).
fn scaled_apart(a: &Transform, b: &Transform) -> bool {
    let upright = |t: &Transform| t.kx == 0.0 && t.ky == 0.0;
    upright(a) && upright(b) && linear(a) != linear(b)
}

/// `piece` with its glyphs of one scale each a run of its own.
fn by_scale(piece: Piece) -> Vec<Piece> {
    match piece {
        Piece::Run { paint, placed }
            if placed
                .windows(2)
                .any(|w| matches!(w, [a, b] if scaled_apart(&a.1, &b.1))) =>
        {
            placed
                .chunk_by(|a, b| !scaled_apart(&a.1, &b.1))
                .map(|run| Piece::Run {
                    paint: paint.clone(),
                    placed: run.to_vec(),
                })
                .collect()
        }
        piece => vec![piece],
    }
}

/// The pieces' markup, consecutive runs of one paint and one linear part joined.
pub(crate) fn joined(pieces: Vec<Piece>) -> String {
    let mut out = String::new();
    let mut pending: Option<(String, Vec<(String, Transform)>)> = None;
    for piece in pieces.into_iter().flat_map(by_scale) {
        match piece {
            Piece::Run { placed, .. } if placed.is_empty() => {}
            Piece::Run { paint, placed } => {
                if let Some((p, mut held)) = pending.take() {
                    let same = p == paint
                        && held
                            .last()
                            .zip(placed.first())
                            .is_some_and(|(a, b)| linear(&a.1) == linear(&b.1));
                    if same {
                        held.extend(placed);
                        pending = Some((p, held));
                        continue;
                    }
                    out.push_str(&uses(&p, &held));
                }
                pending = Some((paint, placed));
            }
            Piece::Markup(markup) => {
                if let Some((p, held)) = pending.take() {
                    out.push_str(&uses(&p, &held));
                }
                out.push_str(&markup);
            }
        }
    }
    if let Some((p, held)) = pending {
        out.push_str(&uses(&p, &held));
    }
    out
}

/// An offset in font units to `digits` decimals, trailing zeros dropped.
fn units(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    };
    if text == "-0" || text.is_empty() {
        "0".to_owned()
    } else {
        text
    }
}

/// The shortest offset `u` (written) from a group's origin `origin` at scale `scale` that
/// resvg puts at `place` -- `origin + scale * u` in single precision -- or `None`.
fn offset(place: f32, origin: f32, scale: f32) -> Option<String> {
    if place == origin {
        return Some("0".to_owned());
    }
    if scale == 0.0 {
        return None;
    }
    let lands = |text: &str| text.parse::<f32>().is_ok_and(|u| scale * u + origin == place);
    let centre = (f64::from(place) - f64::from(origin)) / f64::from(scale);
    for digits in 0..5 {
        let step = 10f64.powi(-i32::try_from(digits).unwrap_or(0));
        let base = (centre / step).round() * step;
        for k in [0.0, -1.0, 1.0, -2.0, 2.0, -3.0, 3.0] {
            let text = units(base + k * step, digits);
            if lands(&text) {
                return Some(text);
            }
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let near = centre as f32;
    [near, near.next_down(), near.next_up()]
        .into_iter()
        .map(num)
        .find(|text| lands(text))
}

/// References to glyph definitions: groups at a glyph's place and scale, the glyphs after it
/// at offsets in font units, where every glyph shares one scale (nothing turned or skewed);
/// else a matrix each.
fn uses(paint: &str, placed: &[(String, Transform)]) -> String {
    let Some((_, first)) = placed.first() else {
        return String::new();
    };
    let uniform = first.kx == 0.0 && first.ky == 0.0 && first.sx != 0.0 && first.sy != 0.0;
    if !uniform {
        let each: String = placed
            .iter()
            .map(|(id, ts)| format!("<use href=\"#{id}\" transform=\"{}\"/>", matrix(*ts)))
            .collect();
        return if paint.is_empty() {
            each
        } else {
            format!("<g{paint}>{each}</g>")
        };
    }
    let scale = if first.sx == first.sy {
        num(first.sx)
    } else {
        format!("{} {}", num(first.sx), num(first.sy))
    };
    let mut groups: Vec<String> = Vec::new();
    let mut refs = String::new();
    let mut origin = (first.tx, first.ty);
    for (k, (id, ts)) in placed.iter().enumerate() {
        if k > 0 {
            if let (Some(dx), Some(dy)) = (offset(ts.tx, origin.0, first.sx), offset(ts.ty, origin.1, first.sy)) {
                let x = if dx == "0" {
                    String::new()
                } else {
                    format!(" x=\"{dx}\"")
                };
                let y = if dy == "0" {
                    String::new()
                } else {
                    format!(" y=\"{dy}\"")
                };
                refs.push_str(&format!("<use href=\"#{id}\"{x}{y}/>"));
                continue;
            }
            groups.push(group(origin, &scale, &refs));
            refs.clear();
            origin = (ts.tx, ts.ty);
        }
        refs.push_str(&format!("<use href=\"#{id}\"/>"));
    }
    groups.push(group(origin, &scale, &refs));
    if groups.len() == 1 {
        let only = groups.remove(0);
        return format!("<g{paint}{}", &only[2..]);
    }
    format!("<g{paint}>{}</g>", groups.concat())
}

fn group(origin: (f32, f32), scale: &str, refs: &str) -> String {
    format!(
        "<g transform=\"translate({} {}) scale({scale})\">{refs}</g>",
        num(origin.0),
        num(origin.1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offset_lands_where_the_glyph_is() {
        let scale = 0.014_648_438_f32;
        let origin = 10.0_f32;
        for place in [10.5_f32, 27.312_7, 44.625_4, 100.000_01] {
            let text = offset(place, origin, scale).expect("an offset");
            let u: f32 = text.parse().expect("a number");
            assert_eq!(scale * u + origin, place, "{text}");
        }
    }

    #[test]
    fn runs_of_one_paint_and_scale_are_one_group() {
        let at = |x: f32| Transform::from_row(0.02, 0.0, 0.0, 0.02, x, 50.0);
        let pieces = vec![
            Piece::Run {
                paint: " fill=\"#000000\"".into(),
                placed: vec![("ga".into(), at(10.0))],
            },
            Piece::Run {
                paint: " fill=\"#000000\"".into(),
                placed: vec![("gb".into(), at(20.0))],
            },
        ];
        let out = joined(pieces);
        assert_eq!(out.matches("<g").count(), 1, "{out}");
        assert!(
            out.starts_with("<g fill=\"#000000\" transform=\"translate(10 50) scale(0.02)\">"),
            "{out}"
        );
        assert!(out.contains("<use href=\"#gb\" x=\"500\"/>"), "{out}");
    }
}
