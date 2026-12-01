//! Owns: the bytes of the pictures a Markdown text names (`![alt](src)`), read before the
//! insertion's transaction as docx-agent's tool read them (`markdown/write.py`'s
//! `_read_image` with `images_from`): a `data:` URI decoded; a session's image blob by its
//! handle or its name; a remote address refused (nothing is fetched); and, new beyond
//! docx-agent 0.1 (R136), `asset:<id>`, the application's catalogue asset, and an SVG, stored
//! with its PNG fallback as `word_drawings` stores one ([`crate::objects::picture_source`]).
//!
//! Must not: change the document, or check a bitmap's format (the edit core refuses it,
//! naming the picture).

use crate::objects::picture_source::drawn;
use crate::objects::FIND_ASSET;
use crate::review::Editing;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::svg_picture::looks_like_svg;
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_word_edit::{markdown_pictures, EditError, MarkdownPicture, Pictures};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The scheme of `src` as Python's `urlsplit` reads it, lower case (`""`: none).
fn scheme(src: &str) -> String {
    let Some((head, _)) = src.split_once(':') else {
        return String::new();
    };
    let valid = head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && head
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if valid {
        head.to_ascii_lowercase()
    } else {
        String::new()
    }
}

/// `text` percent-decoded (`urllib.parse.unquote_to_bytes`).
fn unquote(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&b) = bytes.get(at) {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b, hex) {
            (b'%', Some(value)) => {
                out.push(value);
                at += 3;
            }
            _ => {
                out.push(b);
                at += 1;
            }
        }
    }
    out
}

/// Base64 read as Python's `b64decode(validate=False)` reads it: characters outside the
/// alphabet left out, the padding required.
fn base64(data: &[u8]) -> Option<Vec<u8>> {
    let value = |b: u8| -> Option<u32> {
        Some(match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a') + 26,
            b'0'..=b'9' => u32::from(b - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let first_pad = data.iter().position(|b| *b == b'=').unwrap_or(data.len());
    let (body, rest) = data.split_at(first_pad);
    let digits: Vec<u32> = body.iter().filter_map(|b| value(*b)).collect();
    let pads = rest.iter().filter(|b| **b == b'=').count();
    match digits.len() % 4 {
        1 => return None,
        2 if pads < 2 => return None,
        3 if pads < 1 => return None,
        _ => {}
    }
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let n = chunk.iter().fold(0u32, |n, d| (n << 6) | d) << (6 * (4 - chunk.len()));
        let [_, a, b, c] = n.to_be_bytes();
        out.extend([a, b, c].into_iter().take(chunk.len() - 1));
    }
    Some(out)
}

/// A refusal of the edit core's kind (`refused`), with the call as the way out.
fn refused(message: String, call: &TryCall) -> ToolError {
    crate::review::edit_refusal(EditError::Refused(message), "", call.clone())
}

/// The bytes `src` names, unchecked; `None`: the host hands over no blobs (the picture is
/// then not supported).
fn read(src: &str, editing: &Editing<'_>, call: &TryCall) -> Result<Option<Arc<[u8]>>, ToolError> {
    match scheme(src).as_str() {
        "http" | "https" | "ftp" => {
            let message = format!(
                "{} is remote: pass fetch= to read it (nothing is fetched otherwise)",
                repr_str(src)
            );
            Err(refused(message, call))
        }
        "data" => {
            let (header, payload) = src.split_once(',').unwrap_or((src, ""));
            let decoded = if header.ends_with(";base64") {
                base64(&unquote(payload))
            } else {
                Some(unquote(payload))
            };
            let shown: String = src.chars().take(40).collect();
            let decoded =
                decoded.ok_or_else(|| refused(format!("{}... is not a readable data URI", repr_str(&shown)), call))?;
            Ok(Some(Arc::from(decoded)))
        }
        "asset" => {
            let id = src.split_once(':').map_or("", |(_, id)| id);
            let Some(assets) = editing.pictures.assets else {
                let message = format!(
                    "{} names a catalogue asset, and the application configured no asset catalogue: give an image \
                     blob handle as the picture's source",
                    repr_str(src)
                );
                return Err(
                    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(call.clone())).at("markdown"),
                );
            };
            Ok(Some(assets.fetch(id, "markdown", FIND_ASSET)?.data))
        }
        _ => blob(src, editing, call),
    }
}

/// The session's image blob `src` names by its handle or its name (docx-agent's
/// `images_from`).
fn blob(src: &str, editing: &Editing<'_>, call: &TryCall) -> Result<Option<Arc<[u8]>>, ToolError> {
    let Some(blobs) = editing.blobs else { return Ok(None) };
    let listed = blobs.listed();
    let found = listed
        .iter()
        .find(|(handle, name)| src == handle || src == name)
        .and_then(|(handle, _)| blobs.blob(handle));
    match found {
        Some(found) if found.mime.starts_with("image/") => Ok(Some(found.data)),
        Some(found) => {
            let message = format!("{src} is a {} blob, not an image", found.mime);
            Err(ToolError::refusal(
                Refusal::InvalidArguments,
                message,
                WayOut::call(call.clone()),
            ))
        }
        None => {
            let images = listed.iter().filter_map(|(handle, name)| {
                let blob = blobs.blob(handle)?;
                blob.mime.starts_with("image/").then(|| format!("{handle} ({name})"))
            });
            let message = format!("no image blob {}: use a blob handle as the image source", repr_str(src));
            let way_out =
                WayOut::names(images).map_or_else(|| WayOut::call(call.clone()), |n| n.and_call(call.clone()));
            Err(ToolError::refusal(Refusal::NotFound, message, way_out))
        }
    }
}

/// The pictures `markdown` names, each source's bytes read once (an SVG's fallback drawn);
/// a source with none left out (the edit core refuses its picture as not supported).
///
/// # Errors
/// A source that cannot be read, as docx-agent refused it.
pub(super) fn pictures(markdown: &str, editing: &Editing<'_>, call: &TryCall) -> Result<Pictures, ToolError> {
    let named = markdown_pictures(markdown).map_err(|e| crate::review::edit_refusal(e, "", call.clone()))?;
    let mut out = BTreeMap::new();
    for (_, src) in named {
        if out.contains_key(&src) {
            continue;
        }
        let Some(data) = read(&src, editing, call)? else {
            continue;
        };
        let picture = if looks_like_svg(&data) {
            let (svg, png) = drawn(&data, editing, call)?;
            MarkdownPicture {
                image: png,
                svg: Some(svg),
            }
        } else {
            MarkdownPicture { image: data, svg: None }
        };
        out.insert(src, picture);
    }
    Ok(Pictures(Arc::new(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_read_as_python_reads_them() {
        assert_eq!(scheme("asset:icon/a"), "asset");
        assert_eq!(scheme("HTTP://x"), "http");
        assert_eq!(scheme("b1"), "");
        assert_eq!(scheme("1x:y"), "");
        assert_eq!(unquote("a%20b%zz"), b"a b%zz");
        assert_eq!(base64(b"aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(base64(b"aG k\n=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(base64(b"aGk"), None, "incorrect padding");
        assert_eq!(base64(b"aGVsbG8gd29ybGQ=").as_deref(), Some(&b"hello world"[..]));
    }
}
