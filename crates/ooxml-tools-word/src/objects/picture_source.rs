//! Owns: where `word_drawings insert_picture`'s bytes come from, read before the call's
//! transaction (they do not depend on the document, so a re-run does not read them again):
//! the session's image blob (`image`) or the application's catalogue asset (`asset`, its
//! text for screen readers its id's last part in words, docx-agent's), and for an SVG its
//! own size and its PNG fallback as Word draws one (docx-agent's `_svg_picture` and
//! `_fallback`: twice the SVG's size, drawn by `ooxml_tools_pictures::fallback`).
//!
//! Must not: change the document, or decide the order the call's refusals come in (the
//! call's checks surface each where docx-agent did: [`Source`] holds them).

use super::drawings_args::{WordDrawings, FIND_ASSET};
use crate::review::{edit_refusal, needed, Editing};
use ooxml_drawingml::svg_picture::{self, looks_like_svg};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_pictures::{fallback, fallback_pixels, image_blob};
use ooxml_word_edit::{EditError, SvgOriginal};
use std::sync::Arc;

/// How much larger than its own size Word draws an SVG's fallback.
const FALLBACK_SCALE: f64 = 2.0;

/// A picture's bytes as the call names them.
#[derive(Debug, Clone)]
pub(super) struct Source {
    /// The bytes inserted: a bitmap, or an SVG's PNG fallback.
    pub data: Arc<[u8]>,
    /// The text for screen readers an asset gives where the call gives none.
    pub alt_text: Option<String>,
    /// Whether the bytes given are an SVG.
    pub is_svg: bool,
    /// An SVG's original and size, or why it is refused; `None`: a bitmap, or an SVG with a
    /// `color` (tinted in the call's transaction, where the document's theme is read:
    /// `data` is then the SVG given).
    pub svg: Option<Result<SvgOriginal, ToolError>>,
}

/// An asset's text for screen readers: its id's last part, in words (docx-agent's).
fn alt_of(asset: &str) -> String {
    let last = asset.rsplit('/').next().unwrap_or(asset);
    let words: Vec<&str> = last
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        asset.to_owned()
    } else {
        words.join(" ")
    }
}

/// The bytes of the image blob `image` names, refused when it is not an image; `None`: the
/// host hands over no blobs.
fn image_bytes(args: &WordDrawings, editing: &Editing<'_>, list: &TryCall) -> Result<Option<Arc<[u8]>>, ToolError> {
    let Some(blobs) = editing.blobs else { return Ok(None) };
    let Some(handle) = args.image.as_deref() else {
        return Err(needed("image", "", list.clone()));
    };
    image_blob(blobs, handle, list).map(Some)
}

/// The picture's bytes from the asset or the blob the call names, an SVG's fallback drawn;
/// `Ok(None)`: the host hands over no blobs (and no asset is named).
pub(super) fn source(args: &WordDrawings, editing: &Editing<'_>, list: &TryCall) -> Result<Option<Source>, ToolError> {
    let (data, alt_text) = match args.asset.as_deref() {
        Some(asset) => {
            if args.image.is_some() {
                let way_out = WayOut::call(list.clone());
                let message = "give image or asset, not both";
                return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("asset"));
            }
            let Some(assets) = editing.pictures.assets else {
                let what = "word_drawings insert_picture asset without the application's catalogue";
                return Err(ToolError::not_supported(what, WayOut::call(list.clone())).at("asset"));
            };
            (assets.fetch(asset, "asset", FIND_ASSET)?.data, Some(alt_of(asset)))
        }
        None => match image_bytes(args, editing, list)? {
            Some(data) => (data, None),
            None => return Ok(None),
        },
    };
    let is_svg = looks_like_svg(&data);
    let (data, svg) = match (is_svg && args.color.is_none()).then(|| drawn(&data, editing, list)) {
        Some(Ok((original, png))) => (png, Some(Ok(original))),
        Some(Err(error)) => (data, Some(Err(error))),
        None => (data, None),
    };
    Ok(Some(Source {
        data,
        alt_text,
        is_svg,
        svg,
    }))
}

/// An SVG read as untrusted data -- its bytes and its own size in points -- and its PNG
/// fallback.
pub(crate) fn drawn(
    data: &Arc<[u8]>,
    editing: &Editing<'_>,
    list: &TryCall,
) -> Result<(SvgOriginal, Arc<[u8]>), ToolError> {
    let refused = |message: String| edit_refusal(EditError::Refused(message), "", list.clone());
    let (width, height) = svg_picture::check(data).map_err(|e| refused(e.0))?;
    let pixels = fallback_pixels((width, height), FALLBACK_SCALE);
    let png = fallback(data, pixels, &editing.pictures).map_err(refused)?;
    let original = SvgOriginal {
        data: Arc::clone(data),
        size: (width * 0.75, height * 0.75),
    };
    Ok((original, png))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assets_text_is_its_ids_last_part_in_words() {
        assert_eq!(alt_of("icon/alert-circle"), "alert circle");
        assert_eq!(alt_of("logo_main"), "logo main");
        assert_eq!(alt_of("x/--"), "x/--");
    }
}
