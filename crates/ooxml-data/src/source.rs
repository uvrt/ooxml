//! Owns: an export's stores found by a key its application holds for the registered file
//! ([`SourceKey`]), without reading the file: a source manifest per key in the cache
//! directory (`<sha256>-f<version>.src`) mapping each member and recipe to the content key
//! of the store built from it ([`CacheDir::open_by_source`], [`CacheDir::remember_source`]),
//! and what the build learnt of the file (a zip or not; each member's format).
//!
//! The key is trusted, never checked: it names the file's bytes as the application hashed
//! them (the file at its path as given: a `.zst` or a zip is keyed as that file), and a
//! wrong key opens the stores recorded under that key. A recipe carries the import rules'
//! version, so stores built under older rules are not found.
//!
//! The manifest is written whole and renamed into place under its own lock, like a store,
//! so a reader never sees half of one; a manifest that cannot be read finds nothing.
//!
//! Must not: read the registered file.

use crate::format::FORMAT_VERSION;
use crate::{CacheDir, ContentKey, DataError, Format, Import, Imported};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::PathBuf;

/// The SHA-256 digest an application holds for a registered file's bytes, in lowercase hex:
/// an opaque, trusted id of the file (see the module's notes).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceKey(String);

impl SourceKey {
    /// The key written as 64 hexadecimal digits (either case).
    ///
    /// # Errors
    /// Anything else, with what a key is.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(Self(text.to_ascii_lowercase()));
        }
        Err(format!(
            "{text:?} is not a key: a key is the file's SHA-256 digest, 64 hexadecimal digits"
        ))
    }

    /// The key in lowercase hex.
    #[must_use]
    pub fn hex(&self) -> &str {
        &self.0
    }
}

/// What a source's manifest records.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceManifest {
    /// Whether the file is a zip.
    zip: bool,
    /// Each member's format (`""`: the file itself).
    formats: BTreeMap<String, String>,
    /// `<member>\n<recipe>` to the store's content key in hex.
    stores: BTreeMap<String, String>,
}

impl SourceManifest {
    /// Whether the file is a zip.
    #[must_use]
    pub fn zip(&self) -> bool {
        self.zip
    }

    /// The format of `member` (`""`: the file itself), when a store of it was built.
    #[must_use]
    pub fn format(&self, member: &str) -> Option<Format> {
        Some(match self.formats.get(member)?.as_str() {
            "csv" => Format::Csv,
            "tsv" => Format::Tsv,
            "json" => Format::Json,
            _ => return None,
        })
    }
}

fn format_name(format: Format) -> &'static str {
    match format {
        Format::Csv => "csv",
        Format::Tsv => "tsv",
        Format::Json => "json",
    }
}

fn entry(member: &str, import: &Import) -> String {
    format!("{member}\n{}", import.recipe())
}

impl CacheDir {
    /// The manifest of `key`'s file name.
    fn manifest_name(key: &SourceKey) -> String {
        format!("{}-f{FORMAT_VERSION}.src", key.hex())
    }

    fn manifest_path(&self, key: &SourceKey) -> PathBuf {
        self.root().join(Self::manifest_name(key))
    }

    /// The manifest of the file keyed `key`, if a store of it was built.
    ///
    /// # Errors
    /// The manifest is there but cannot be read (a damaged one finds nothing).
    pub fn source_manifest(&self, key: &SourceKey) -> Result<Option<SourceManifest>, DataError> {
        let path = self.manifest_path(key);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(DataError::io(&path, e)),
        }
    }

    /// The store of `member` (`""`: the file itself) of the file keyed `key`, read as
    /// `import`, if one was built: opened without reading the file.
    ///
    /// # Errors
    /// The store goes past one of this directory's limits; a file cannot be read.
    pub fn open_by_source(
        &self,
        key: &SourceKey,
        member: &str,
        import: &Import,
    ) -> Result<Option<Imported>, DataError> {
        let Some(manifest) = self.source_manifest(key)? else {
            return Ok(None);
        };
        let Some(content) = manifest.stores.get(&entry(member, import)) else {
            return Ok(None);
        };
        let Some(content) = ContentKey::from_hex(content) else {
            return Ok(None);
        };
        self.open_import(&content)
    }

    /// Records that `member` (`""`: the file itself) of the file keyed `key` (a zip or not),
    /// read as `import`, is the store keyed `content`. Entries whose store is gone are
    /// dropped.
    ///
    /// # Errors
    /// The manifest cannot be written, or its lock was not had within `build_wait`.
    pub fn remember_source(
        &self,
        key: &SourceKey,
        zip: bool,
        member: &str,
        import: &Import,
        content: &ContentKey,
    ) -> Result<(), DataError> {
        let name = Self::manifest_name(key);
        let _lock = self.lock(&format!("{name}.lock"), None)?;
        let mut manifest = self.source_manifest(key)?.unwrap_or_default();
        let entry = entry(member, import);
        if manifest.zip == zip
            && manifest.stores.get(&entry) == Some(&content.hex())
            && manifest.format(member) == Some(import.format)
        {
            return Ok(());
        }
        self.sweep(&format!("{name}."))?;
        manifest.zip = zip;
        manifest
            .formats
            .insert(member.to_owned(), format_name(import.format).to_owned());
        manifest.stores.insert(entry, content.hex());
        manifest
            .stores
            .retain(|_, hex| ContentKey::from_hex(hex).is_some_and(|k| self.path_of(&k).is_file()));
        let text = serde_json::to_vec(&manifest).map_err(|e| DataError::Invalid(e.to_string()))?;
        let temp = self.temp_path(&name);
        std::fs::write(&temp, text).map_err(|e| DataError::io(&temp, e))?;
        let path = self.manifest_path(key);
        if let Err(e) = std::fs::rename(&temp, &path) {
            let _ = std::fs::remove_file(&temp);
            return Err(DataError::io(&path, e));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> (Scratch, CacheDir) {
        let dir = std::env::temp_dir().join(format!("ooxml-data-source-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = CacheDir::new(dir.join("cache"), Limits::default()).unwrap();
        (Scratch(dir), cache)
    }

    const KEY: &str = "AB12000000000000000000000000000000000000000000000000000000000000";

    #[test]
    fn a_key_is_64_hex_digits() {
        assert_eq!(SourceKey::parse(KEY).unwrap().hex(), KEY.to_ascii_lowercase());
        assert!(SourceKey::parse("ab12").unwrap_err().contains("64 hexadecimal digits"));
        assert!(SourceKey::parse(&"g".repeat(64)).is_err());
    }

    #[test]
    fn a_built_store_opens_by_its_key_without_the_file() {
        let (scratch, cache) = scratch("open");
        let path = scratch.0.join("made-up.csv");
        std::fs::write(&path, "id,city\n1,Alpha\n2,Beta\n").unwrap();
        let import = Import::new(Format::Csv);
        let built = cache.import_path(&path, &import).unwrap();
        let key = SourceKey::parse(KEY).unwrap();
        assert!(cache.open_by_source(&key, "", &import).unwrap().is_none());
        cache.remember_source(&key, false, "", &import, &built.key).unwrap();
        std::fs::remove_file(&path).unwrap();

        let found = cache.open_by_source(&key, "", &import).unwrap().unwrap();
        assert_eq!(found.key, built.key);
        assert_eq!(found.report.rows, 2);
        let manifest = cache.source_manifest(&key).unwrap().unwrap();
        assert!(!manifest.zip());
        assert_eq!(manifest.format(""), Some(Format::Csv));
        // Another member, or another recipe, finds nothing.
        assert!(cache.open_by_source(&key, "other.csv", &import).unwrap().is_none());
        let no_header = Import {
            header: false,
            ..Import::new(Format::Csv)
        };
        assert!(cache.open_by_source(&key, "", &no_header).unwrap().is_none());
    }

    #[test]
    fn stores_built_under_other_rules_are_not_found() {
        // A recipe names the import rules' version: an entry recorded under another
        // version's recipe (as a manifest written before a bump holds) misses.
        let (scratch, cache) = scratch("rules");
        let path = scratch.0.join("made-up.csv");
        std::fs::write(&path, "n\n1\n").unwrap();
        let import = Import::new(Format::Csv);
        let built = cache.import_path(&path, &import).unwrap();
        let key = SourceKey::parse(KEY).unwrap();
        let recipe = import.recipe();
        let (current, rest) = recipe
            .strip_prefix("import rules ")
            .and_then(|r| r.split_once(';'))
            .unwrap();
        let older = format!("import rules {};{rest}", current.parse::<u32>().unwrap() - 1);
        let manifest = SourceManifest {
            zip: false,
            formats: BTreeMap::from([(String::new(), "csv".to_owned())]),
            stores: BTreeMap::from([(format!("\n{older}"), built.key.hex())]),
        };
        std::fs::write(cache.manifest_path(&key), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(cache.open_by_source(&key, "", &import).unwrap().is_none());
    }

    #[test]
    fn a_damaged_manifest_finds_nothing_and_is_replaced() {
        let (scratch, cache) = scratch("damaged");
        let path = scratch.0.join("made-up.csv");
        std::fs::write(&path, "n\n1\n").unwrap();
        let import = Import::new(Format::Csv);
        let built = cache.import_path(&path, &import).unwrap();
        let key = SourceKey::parse(KEY).unwrap();
        std::fs::write(cache.manifest_path(&key), b"{half").unwrap();
        assert!(cache.open_by_source(&key, "", &import).unwrap().is_none());
        cache.remember_source(&key, false, "", &import, &built.key).unwrap();
        assert!(cache.open_by_source(&key, "", &import).unwrap().is_some());
    }

    #[test]
    fn members_of_a_zip_are_recorded_beside_each_other_from_many_threads() {
        let (scratch, cache) = scratch("threads");
        let import = Import::new(Format::Csv);
        let key = SourceKey::parse(KEY).unwrap();
        let built: Vec<_> = (0..6)
            .map(|i| {
                let path = scratch.0.join(format!("m{i}.csv"));
                std::fs::write(&path, format!("n\n{i}\n")).unwrap();
                cache.import_path(&path, &import).unwrap().key
            })
            .collect();
        std::thread::scope(|s| {
            for (i, content) in built.iter().enumerate() {
                let (cache, key, import) = (&cache, &key, &import);
                s.spawn(move || {
                    cache
                        .remember_source(key, true, &format!("m{i}.csv"), import, content)
                        .unwrap()
                });
            }
        });
        let manifest = cache.source_manifest(&key).unwrap().unwrap();
        assert!(manifest.zip());
        for (i, content) in built.iter().enumerate() {
            let found = cache
                .open_by_source(&key, &format!("m{i}.csv"), &import)
                .unwrap()
                .unwrap();
            assert_eq!(&found.key, content);
        }
    }
}
