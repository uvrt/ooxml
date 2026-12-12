//! The content key an export's cache file is found by.

use crate::format::FORMAT_VERSION;
use crate::limits::check;
use crate::{DataError, Limits};

/// The key of an export's cache file: the BLAKE3 hash of the importer's recipe (what it
/// reads the bytes with: delimiter, header row, types; two recipes never share a file)
/// and of the export's bytes, with the cache's format version.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContentKey {
    hash: blake3::Hash,
}

impl ContentKey {
    /// The key's file stem: the hash in hex and the format version, `<hex>-f<version>`.
    #[must_use]
    pub fn stem(&self) -> String {
        format!("{}-f{FORMAT_VERSION}", self.hash.to_hex())
    }

    /// The key whose [`ContentKey::hex`] is `hex`, if it is one.
    pub(crate) fn from_hex(hex: &str) -> Option<Self> {
        blake3::Hash::from_hex(hex).ok().map(|hash| Self { hash })
    }

    /// The hash in hex, as a store's metadata keeps it.
    #[must_use]
    pub fn hex(&self) -> String {
        self.hash.to_hex().to_string()
    }
}

/// Hashes an export as it is read, into its [`ContentKey`]; refuses an export longer than
/// `max_export_bytes`.
#[derive(Debug, Clone)]
pub struct ContentHasher {
    hasher: blake3::Hasher,
    read: u64,
    max: u64,
}

impl ContentHasher {
    /// A hasher of an export read with `recipe` (the importer's settings, written so that
    /// equal settings give equal text).
    #[must_use]
    pub fn new(recipe: &str, limits: &Limits) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"ooxml-data export\0");
        hasher.update(&(recipe.len() as u64).to_le_bytes());
        hasher.update(recipe.as_bytes());
        Self {
            hasher,
            read: 0,
            max: limits.max_export_bytes,
        }
    }

    /// The next bytes of the export.
    ///
    /// # Errors
    /// The export is longer than `max_export_bytes`.
    pub fn update(&mut self, bytes: &[u8]) -> Result<(), DataError> {
        self.read = self.read.saturating_add(bytes.len() as u64);
        check("max_export_bytes", self.max, self.read)?;
        self.hasher.update(bytes);
        Ok(())
    }

    /// The export's bytes hashed so far.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.read
    }

    /// The export's key.
    #[must_use]
    pub fn finish(&self) -> ContentKey {
        ContentKey {
            hash: self.hasher.finalize(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(recipe: &str, parts: &[&[u8]]) -> ContentKey {
        let mut hasher = ContentHasher::new(recipe, &Limits::default());
        for part in parts {
            hasher.update(part).unwrap();
        }
        hasher.finish()
    }

    #[test]
    fn equal_bytes_in_any_pieces_give_one_key() {
        assert_eq!(key("csv", &[b"a,b\n1,2\n"]), key("csv", &[b"a,b", b"\n1,2\n"]));
    }

    #[test]
    fn the_recipe_and_the_bytes_both_count() {
        assert_ne!(key("csv", &[b"a"]), key("tsv", &[b"a"]));
        assert_ne!(key("csv", &[b"a"]), key("csv", &[b"b"]));
        // The recipe's length is hashed: its end cannot move into the bytes.
        assert_ne!(key("ab", &[b"c"]), key("a", &[b"bc"]));
    }

    #[test]
    fn the_stem_names_the_format() {
        let stem = key("csv", &[b"a"]).stem();
        assert!(stem.ends_with(&format!("-f{FORMAT_VERSION}")));
        assert_eq!(stem.len(), 64 + 2 + FORMAT_VERSION.to_string().len());
    }

    #[test]
    fn an_export_past_the_limit_is_refused_by_name() {
        let limits = Limits {
            max_export_bytes: 4,
            ..Limits::default()
        };
        let mut hasher = ContentHasher::new("csv", &limits);
        hasher.update(b"abcd").unwrap();
        let err = hasher.update(b"e").unwrap_err();
        assert!(matches!(
            err,
            DataError::Limit {
                limit: "max_export_bytes",
                max: 4,
                found: 5,
                ..
            }
        ));
    }
}
