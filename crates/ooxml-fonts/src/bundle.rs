//! Owns: the font bundle a build lays out and draws with ([`FontBundle`]): the ooxml-fonts
//! distribution's files, pinned at compile time by name, size and SHA-256 with the
//! distribution's version (`data/bundle-pin.tsv`, written by `data/bundle_pin.py`), and a
//! folder of them opened only where every pinned file is there and is the pinned one. A
//! bundle that differs is refused with what differs and the distribution to install
//! ([`BundleError`]): never laid out or drawn with in its place, and never stood in for.
//!
//! Must not: read a file other than through the [`FontStore`] port, or choose between the
//! bundle's faces and another source's (the lookup order is [`crate::lookup`]'s).

use crate::store::FontStore;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// The pin, as compiled in.
const PIN: &str = include_str!("../data/bundle-pin.tsv");

/// One pinned file of the bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedFile {
    /// Its file name.
    pub name: &'static str,
    /// Its size, in bytes.
    pub size: u64,
    /// Its SHA-256, lower-case hexadecimal.
    pub sha256: &'static str,
}

/// The bundle a build is pinned to: the ooxml-fonts version and its files, by name.
#[derive(Debug)]
pub struct BundlePin {
    /// The ooxml-fonts distribution's version.
    pub version: &'static str,
    /// Its files, in order of name.
    pub files: Vec<PinnedFile>,
}

/// The bundle this build is pinned to (`data/bundle-pin.tsv`, read once); no file, which no
/// folder opens as ([`FontBundle::open`]), where the compiled-in pin is malformed (its test
/// holds it to its form).
pub fn bundle_pin() -> &'static BundlePin {
    static READ: OnceLock<BundlePin> = OnceLock::new();
    READ.get_or_init(|| {
        read_pin(PIN).unwrap_or(BundlePin {
            version: "",
            files: Vec::new(),
        })
    })
}

fn read_pin(text: &'static str) -> Option<BundlePin> {
    let mut version = None;
    let mut files = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let fields: Vec<&'static str> = line.split('\t').collect();
        match fields.as_slice() {
            ["version", v] => version = Some(*v),
            [name, size, sha256] if sha256.len() == 64 => files.push(PinnedFile {
                name,
                size: size.parse().ok()?,
                sha256,
            }),
            _ => return None,
        }
    }
    Some(BundlePin {
        version: version?,
        files,
    })
}

/// Why a folder is not the bundle this build is pinned to. Each says what to install.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BundleError {
    /// No bundle folder was found (the distribution is not installed, or not as files).
    #[error(
        "the font bundle is missing: no ooxml-fonts files were found{}; install ooxml-fonts=={version} \
         (pip install ooxml-fonts=={version})",
        at.as_ref().map(|f| format!(" at {f}")).unwrap_or_default()
    )]
    Missing {
        /// The folder looked in, where one was named.
        at: Option<String>,
        /// The version this build is pinned to.
        version: String,
    },
    /// A pinned file is not in the folder.
    #[error("the font bundle at {folder} lacks {file}; install ooxml-fonts=={version}")]
    MissingFile {
        /// The folder.
        folder: String,
        /// The file it lacks.
        file: String,
        /// The version this build is pinned to.
        version: String,
    },
    /// A file is not the pinned one: another release of the distribution, or damaged.
    #[error("the font bundle at {folder} has a different {file} ({what}); install ooxml-fonts=={version}")]
    Mismatch {
        /// The folder.
        folder: String,
        /// The file that differs.
        file: String,
        /// How it differs.
        what: String,
        /// The version this build is pinned to.
        version: String,
    },
    /// A file could not be read.
    #[error("the font bundle at {folder}: {file} could not be read ({why}); install ooxml-fonts=={version}")]
    Unreadable {
        /// The folder.
        folder: String,
        /// The file.
        file: String,
        /// What the store said.
        why: String,
        /// The version this build is pinned to.
        version: String,
    },
}

impl BundleError {
    /// The bundle is missing: none found, or none at `at`.
    #[must_use]
    pub fn missing(at: Option<&str>) -> BundleError {
        BundleError::Missing {
            at: at.map(str::to_owned),
            version: bundle_pin().version.to_owned(),
        }
    }
}

/// A folder holding the bundle this build is pinned to, every pinned file checked: the only
/// way to have one is [`FontBundle::open`]. Two are the same bundle where their folders are.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontBundle {
    folder: String,
}

impl FontBundle {
    /// The bundle in `folder`, read through `store`: every pinned file there, at its size and
    /// SHA-256 (other files are not looked at).
    ///
    /// # Errors
    /// [`BundleError`] where the folder is not one, or a pinned file is absent, unreadable or
    /// not the pinned one.
    pub fn open(store: &dyn FontStore, folder: &str) -> Result<FontBundle, BundleError> {
        let pin = bundle_pin();
        let version = || pin.version.to_owned();
        let entries = store
            .entries(folder)
            .filter(|_| !pin.files.is_empty())
            .ok_or_else(|| BundleError::missing(Some(folder)))?;
        for file in &pin.files {
            if !entries.iter().any(|e| e == file.name) {
                return Err(BundleError::MissingFile {
                    folder: folder.to_owned(),
                    file: file.name.to_owned(),
                    version: version(),
                });
            }
            let path = store.join(folder, file.name);
            let mismatch = |what: String| BundleError::Mismatch {
                folder: folder.to_owned(),
                file: file.name.to_owned(),
                what,
                version: version(),
            };
            if let Some(stamp) = store.stamp(&path) {
                if stamp.size != file.size {
                    return Err(mismatch(format!("{} bytes, not {}", stamp.size, file.size)));
                }
            }
            let data = store.read(&path).map_err(|e| BundleError::Unreadable {
                folder: folder.to_owned(),
                file: file.name.to_owned(),
                why: e.to_string(),
                version: version(),
            })?;
            if data.len() as u64 != file.size {
                return Err(mismatch(format!("{} bytes, not {}", data.len(), file.size)));
            }
            let digest = hex(&Sha256::digest(&data));
            if digest != file.sha256 {
                return Err(mismatch(format!("SHA-256 {digest}, not {}", file.sha256)));
            }
        }
        Ok(FontBundle {
            folder: folder.to_owned(),
        })
    }

    /// Its folder, as the store names it.
    #[must_use]
    pub fn folder(&self) -> &str {
        &self.folder
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(2 * bytes.len()), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(test)]
mod tests {
    use super::{bundle_pin, read_pin, PIN};

    #[test]
    fn the_compiled_pin_is_well_formed() {
        let pin = read_pin(PIN).expect("well formed");
        assert!(!pin.version.is_empty());
        assert!(pin.files.len() >= 28);
        let mut names: Vec<&str> = pin.files.iter().map(|f| f.name).collect();
        let sorted = names.clone();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names, sorted, "names sorted, each once");
        assert_eq!(bundle_pin().files.len(), pin.files.len());
    }

    #[test]
    fn a_malformed_pin_is_not_read() {
        assert!(read_pin("Lato-Regular.ttf\t1\tabc\n").is_none());
        assert!(read_pin("Lato-Regular.ttf\t1\n").is_none());
        assert!(read_pin("").is_none(), "no version");
    }
}
