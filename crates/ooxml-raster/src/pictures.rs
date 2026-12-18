//! Owns: the pictures a document names by reference instead of carrying them as `data:` URIs
//! (`ooxml_scene::markup::Element::to_svg_referencing`), held across drawings
//! ([`HeldPictures`]): each picture found by its media type and equal bytes among the ones
//! held, prepared once for drawing by its caller's passes ([`Prepared`]: converted, sized,
//! a metafile's inline parts), and given an id no other picture is ever given, so a
//! document's text names the same picture the same way in every drawing (what
//! [`crate::Backdrops`] keeps a pixmap by); the document with those ids and the pictures
//! they name ([`Held`]), which usvg is handed through its `href` resolver
//! ([`crate::raster`]), with no base64 written or read; and, for a drawing that halves its
//! pictures ([`crate::PictureScaling::Halved`]), each picture's halved levels, made once and
//! kept with it ([`crate::scaling`]), named `ooxml-picture:N.L` (`L` halvings).
//!
//! Every picture held is charged to `ooxml_base::held::DECK_PICTURES` while it lives (its
//! bytes as read and as prepared here, its levels as they are made).
//!
//! Must not: decide how a picture is prepared (its caller's passes do), decode a picture
//! except to halve it (usvg does, as for a `data:` URI), or keep more than its bound in bytes
//! ([`HeldPictures::new`], [`PICTURE_CACHE_BYTES`] by default) of pictures and their levels
//! and [`HELD`] pictures beyond the ones a drawing uses.

use crate::inline::{inline_with, Href, Metafile};
use crate::scaling::Levels;
use ooxml_base::held::{Charge, DECK_PICTURES};
use ooxml_scene::markup::{PictureRefs, PICTURE_SCHEME};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The pictures held at most.
pub const HELD: usize = 64;

/// The bytes of pictures a [`HeldPictures`] holds at most by default (as read, as prepared and
/// their levels): 64 MiB, ooxml-edit's `Limits.picture_cache_bytes` default (round 70, A1). The
/// pictures of a 1280 px drawing take about 3 MB each with their levels.
pub const PICTURE_CACHE_BYTES: usize = 64 * 1024 * 1024;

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

/// A picture prepared, and the halved levels made of it.
#[derive(Debug)]
pub(crate) struct Picture {
    pub(crate) prepared: Prepared,
    pub(crate) levels: Levels,
    /// The bytes it was held as, before its preparation: what a note names it by
    /// ([`crate::budget::picture_digest`]).
    pub(crate) source: Arc<[u8]>,
    /// Its source and prepared bytes, charged while it lives (its levels charge their own).
    _charge: Charge,
}

impl Picture {
    fn new(prepared: Prepared, source: Arc<[u8]>) -> Picture {
        let charge = Charge::new(&DECK_PICTURES, prepared.size() + source.len());
        Picture {
            prepared,
            levels: Levels::default(),
            source,
            _charge: charge,
        }
    }

    /// The bytes it holds: as read, as prepared and its levels.
    fn size(&self) -> usize {
        self.source.len() + self.prepared.size() + self.levels.size()
    }
}

/// One picture held.
#[derive(Debug)]
struct Entry {
    id: u64,
    mime: String,
    bytes: Arc<[u8]>,
    picture: Arc<Picture>,
}

#[derive(Debug, Default)]
struct Store {
    /// Least recently used first.
    held: Vec<Entry>,
    next: u64,
}

impl Store {
    /// The bytes its pictures hold (`bytes` is each one's source).
    fn bytes(&self) -> usize {
        self.held.iter().map(|e| e.picture.size()).sum()
    }
}

/// Pictures held across drawings, the last used kept within a bound in bytes (`Send + Sync`).
/// Its owner (a host's raster) drops them with it.
#[derive(Debug)]
pub struct HeldPictures {
    store: Mutex<Store>,
    bound: usize,
}

impl Default for HeldPictures {
    fn default() -> HeldPictures {
        HeldPictures::new(PICTURE_CACHE_BYTES)
    }
}

/// A document naming its pictures by held id, and those pictures.
#[derive(Debug, Clone, Default)]
pub struct Held {
    /// The document.
    pub svg: String,
    pub(crate) pictures: BTreeMap<u64, Arc<Picture>>,
}

impl HeldPictures {
    /// Pictures held within `bound` bytes (as read, as prepared and their levels): the least
    /// recently used let go first, the ones the drawing at hand uses never kept from it.
    #[must_use]
    pub fn new(bound: usize) -> HeldPictures {
        HeldPictures {
            store: Mutex::default(),
            bound,
        }
    }

    /// The bound it keeps within, in bytes.
    #[must_use]
    pub fn bound(&self) -> usize {
        self.bound
    }

    /// The pictures it holds, and their bytes.
    #[must_use]
    pub fn held(&self) -> (usize, usize) {
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        (store.held.len(), store.bytes())
    }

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
                        picture: Arc::new(Picture::new(prepare(mime, bytes), Arc::clone(bytes))),
                    }
                }
            };
            ids.push(entry.id);
            pictures.insert(entry.id, Arc::clone(&entry.picture));
            store.held.push(entry);
        }
        // the ones this drawing uses are its own to keep while it draws
        while store.held.len() > HELD || (store.held.len() > 1 && store.bytes() > self.bound) {
            store.held.remove(0);
        }
        drop(store);
        Held {
            svg: renamed(svg, &ids),
            pictures,
        }
    }
}

impl HeldPictures {
    /// [`HeldPictures::hold`] for a document that writes its pictures as `data:` URIs: each
    /// `href` holding a base64 `data:image/...` named by reference instead, as
    /// [`ooxml_scene::markup::Element::to_svg_referencing`] would have named it.
    pub fn hold_written(&self, svg: &str, prepare: impl Fn(&str, &[u8]) -> Prepared) -> Held {
        let mut refs = PictureRefs::default();
        let mut out = String::with_capacity(svg.len().min(1 << 16));
        let mut rest = svg;
        while let Some(at) = rest.find("href=") {
            let (before, after) = rest.split_at(at + "href=".len());
            out.push_str(before);
            rest = after;
            let Some(quote) = rest.chars().next().filter(|q| matches!(q, '"' | '\'')) else {
                continue;
            };
            let value = &rest[1..];
            let Some(end) = value.find(quote) else { continue };
            let lifted = value[..end]
                .strip_prefix("data:")
                .and_then(|uri| uri.split_once(";base64,"))
                .filter(|(mime, _)| mime.starts_with("image/"))
                .and_then(|(mime, text)| Some((mime, ooxml_base::base64::decode(text)?)));
            let Some((mime, bytes)) = lifted else { continue };
            let place = refs
                .pictures
                .iter()
                .position(|(m, b)| m == mime && b[..] == bytes[..])
                .unwrap_or_else(|| {
                    refs.pictures.push((mime.to_owned(), Arc::from(bytes)));
                    refs.pictures.len() - 1
                });
            out.push(quote);
            out.push_str(PICTURE_SCHEME);
            out.push_str(&place.to_string());
            out.push(quote);
            rest = &value[end + 1..];
        }
        out.push_str(rest);
        self.hold(&out, &refs, prepare)
    }
}

/// A held picture as an `href` names it.
pub(crate) struct HeldImage<'h> {
    /// Its media type as usvg reads it.
    pub mime: String,
    /// Its bytes.
    pub data: &'h Arc<Vec<u8>>,
    /// The halvings its `href` asks for ([`crate::scaling`]).
    pub level: u8,
    /// Its levels.
    pub levels: &'h Levels,
    /// The bytes it was held as ([`Picture::source`]).
    pub source: &'h [u8],
}

impl Held {
    /// The picture `href` names (`ooxml-picture:N`, or `ooxml-picture:N.L` for its level
    /// halved `L` times).
    pub(crate) fn get(&self, href: &str) -> Option<HeldImage<'_>> {
        let name = href.strip_prefix(PICTURE_SCHEME)?;
        let (id, level) = match name.split_once('.') {
            Some((id, level)) => (id, level.parse::<u8>().ok()?),
            None => (name, 0),
        };
        let picture = self.pictures.get(&id.parse::<u64>().ok()?)?;
        Some(HeldImage {
            mime: picture.prepared.usvg_mime(),
            data: &picture.prepared.data,
            level,
            levels: &picture.levels,
            source: &picture.source,
        })
    }

    /// The document with every metafile picture written inline, held or a `data:` URI
    /// ([`crate::inline::inline_metafile_images`]).
    pub fn inline_metafiles(&mut self) {
        let inlined = inline_with(&self.svg, |href| match href {
            Href::Data(payload) => crate::inline::inline_parts(payload),
            Href::Reference(id) => self.pictures.get(&id)?.prepared.metafile.as_ref().map(Metafile::parts),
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
            b.get("ooxml-picture:1").map(|image| (image.mime, image.data.to_vec())),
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

    /// Past its bound in bytes the least recently used pictures are let go (the ones the
    /// drawing at hand uses kept for it), and their bytes go with them.
    #[test]
    fn it_evicts_at_its_byte_limit() {
        let picture = |k: u8| PictureRefs {
            pictures: vec![("image/png".into(), Arc::from(vec![k; 100]))],
        };
        // each picture: 100 bytes read and 100 prepared (`plain` hands its bytes over)
        let held = HeldPictures::new(450);
        assert_eq!(held.bound(), 450);
        let first = held.hold("ooxml-picture:0", &picture(1), plain);
        held.hold("ooxml-picture:0", &picture(2), plain);
        assert_eq!(held.held(), (2, 400));
        held.hold("ooxml-picture:0", &picture(3), plain);
        assert_eq!(held.held(), (2, 400), "the oldest let go");
        // the one let go is held anew, under a new id
        let again = held.hold("ooxml-picture:0", &picture(1), plain);
        assert_ne!(again.svg, first.svg);
        // a drawing larger than the bound keeps its own pictures while it draws
        let both = PictureRefs {
            pictures: [4, 5, 6]
                .map(|k| ("image/png".into(), Arc::from(vec![k; 100])))
                .to_vec(),
        };
        let drawing = held.hold("", &both, plain);
        assert_eq!(drawing.pictures.len(), 3);
        assert_eq!(held.held(), (2, 400));
        drop(held);
        assert_eq!(drawing.pictures.len(), 3, "a drawing's pictures live as long as it");
    }

    /// Pictures written as `data:` URIs are held as the same pictures named by reference.
    #[test]
    fn written_pictures_are_held_by_reference() {
        let held = HeldPictures::default();
        let one = ooxml_base::base64::encode(b"one");
        let svg = format!(
            r#"<image href="data:image/png;base64,{one}"/><image href='data:image/png;base64,{one}'/><a href="x"/>"#
        );
        let written = held.hold_written(&svg, plain);
        assert_eq!(
            written.svg,
            r#"<image href="ooxml-picture:1"/><image href='ooxml-picture:1'/><a href="x"/>"#
        );
        let refs = PictureRefs {
            pictures: vec![("image/png".into(), Arc::from(&b"one"[..]))],
        };
        assert_eq!(held.hold("ooxml-picture:0", &refs, plain).svg, "ooxml-picture:1");
    }

    /// usvg reads a media type's essence in lower case.
    #[test]
    fn the_media_type_is_read_as_usvg_reads_it() {
        assert_eq!(plain("Image/PNG; x=1", b"").usvg_mime(), "image/png");
        assert_eq!(plain("png", b"").usvg_mime(), "text/plain");
    }
}
