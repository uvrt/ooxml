//! Owns: the pictures a document names by reference instead of carrying them as `data:` URIs
//! (`ooxml_scene::markup::Element::to_svg_referencing`), held across drawings
//! ([`HeldPictures`]): each picture found by its media type and equal bytes among the ones
//! held, prepared once for drawing by its caller's passes ([`Prepared`]: converted, sized,
//! a metafile's inline parts), and given an id no other picture is ever given, so a
//! document's text names the same picture the same way in every drawing (what
//! [`crate::Backdrops`] keeps a pixmap by); the document with those ids and the pictures
//! they name ([`Held`]), which usvg is handed through its `href` resolver
//! ([`crate::raster`]), with no base64 written or read.
//!
//! Must not: decide how a picture is prepared (its caller's passes do), decode a picture
//! (usvg does, as for a `data:` URI), or keep more than [`HELD_BYTES`] of pictures and
//! [`HELD`] pictures beyond the ones a drawing uses.

use crate::inline::{inline_with, Href, Metafile};
use ooxml_scene::markup::{PictureRefs, PICTURE_SCHEME};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The pictures held at most.
pub const HELD: usize = 64;

/// The bytes of pictures held at most (as read and as prepared).
pub const HELD_BYTES: usize = 256 * 1024 * 1024;

/// A picture prepared for drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// Its media type, as a `data:` URI's names it.
    pub mime: String,
    /// The bytes drawn.
    pub data: Arc<Vec<u8>>,
    /// What it is written inline as, where it is a metafile picture
    /// ([`crate::inline::inline_metafile_images`]).
    pub metafile: Option<Metafile>,
}

impl Prepared {
    /// The bytes it holds.
    fn size(&self) -> usize {
        self.data.len() + self.metafile.as_ref().map_or(0, Metafile::size)
    }

    /// The media type usvg reads in a `data:` URI naming `mime` (`type/subtype`, in lower
    /// case, without parameters; `text/plain` where there is none).
    fn usvg_mime(&self) -> String {
        let essence = self.mime.split(';').next().unwrap_or_default().trim();
        if essence
            .split_once('/')
            .is_some_and(|(t, s)| !t.is_empty() && !s.is_empty())
        {
            essence.to_ascii_lowercase()
        } else {
            "text/plain".to_owned()
        }
    }
}

/// One picture held.
#[derive(Debug)]
struct Entry {
    id: u64,
    mime: String,
    bytes: Arc<[u8]>,
    prepared: Arc<Prepared>,
}

#[derive(Debug, Default)]
struct Store {
    /// Least recently used first.
    held: Vec<Entry>,
    next: u64,
}

impl Store {
    fn bytes(&self) -> usize {
        self.held.iter().map(|e| e.bytes.len() + e.prepared.size()).sum()
    }
}

/// Pictures held across drawings, the last used kept (`Send + Sync`).
#[derive(Debug, Default)]
pub struct HeldPictures {
    store: Mutex<Store>,
}

/// A document naming its pictures by held id, and those pictures.
#[derive(Debug, Clone, Default)]
pub struct Held {
    /// The document.
    pub svg: String,
    pictures: BTreeMap<u64, Arc<Prepared>>,
}

impl HeldPictures {
    /// `svg`, which names `refs`' pictures by their place (`ooxml-picture:N`), naming each by
    /// its held id instead, with the pictures prepared by `prepare` (once for a picture
    /// held).
    pub fn hold(&self, svg: &str, refs: &PictureRefs, prepare: impl Fn(&str, &[u8]) -> Prepared) -> Held {
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let mut ids = Vec::with_capacity(refs.pictures.len());
        let mut pictures = BTreeMap::new();
        for (mime, bytes) in &refs.pictures {
            let found = store
                .held
                .iter()
                .position(|e| e.mime == *mime && (Arc::ptr_eq(&e.bytes, bytes) || e.bytes[..] == bytes[..]));
            let entry = match found {
                Some(at) => store.held.remove(at),
                None => {
                    store.next += 1;
                    Entry {
                        id: store.next,
                        mime: mime.clone(),
                        bytes: Arc::clone(bytes),
                        prepared: Arc::new(prepare(mime, bytes)),
                    }
                }
            };
            ids.push(entry.id);
            pictures.insert(entry.id, Arc::clone(&entry.prepared));
            store.held.push(entry);
        }
        // the ones this drawing uses are its own to keep while it draws
        while store.held.len() > HELD || (store.held.len() > 1 && store.bytes() > HELD_BYTES) {
            store.held.remove(0);
        }
        drop(store);
        Held {
            svg: renamed(svg, &ids),
            pictures,
        }
    }
}

impl Held {
    /// The picture `href` names (`ooxml-picture:N`): its media type as usvg reads it and its
    /// bytes.
    pub(crate) fn get(&self, href: &str) -> Option<(String, Arc<Vec<u8>>)> {
        let id = href.strip_prefix(PICTURE_SCHEME)?.parse::<u64>().ok()?;
        let prepared = self.pictures.get(&id)?;
        Some((prepared.usvg_mime(), Arc::clone(&prepared.data)))
    }

    /// The document with every metafile picture written inline, held or a `data:` URI
    /// ([`crate::inline::inline_metafile_images`]).
    pub fn inline_metafiles(&mut self) {
        let inlined = inline_with(&self.svg, |href| match href {
            Href::Data(payload) => crate::inline::inline_parts(payload),
            Href::Reference(id) => self.pictures.get(&id)?.metafile.as_ref().map(Metafile::parts),
        });
        if let Cow::Owned(svg) = inlined {
            self.svg = svg;
        }
    }
}

/// `svg` with each `ooxml-picture:N` naming `ids[N]` instead.
fn renamed(svg: &str, ids: &[u64]) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find(PICTURE_SCHEME) {
        let (before, after) = rest.split_at(at + PICTURE_SCHEME.len());
        out.push_str(before);
        let length = after.bytes().take_while(u8::is_ascii_digit).count();
        let (digits, tail) = after.split_at(length);
        match digits.parse::<usize>().ok().and_then(|place| ids.get(place)) {
            Some(id) => out.push_str(&id.to_string()),
            None => out.push_str(digits),
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(mime: &str, data: &[u8]) -> Prepared {
        Prepared {
            mime: mime.to_owned(),
            data: Arc::new(data.to_vec()),
            metafile: None,
        }
    }

    /// Equal bytes read again are the picture held, under its id; other bytes get a new one.
    #[test]
    fn equal_bytes_are_named_alike_across_drawings() {
        let held = HeldPictures::default();
        let first = PictureRefs {
            pictures: vec![("image/png".into(), Arc::from(&b"one"[..]))],
        };
        let again = PictureRefs {
            pictures: vec![
                ("image/png".into(), Arc::from(&b"two"[..])),
                ("image/png".into(), Arc::from(&b"one"[..])),
            ],
        };
        let a = held.hold(r#"<image href="ooxml-picture:0"/>"#, &first, plain);
        let b = held.hold(
            r#"<image href="ooxml-picture:0"/><image href="ooxml-picture:1"/>"#,
            &again,
            plain,
        );
        assert_eq!(a.svg, r#"<image href="ooxml-picture:1"/>"#);
        assert_eq!(
            b.svg,
            r#"<image href="ooxml-picture:2"/><image href="ooxml-picture:1"/>"#
        );
        assert_eq!(
            b.get("ooxml-picture:1").map(|(m, d)| (m, d.to_vec())),
            Some(("image/png".into(), b"one".to_vec()))
        );
    }

    /// An id is never given again, though the picture it named is no longer held.
    #[test]
    fn an_id_is_never_given_again() {
        let held = HeldPictures::default();
        let mut seen = std::collections::BTreeSet::new();
        for k in 0..(HELD + 8) {
            let refs = PictureRefs {
                pictures: vec![("image/png".into(), Arc::from(k.to_string().as_bytes()))],
            };
            let drawn = held.hold("ooxml-picture:0", &refs, plain);
            assert!(seen.insert(drawn.svg));
        }
        let refs = PictureRefs {
            pictures: vec![("image/png".into(), Arc::from(&b"0"[..]))],
        };
        assert!(seen.insert(held.hold("ooxml-picture:0", &refs, plain).svg));
    }

    /// usvg reads a media type's essence in lower case.
    #[test]
    fn the_media_type_is_read_as_usvg_reads_it() {
        assert_eq!(plain("Image/PNG; x=1", b"").usvg_mime(), "image/png");
        assert_eq!(plain("png", b"").usvg_mime(), "text/plain");
    }
}
