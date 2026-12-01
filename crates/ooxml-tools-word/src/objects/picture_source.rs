//! Owns: where `word_drawings insert_picture`'s bytes come from, read before the call's
//! transaction (they do not depend on the document, so a re-run does not read them again):
//! the session's image blob (`image`) or the application's catalogue asset (`asset`, its
//! text for screen readers its id's last part in words, docx-agent's), and for an SVG its
//! own size and its PNG fallback as Word draws one (docx-agent's `_svg_picture` and
//! `_fallback`: twice the SVG's size, its longer side at most 4096 px, the root's size
//! restated in pixels, drawn by `ooxml-raster` with the host's raster's faces), kept once per
//! SVG by the session.
//!
//! Must not: change the document, or decide the order the call's refusals come in (the
//! call's checks surface each where docx-agent did: [`Source`] holds them).

use super::drawings_args::{WordDrawings, FIND_ASSET};
use crate::blobs::blob;
use crate::review::{edit_refusal, needed, Editing};
use ooxml_drawingml::svg_picture::{self, looks_like_svg};
use ooxml_raster::{rasterise, Fit, FontSet, RasterOptions};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_word_edit::{EditError, SvgOriginal};
use std::sync::Arc;

/// The longest side of an SVG's fallback PNG, pixels.
pub(super) const FALLBACK_MAX_PX: f64 = 4096.0;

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
    /// `color` (refused by the call).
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
    let found = blob(blobs, handle, list)?;
    if !found.mime.starts_with("image/") {
        let message = format!("{handle} is {}, not an image", found.mime);
        let way_out = WayOut::call(list.clone());
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("image"));
    }
    Ok(Some(found.data))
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
    let png = fallback(data, (width, height), editing).map_err(refused)?;
    let original = SvgOriginal {
        data: Arc::clone(data),
        size: (width * 0.75, height * 0.75),
    };
    Ok((original, png))
}

/// An SVG's PNG fallback as Word draws one: twice the SVG's own size (`native`, px), its
/// longer side at most [`FALLBACK_MAX_PX`]; kept once per SVG where the session keeps bytes.
fn fallback(svg: &Arc<[u8]>, native: (f64, f64), editing: &Editing<'_>) -> Result<Arc<[u8]>, String> {
    let mut keyed = b"svg-fallback\0".to_vec();
    keyed.extend_from_slice(svg);
    let key = ooxml_base::sha256::sha256(&keyed);
    let kept = editing.pictures.kept;
    if let Some(found) = kept.and_then(|k| k.get(&key)) {
        return Ok(found);
    }
    let scale = (FALLBACK_MAX_PX / native.0.max(native.1).max(1.0)).min(2.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pixels = |side: f64| (side * scale).round_ties_even().max(1.0) as u32;
    let rewritten = svg_picture::with_pixel_size(svg);
    let bytes = rewritten.as_deref().unwrap_or(svg);
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| "the SVG is not UTF-8 text".to_owned())?;
    let empty = FontSet::empty();
    let options = RasterOptions {
        fit: Fit::Size(pixels(native.0), pixels(native.1)),
        ..RasterOptions::default()
    };
    let png = rasterise(text, editing.pictures.fonts.unwrap_or(&empty), &options)
        .and_then(|raster| raster.png())
        .map_err(|e| format!("the SVG could not be drawn: {e}"))?;
    let png: Arc<[u8]> = Arc::from(png);
    Ok(match kept {
        Some(kept) => kept.keep(key, png),
        None => png,
    })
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
