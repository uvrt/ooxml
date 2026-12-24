//! Owns: a deck's pictures decoded small ([`SmallMemo`]), what `check` and `render`'s facts
//! weigh the contrast of text over them with, kept across its versions under the session's
//! cache budget by a digest of each picture's bytes: an edit elsewhere decodes none again, a
//! picture replaced is another, and one that does not decode is not tried again. It holds the
//! small pixels and the digest alone, no part and no version of the deck.
//!
//! Must not: say where a picture lies or what its colours mean (`ooxml_tools_slides` does).

use ooxml_base::{Digest, DigestKey};
use ooxml_derive::{CacheBudget, Memo, Weigh};
use ooxml_raster::SmallPicture;
use ooxml_tools_slides::SmallPictures;
use std::sync::{Arc, Mutex, PoisonError};

/// What a picture's digest is made with.
const KEY: DigestKey = DigestKey::new(0x736d_616c_6c5f_7069, 0x6374_7572_655f_6b65);

/// A picture decoded small, or that it does not decode.
#[derive(Clone)]
struct Kept(Option<Arc<SmallPicture>>);

impl Weigh for Kept {
    fn weight(&self) -> usize {
        self.0.as_ref().map_or(0, |picture| picture.bytes())
    }
}

/// A deck's pictures decoded small, within a cache budget.
pub(crate) struct SmallMemo(Mutex<Memo<Digest, Kept>>);

impl SmallMemo {
    /// An empty memo reserving from `budget`.
    pub(crate) fn new(budget: Arc<dyn CacheBudget>) -> SmallMemo {
        SmallMemo(Mutex::new(Memo::new(budget)))
    }
}

impl SmallPictures for SmallMemo {
    fn small(&self, data: &[u8]) -> Option<Arc<SmallPicture>> {
        let key = Digest::of(KEY, data);
        let held = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = held().get(&key);
        if let Some(Kept(picture)) = kept {
            return picture;
        }
        // decoded outside the lock: two calls at once may both decode it, to the same pixels
        let picture = ooxml_raster::small(data).map(Arc::new);
        held().insert(key, Kept(picture.clone()));
        picture
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use ooxml_derive::Limit;

    /// A made-up 8 x 8 PNG of one grey.
    fn picture(grey: u8) -> Vec<u8> {
        let mut pixmap = tiny_skia::Pixmap::new(8, 8).unwrap();
        pixmap.fill(tiny_skia::Color::from_rgba8(grey, grey, grey, 255));
        pixmap.encode_png().unwrap()
    }

    #[test]
    fn a_picture_is_decoded_once_by_its_content_and_charged_to_the_budget() {
        let budget = Arc::new(Limit::new(1 << 20));
        let memo = SmallMemo::new(budget.clone());
        let first = memo.small(&picture(10)).unwrap();
        // the same content in other bytes: the picture kept
        assert!(Arc::ptr_eq(&first, &memo.small(&picture(10)).unwrap()));
        assert!(!Arc::ptr_eq(&first, &memo.small(&picture(20)).unwrap()));
        assert!(budget.used() >= 2 * 8 * 8 * 4, "{}", budget.used());
        // one that does not decode is kept as that
        assert!(memo.small(b"no picture").is_none());
        assert!(memo.small(b"no picture").is_none());
        let stats = memo.0.lock().unwrap().stats();
        assert_eq!((stats.entries, stats.hits, stats.misses), (3, 2, 3));
        drop(memo);
        assert_eq!(budget.used(), 0);
    }

    #[test]
    fn a_budget_it_does_not_fit_in_keeps_nothing_and_still_answers() {
        let memo = SmallMemo::new(Arc::new(Limit::new(16)));
        assert!(memo.small(&picture(10)).is_some());
        assert_eq!(memo.0.lock().unwrap().stats().entries, 0);
    }
}
