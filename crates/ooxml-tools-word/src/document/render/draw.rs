//! Owns: a version's pages drawn as PNG for `render` -- the version laid out by the host's
//! page engine (from the version it laid out last), each page's SVG at the width asked
//! (docx2svg's `render_page`), the faces the pages draw handed to a raster made for them
//! (docx2svg's `convert_docx_to_png`), the pages the store does not hold rasterised at once
//! on scoped threads, and each image kept in the store for the next call; the layout's
//! coverage and why it was laid out whole, as the reply says them.
//!
//! Must not: hold the engine's lock while rasterising, or keep anything but in the store.

use super::{page_key, ImageKey};
use crate::{LayoutLimit, NotLaid, Owned, WordLayout};
use ooxml_base::Cancel;
use ooxml_tools::{Failure, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_shared::images::PictureNotes;
use ooxml_word_model::docx::Docx;
use ooxml_word_pages::png::{sized::sized, PageRaster};
use ooxml_word_pages::{DiskFonts, LaidVersion};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// What a call draws pages with: the host's raster (the system's fonts and font folders)
/// and the session's store of the document's images.
#[derive(Clone, Copy)]
pub struct Drawing<'a> {
    /// The faces pages are drawn with beside each document's own.
    pub raster: &'a PageRaster,
    /// The document's images kept between calls.
    pub images: &'a super::PageImages,
    /// The host's budgets of images, as they stand when the call starts (empty: none).
    pub budgets: &'a [ooxml_tools::ImageBudget],
}

impl std::fmt::Debug for Drawing<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Drawing")
            .field("budgets", &self.budgets)
            .finish_non_exhaustive()
    }
}

/// One page drawn.
#[derive(Debug, Clone)]
pub(super) struct Drawn {
    /// Its 1-based number.
    pub page: usize,
    /// Its PNG.
    pub png: Arc<[u8]>,
    /// Its pixel size.
    pub width: i64,
    /// Its pixel height.
    pub height: i64,
    /// Whether the store held it.
    pub cached: bool,
    /// What the store keeps it by.
    pub key: ImageKey,
}

/// `save_document` and `word_read`'s way out of a version the page engine does not lay out,
/// `who` (`render`, the live view) named as what does not draw it.
fn not_supported(who: &str, doc: &str, why: &NotLaid) -> ToolError {
    let call = TryCall {
        tool: "word_read".to_owned(),
        arguments: json!({"doc": doc}).as_object().cloned().unwrap_or_default(),
        fill: Vec::new(),
    };
    if let Some(what) = why.unlaid() {
        return ToolError::not_supported(&format!("{who}: {what}"), WayOut::call(call));
    }
    ToolError::refusal(
        Refusal::Refused,
        format!(
            "{who} does not draw this document yet ({why}): read it as text (word_read), or save it \
             (save_document) and open it in Word"
        ),
        WayOut::call(call),
    )
}

/// The version `reading` laid out by `layout` within the call's layout limit.
///
/// # Errors
/// As [`laid_to_draw`]'s, `render` named.
pub(super) fn laid(
    layout: &dyn WordLayout,
    owned: &Owned<'_>,
    reading: &Arc<Docx>,
    doc: &str,
    cancel: &dyn Cancel,
) -> Result<Arc<LaidVersion>, ToolError> {
    laid_to_draw("render", layout, owned.layout_limit, (reading, doc), cancel)
}

/// The version `reading` (of the document `doc`) laid out by `layout` to draw its pages,
/// within `limit` (the call's limit on laying out; `None`: as long as `cancel` lets it run):
/// what `render` and the session's live view draw from.
///
/// # Errors
/// `refused` where the engine does not lay it out yet (naming why and `who` does not draw
/// it, the way out a read or a save); `timeout` past the limit or when the call is stopped.
pub fn laid_to_draw(
    who: &str,
    layout: &dyn WordLayout,
    limit: Option<LayoutLimit<'_>>,
    (reading, doc): (&Arc<Docx>, &str),
    cancel: &dyn Cancel,
) -> Result<Arc<LaidVersion>, ToolError> {
    let stop = limit.map_or(cancel, |limit| limit.cancel);
    match layout.laid(reading, stop) {
        Ok(laid) => Ok(laid),
        Err(NotLaid::Stopped) => {
            cancel
                .check()
                .map_err(|_| ToolError::failure(Failure::Timeout, "the call was stopped"))?;
            let seconds = limit.map_or(0.0, |l| l.timeout.as_secs_f64());
            Err(ToolError::failure(
                Failure::Timeout,
                format!("laying the document out took longer than its {seconds:.0} s limit"),
            ))
        }
        Err(why) => Err(not_supported(who, doc, &why)),
    }
}

/// Pages `pages` (1-based, each one the version has) of `version` drawn `width` pixels
/// wide; `notes` says of a page what is not drawn as Word draws it yet.
///
/// # Errors
/// `internal` where a page's SVG cannot be sized or drawn.
pub(super) fn draw(
    layout: &dyn WordLayout,
    version: &LaidVersion,
    drawing: Drawing<'_>,
    (pages, width): (&[usize], i64),
    notes: &mut Vec<String>,
) -> Result<Vec<Drawn>, ToolError> {
    let indexes: Vec<usize> = pages.iter().map(|p| p - 1).collect();
    let (svgs, faces) = {
        let mut engine = ooxml_word_pages::lock_engine(layout.engine());
        let mut svgs = Vec::with_capacity(pages.len());
        for (&page, &index) in pages.iter().zip(&indexes) {
            let internal = || ToolError::internal(format!("page {page} could not be drawn"), "render.draw");
            let (svg, missing) = engine.page_svg(version, index).ok_or_else(internal)?;
            let frame = engine.paint(version, index).ok_or_else(internal)?.geometry.frame;
            let (svg, height) = sized(&svg, &frame, width).ok_or_else(internal)?;
            if !missing.is_empty() {
                let mut reasons = missing;
                reasons.dedup();
                notes.push(format!(
                    "page {page}: drawn, but not yet as Word draws it ({})",
                    reasons.join(", ")
                ));
            }
            svgs.push((svg, height));
        }
        (svgs, engine.raster_faces(version, &indexes))
    };
    let faces_key = faces.key();
    let raster = drawing
        .images
        .raster(faces_key, || drawing.raster.for_faces(&DiskFonts, &faces));
    let mut out: Vec<Drawn> = Vec::with_capacity(pages.len());
    let mut said: Vec<(usize, PictureNotes)> = Vec::new();
    for (&page, (svg, height)) in pages.iter().zip(&svgs) {
        let key = page_key(svg, width, faces_key);
        let held = drawing.images.get_noted(&key);
        if let Some((_, page_notes)) = &held {
            said.push((page, Arc::clone(page_notes)));
        }
        out.push(Drawn {
            page,
            cached: held.is_some(),
            png: held.map_or_else(|| Arc::from(Vec::new()), |(png, _)| png),
            width,
            height: *height,
            key,
        });
    }
    let wanted: Vec<&str> = svgs
        .iter()
        .zip(&out)
        .filter(|(_, d)| !d.cached)
        .map(|((svg, _), _)| svg.as_str())
        .collect();
    let mut drawn = raster.drawn_all(&wanted).into_iter();
    for page in out.iter_mut().filter(|d| !d.cached) {
        let made = drawn
            .next()
            .unwrap_or_else(|| Err("the rasteriser gave no image".to_owned()))
            .map_err(|e| ToolError::internal(format!("page {} could not be drawn: {e}", page.page), "render.raster"))?;
        let png: Arc<[u8]> = Arc::from(made.png);
        let page_notes: PictureNotes = Arc::from(picture_notes(version, &made.notes));
        drawing
            .images
            .put_noted(page.key, Arc::clone(&png), Arc::clone(&page_notes));
        said.push((page.page, page_notes));
        page.png = png;
    }
    said.sort_by_key(|(page, _)| *page);
    for (page, page_notes) in said {
        notes.extend(
            page_notes
                .iter()
                .map(|(code, said)| format!("{code}: page {page}, {said}")),
        );
    }
    Ok(out)
}

/// The warnings `notes` (a page's pictures its decode budgets reduced or left out) say, each
/// its code (`picture-reduced` or `picture-refused`) and the rest but the page: the picture's
/// media parts in `version`'s package, and what happened and why.
fn picture_notes(version: &LaidVersion, notes: &[ooxml_raster::PictureNote]) -> Vec<(String, String)> {
    if notes.is_empty() {
        return Vec::new();
    }
    let parts = version.pictures().map_or_else(
        || vec![Vec::new(); notes.len()],
        |pictures| {
            let package = pictures.package();
            let media = package
                .part_names()
                .into_iter()
                .filter(|name| name.contains("/media/"))
                .filter_map(|name| Some((name.clone(), package.read(&name).ok()??)));
            ooxml_raster::parts_of(notes, media)
        },
    );
    said(notes, parts)
}

/// `notes` as [`picture_notes`] says them, each picture named by its `parts`.
fn said(notes: &[ooxml_raster::PictureNote], parts: Vec<Vec<String>>) -> Vec<(String, String)> {
    notes
        .iter()
        .zip(parts)
        .map(|(note, parts)| {
            let code = match note.outcome {
                ooxml_raster::Outcome::Reduced { .. } => "picture-reduced",
                ooxml_raster::Outcome::Refused(_) => "picture-refused",
            };
            let named = if parts.is_empty() {
                "a picture".to_owned()
            } else {
                parts.join(", ")
            };
            (code.to_owned(), format!("{named}: {}", note.message))
        })
        .collect()
}

/// Why `version` was laid out whole although the version before was laid out, in the tool's
/// ids (docx-agent's `relaid_facts`): `reason`, `at` (the block's id, else `p:` and its
/// paragraph id, else the path) and `part`; `None` where it was laid out from the version
/// before where the edit reached, or without one.
pub(super) fn relaid(version: &LaidVersion) -> Option<Value> {
    let cause = version.relaid_cause()?;
    let mut out = Map::new();
    out.insert("reason".into(), Value::from(cause.reason));
    if let Some(path) = &cause.at {
        let at = version
            .id_of(path)
            .or_else(|| cause.para_id.as_ref().map(|id| format!("p:{}", id.to_uppercase())))
            .unwrap_or_else(|| path.clone());
        out.insert("at".into(), Value::from(at));
    }
    if let Some(part) = &cause.part {
        out.insert("part".into(), Value::from(part.as_str()));
    }
    Some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_raster::{Outcome, PictureNote, Refusal};

    /// A picture its budgets reduced or refused is said with its code, its parts (or "a
    /// picture" where none holds its bytes) and what happened.
    #[test]
    fn a_picture_note_is_said_with_its_code_and_parts() {
        let note = |outcome| PictureNote {
            mime: "image/png".to_owned(),
            digest: 7,
            width: 70_000,
            height: 10,
            outcome,
            message: "why".to_owned(),
        };
        let notes = [
            note(Outcome::Refused(Refusal::Side)),
            note(Outcome::Reduced {
                width: 35_000,
                height: 5,
            }),
        ];
        let parts = vec![
            vec!["/word/media/image1.png".to_owned(), "/word/media/image2.png".to_owned()],
            Vec::new(),
        ];
        assert_eq!(
            said(&notes, parts),
            [
                (
                    "picture-refused".to_owned(),
                    "/word/media/image1.png, /word/media/image2.png: why".to_owned()
                ),
                ("picture-reduced".to_owned(), "a picture: why".to_owned()),
            ]
        );
    }
}
