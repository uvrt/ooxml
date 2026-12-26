//! Owns: bold text in faces that have no bold of their own, as the checks state it (`no_bold`,
//! decision no-bold-fact-2026-12-26): each face with the shapes and tables it is in.
//!
//! Must not: judge a face (`ooxml_fonts` does, as the text is drawn).

use super::typefaces::walk;
use crate::read::faces::boldless;
use ooxml_fonts::FaceResolver;
use ooxml_slides_layout::resolve::{Layer, ResolvedSlide};
use serde_json::{Map, Value};
use std::collections::HashMap;

const NOTE: &str = "no_bold: the face has no bold; PowerPoint draws bold text in it as its own letters, a little thicker: for a real bold take another face";
/// At most this many shapes in one result; `no_bold_total` counts them all.
const LISTED: usize = 12;

/// The faces with no bold that bold text on `slide` itself is in, each with its shape's address (by
/// `ids`); of the shapes `told` only, where given.
pub(super) fn no_bold(
    slide: &ResolvedSlide,
    faces: &FaceResolver,
    ids: &HashMap<Vec<usize>, String>,
    told: Option<&[String]>,
) -> Vec<(String, String)> {
    let mut elements = Vec::new();
    walk(&slide.elements, &mut elements);
    let own = elements.into_iter().filter(|e| e.layer == Layer::Slide);
    own.filter_map(|e| Some((ids.get(&e.path)?, e)))
        .filter(|(shape, _)| told.is_none_or(|told| told.contains(shape)))
        .map(|(shape, e)| (shape, boldless(e, faces)))
        .flat_map(|(shape, found)| found.into_iter().map(move |face| (face, shape.clone())))
        .collect()
}

/// `no_bold` of `found` in `out`: each face with its shapes, at most [`LISTED`]; nothing of none.
pub(super) fn list(found: &[(String, String)], out: &mut Map<String, Value>) {
    if found.is_empty() {
        return;
    }
    let mut faces: Map<String, Value> = Map::new();
    for (face, shape) in found.iter().take(LISTED) {
        let shapes = faces.entry(face.clone()).or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(shapes) = shapes {
            shapes.push(Value::from(shape.as_str()));
        }
    }
    out.insert("no_bold".into(), Value::Object(faces));
    if found.len() > LISTED {
        out.insert("no_bold_total".into(), Value::from(found.len()));
    }
    out.insert("no_bold_note".into(), Value::from(NOTE));
}
