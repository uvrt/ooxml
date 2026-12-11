//! Owns: a session's data exports ([`DataSession`]): the files and zips its host registered
//! by name ([`DataSession::register`]), the exports open in it (each an imported store, its
//! key, report and recipe), opening one -- a file, a zip's member, or every data member of a
//! zip -- through the cache directory the host's settings name ([`DataSettings`]), and the
//! limits on them ([`DataLimits`]).
//!
//! Its locks are held for a lookup or an insert only, never while an export is read or a
//! query runs.
//!
//! Must not: take a path, a cache directory or bytes from a tool's arguments (only
//! registered names), name a host path in what it reports, or write JSON (the tools do).

use crate::archive::{format_of, ArchiveError, Member, ZipSource};
use ooxml_data::{CacheDir, CancelToken, ChunkCache, DataError, Format, Import, ImportReport, ImportWatch, Store};
use ooxml_numfmt::Locale;
use ooxml_zip::Limits as ZipLimits;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The limits of the data tools, beside the store's ([`ooxml_data::Limits`]) and the zip
/// reader's ([`ZipLimits`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataLimits {
    /// The exports open in a session at once.
    pub max_open: usize,
    /// The data members one open of a zip imports.
    pub max_members: usize,
    /// A profile's distinct values counted exactly up to this many per column.
    pub profile_cap: usize,
}

impl Default for DataLimits {
    /// 32 open exports, 1,000 data members per zip, distinct values exact up to 10,000.
    fn default() -> Self {
        Self {
            max_open: 32,
            max_members: 1_000,
            profile_cap: 10_000,
        }
    }
}

/// What a host sets for a session's data tools: never a tool's argument.
#[derive(Debug, Clone)]
pub struct DataSettings {
    /// The cache directory the stores are built in (on a local disk: [`CacheDir`]).
    pub cache_dir: PathBuf,
    /// The limits of an export and its store.
    pub limits: ooxml_data::Limits,
    /// The limits of a zip's directory and members.
    pub zip: ZipLimits,
    /// The data tools' own limits.
    pub data: DataLimits,
    /// The user's locale, when the host knows it: it settles a column that reads both ways
    /// and nothing in the export settles ([`Import::user_locale`]). Every reply names it.
    pub user_locale: Option<Locale>,
}

impl DataSettings {
    /// Settings with the cache directory `cache_dir` and the defaults.
    #[must_use]
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            cache_dir: cache_dir.into(),
            limits: ooxml_data::Limits::default(),
            zip: ZipLimits::default(),
            data: DataLimits::default(),
            user_locale: None,
        }
    }
}

/// One export a session holds, as a host lists it: its name (the registered one, or
/// `<zip>/<member>`), its kind (an open export's layout: `csv`, `tsv`, `json-array`,
/// `ndjson`; else `zip`, or the format its name says, `file` when it says none) and, when
/// open, its tables with their rows, the root first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportBrief {
    /// The name the tools take.
    pub export: String,
    /// What it is.
    pub kind: String,
    /// Open: each table's name and rows.
    pub tables: Option<Vec<(String, u64)>>,
}

/// How a file is registered beside its name and path.
#[derive(Debug, Clone, Default)]
pub struct RegisterOptions {
    /// The user's locale for this export (each of a zip's): it settles a column that reads
    /// both ways and nothing in the export settles, in place of the session's
    /// ([`DataSettings::user_locale`], which stays the documents'). `None`: the session's.
    pub locale: Option<Locale>,
}

/// A registered file: its path (never shown), whether it is a zip, and its own locale.
#[derive(Debug, Clone)]
struct Registered {
    path: PathBuf,
    zip: bool,
    locale: Option<Locale>,
}

/// An export open in a session.
#[derive(Debug)]
pub(crate) struct Opened {
    /// Its name: the registered name, or `<zip>/<member>`.
    pub export: String,
    /// Its store.
    pub store: Store,
    /// Its content key, in hex.
    pub key: String,
    /// What its import found.
    pub report: ImportReport,
    /// How it was read.
    pub import: Import,
}

/// What a call names: one file or member, or a zip's data members.
#[derive(Debug, Clone)]
pub(crate) enum Named {
    /// A registered file that is no zip.
    File(String),
    /// A registered zip: its name and, when one is named, a member.
    Zip(String, Option<String>),
}

/// Why an export did not open.
#[derive(Debug)]
pub(crate) enum OpenError {
    /// The name is not registered: the names that are.
    Unknown(Vec<String>),
    /// A zip's member that is not there, or not data: the zip's data members.
    NoMember {
        /// Why.
        why: String,
        /// The zip's data members, as exports.
        members: Vec<String>,
    },
    /// The zip could not be read.
    Archive(ArchiveError),
    /// More data members than one open imports: they are named.
    TooManyMembers(Vec<String>),
    /// No room: the open exports to close first, the oldest first.
    Full(Vec<String>),
    /// An export's import failed.
    Data(String, DataError),
}

/// What an open did: the exports open now (each new or reopened), and the members skipped.
#[derive(Debug, Default)]
pub(crate) struct Opening {
    /// The exports, in the zip's order.
    pub opened: Vec<Arc<Opened>>,
    /// Each was already open as asked.
    pub unchanged: Vec<bool>,
    /// Members skipped: the export and why.
    pub skipped: Vec<(String, String)>,
}

/// A session's data exports (see the module's notes).
pub struct DataSession {
    cache: CacheDir,
    chunks: Arc<ChunkCache>,
    settings: DataSettings,
    registered: Mutex<BTreeMap<String, Registered>>,
    /// The open exports, the oldest first.
    open: Mutex<Vec<Arc<Opened>>>,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DataSession {
    /// A session with `settings`, reading chunks through the process's `chunks`.
    ///
    /// # Errors
    /// The cache directory cannot be made.
    pub fn new(settings: DataSettings, chunks: Arc<ChunkCache>) -> Result<Self, DataError> {
        let cache = CacheDir::new(settings.cache_dir.clone(), settings.limits.clone())?;
        Ok(Self {
            cache,
            chunks,
            settings,
            registered: Mutex::new(BTreeMap::new()),
            open: Mutex::new(Vec::new()),
        })
    }

    /// Registers the file at `path` (a CSV, TSV, JSON or NDJSON export, or a zip of them,
    /// told by its first bytes) under `name`, which the tools name it by, read as `options`
    /// say. A name registered again names the new file, and its exports open now are
    /// closed.
    ///
    /// # Errors
    /// A name that is empty, longer than 200 characters, or holds `/` (which separates a
    /// zip's name from its member's); a file that cannot be read.
    pub fn register(&self, name: &str, path: impl Into<PathBuf>, options: RegisterOptions) -> Result<(), String> {
        if name.is_empty() || name.contains('/') || name.chars().count() > 200 {
            return Err(format!(
                "{name:?}: a registered name is 1 to 200 characters, without '/'"
            ));
        }
        let path = path.into();
        let mut head = [0u8; 4];
        let read = std::fs::File::open(&path).and_then(|mut f| std::io::Read::read(&mut f, &mut head));
        let n = read.map_err(|e| format!("{name}: the file cannot be read ({})", e.kind()))?;
        let zip = n == 4 && (head == *b"PK\x03\x04" || head == *b"PK\x05\x06");
        let locale = options.locale;
        locked(&self.registered).insert(name.to_owned(), Registered { path, zip, locale });
        self.close(name);
        Ok(())
    }

    /// The registered names, in order.
    #[must_use]
    pub fn registered(&self) -> Vec<String> {
        locked(&self.registered).keys().cloned().collect()
    }

    /// The exports open, the oldest first.
    #[must_use]
    pub fn open_exports(&self) -> Vec<String> {
        locked(&self.open).iter().map(|o| o.export.clone()).collect()
    }

    /// What the session holds, for a host's listing (`describe`): each registered name,
    /// then each open member of a zip, in order; never a path.
    #[must_use]
    pub fn exports(&self) -> Vec<ExportBrief> {
        let open: Vec<Arc<Opened>> = locked(&self.open).clone();
        let brief = |o: &Opened| ExportBrief {
            export: o.export.clone(),
            kind: o.report.layout.clone(),
            tables: Some(o.report.tables.clone()),
        };
        let mut out: Vec<ExportBrief> = Vec::new();
        for (name, registered) in locked(&self.registered).iter() {
            match open.iter().find(|o| o.export == *name) {
                Some(o) => out.push(brief(o)),
                None => out.push(ExportBrief {
                    export: name.clone(),
                    kind: if registered.zip {
                        "zip".to_owned()
                    } else {
                        format_of(name)
                            .map_or("file", |f| match f {
                                Format::Csv => "csv",
                                Format::Tsv => "tsv",
                                Format::Json => "json",
                            })
                            .to_owned()
                    },
                    tables: None,
                }),
            }
            let prefix = format!("{name}/");
            out.extend(open.iter().filter(|o| o.export.starts_with(&prefix)).map(|o| brief(o)));
        }
        out
    }

    pub(crate) fn chunks(&self) -> &ChunkCache {
        &self.chunks
    }

    pub(crate) fn limits(&self) -> &DataLimits {
        &self.settings.data
    }

    /// The user's locale's tag, when the host gave one.
    pub(crate) fn locale_tag(&self) -> Option<String> {
        self.settings.user_locale.as_ref().map(|l| l.language.to_string())
    }

    /// An import of `format` of what `named` names as the session reads it: the user
    /// locale its registration gave, else the host's.
    pub(crate) fn import(&self, named: &Named, format: Format) -> Import {
        let name = match named {
            Named::File(name) | Named::Zip(name, _) => name,
        };
        let own = locked(&self.registered).get(name).and_then(|r| r.locale.clone());
        Import {
            user_locale: own.or_else(|| self.settings.user_locale.clone()),
            ..Import::new(format)
        }
    }

    /// The open export `export`, if it is open.
    pub(crate) fn opened(&self, export: &str) -> Option<Arc<Opened>> {
        locked(&self.open).iter().find(|o| o.export == export).cloned()
    }

    /// Closes the export `name`, or every member of the zip `name`: the exports closed.
    pub(crate) fn close(&self, name: &str) -> Vec<String> {
        let prefix = format!("{name}/");
        let mut open = locked(&self.open);
        let (gone, kept): (Vec<_>, Vec<_>) = open
            .drain(..)
            .partition(|o| o.export == name || o.export.starts_with(&prefix));
        *open = kept;
        gone.into_iter().map(|o| o.export.clone()).collect()
    }

    /// What `export` names.
    ///
    /// # Errors
    /// [`OpenError::Unknown`] with the registered names.
    pub(crate) fn named(&self, export: &str) -> Result<Named, OpenError> {
        let registered = locked(&self.registered);
        if let Some(found) = registered.get(export) {
            return Ok(if found.zip {
                Named::Zip(export.to_owned(), None)
            } else {
                Named::File(export.to_owned())
            });
        }
        if let Some((zip, member)) = export.split_once('/') {
            if registered.get(zip).is_some_and(|r| r.zip) && !member.is_empty() {
                return Ok(Named::Zip(zip.to_owned(), Some(member.to_owned())));
            }
        }
        Err(OpenError::Unknown(registered.keys().cloned().collect()))
    }

    fn path(&self, name: &str) -> Result<PathBuf, OpenError> {
        locked(&self.registered)
            .get(name)
            .map(|r| r.path.clone())
            .ok_or_else(|| OpenError::Unknown(self.registered()))
    }

    /// Opens what `named` names, each export read as `import` says (its format set per
    /// export); an export already open as asked is kept. A zip's member that fails to import
    /// is skipped with why, unless it was named alone.
    ///
    /// # Errors
    /// See [`OpenError`].
    pub(crate) fn open(
        &self,
        named: &Named,
        import: &Import,
        cancel: Option<&CancelToken>,
    ) -> Result<Opening, OpenError> {
        let watch = ImportWatch {
            progress: None,
            cancel: cancel.cloned(),
        };
        let mut opening = Opening::default();
        match named {
            Named::File(name) => {
                let path = self.path(name)?;
                let format = format_of(name).unwrap_or_else(|| sniff(&path));
                let import = Import {
                    format,
                    ..import.clone()
                };
                if let Some(kept) = self.kept(name, &import) {
                    opening.opened.push(kept);
                    opening.unchanged.push(true);
                    return Ok(opening);
                }
                self.room(1)?;
                let imported = self
                    .cache
                    .import_path_watched(&path, &import, &watch)
                    .map_err(|e| OpenError::Data(name.clone(), e))?;
                opening.opened.push(self.keep(name, imported, import));
                opening.unchanged.push(false);
            }
            Named::Zip(name, member) => {
                let path = self.path(name)?;
                let source = ZipSource::open(&path, &self.settings.zip).map_err(OpenError::Archive)?;
                let chosen = self.members(&source, name, member.as_deref(), &mut opening)?;
                let new = chosen
                    .iter()
                    .filter(|(m, _)| self.opened(&format!("{name}/{}", m.name)).is_none())
                    .count();
                self.room(new)?;
                let member_alone = member.is_some();
                for (member, format) in chosen {
                    let export = format!("{name}/{}", member.name);
                    let import = Import {
                        format,
                        ..import.clone()
                    };
                    if let Some(kept) = self.kept(&export, &import) {
                        opening.opened.push(kept);
                        opening.unchanged.push(true);
                        continue;
                    }
                    let reader = match source.reader(member) {
                        Ok(reader) => reader,
                        Err(ArchiveError::Unreadable(why)) if member_alone => {
                            return Err(OpenError::Archive(ArchiveError::Unreadable(why)))
                        }
                        Err(e) => {
                            opening.skipped.push((export, e.to_string()));
                            continue;
                        }
                    };
                    match self.cache.import_reader_watched(reader, &import, &watch) {
                        Ok(imported) => {
                            opening.opened.push(self.keep(&export, imported, import));
                            opening.unchanged.push(false);
                        }
                        Err(e @ DataError::Cancelled { .. }) => return Err(OpenError::Data(export, e)),
                        Err(e) if member_alone => return Err(OpenError::Data(export, e)),
                        Err(e) => opening.skipped.push((export, crate::reply::data_why(&e))),
                    }
                }
            }
        }
        Ok(opening)
    }

    /// The data members of the registered zip `zip`, as exports (`<zip>/<member>`), from its
    /// directory alone.
    ///
    /// # Errors
    /// The zip is not registered, or cannot be read.
    pub(crate) fn data_members(&self, zip: &str) -> Result<Vec<String>, OpenError> {
        let path = self.path(zip)?;
        let source = ZipSource::open(&path, &self.settings.zip).map_err(OpenError::Archive)?;
        Ok(exports(&source, zip))
    }

    /// The data members of `source` (the zip `zip`) to open: `member` alone when named, else
    /// every one; the others listed in `opening` as skipped.
    fn members<'s>(
        &self,
        source: &'s ZipSource,
        zip: &str,
        member: Option<&str>,
        opening: &mut Opening,
    ) -> Result<Vec<(&'s Member, Format)>, OpenError> {
        let data = |m: &'s Member| m.kind.as_ref().ok().map(|f| (m, *f));
        let exports = || exports(source, zip);
        if let Some(wanted) = member {
            let found = source.members().iter().find(|m| m.name == wanted);
            return match found {
                Some(m) => match &m.kind {
                    Ok(format) => Ok(vec![(m, *format)]),
                    Err(why) => Err(OpenError::NoMember {
                        why: format!("{zip}/{wanted} is {why}"),
                        members: exports(),
                    }),
                },
                None => Err(OpenError::NoMember {
                    why: format!("{zip} has no member {wanted}"),
                    members: exports(),
                }),
            };
        }
        for m in source.members() {
            if let Err(why) = &m.kind {
                opening.skipped.push((format!("{zip}/{}", m.name), why.clone()));
            }
        }
        let chosen: Vec<_> = source.members().iter().filter_map(data).collect();
        if chosen.len() > self.settings.data.max_members {
            return Err(OpenError::TooManyMembers(exports()));
        }
        Ok(chosen)
    }

    /// The export `export`, open already as `import` reads it.
    fn kept(&self, export: &str, import: &Import) -> Option<Arc<Opened>> {
        self.opened(export).filter(|o| o.import == *import)
    }

    /// Keeps `imported` open as `export` (replacing an open one of that name).
    fn keep(&self, export: &str, imported: ooxml_data::Imported, import: Import) -> Arc<Opened> {
        let opened = Arc::new(Opened {
            export: export.to_owned(),
            key: imported.key.hex(),
            report: imported.report,
            store: imported.store,
            import,
        });
        let mut open = locked(&self.open);
        open.retain(|o| o.export != export);
        open.push(Arc::clone(&opened));
        opened
    }

    /// Room for `adding` more open exports, else the ones to close first (the oldest).
    fn room(&self, adding: usize) -> Result<(), OpenError> {
        let open = locked(&self.open);
        let past = (open.len() + adding).saturating_sub(self.settings.data.max_open);
        if past == 0 {
            return Ok(());
        }
        Err(OpenError::Full(
            open.iter().take(past).map(|o| o.export.clone()).collect(),
        ))
    }
}

/// The data members of `source` (the zip `zip`), as exports (`<zip>/<member>`).
fn exports(source: &ZipSource, zip: &str) -> Vec<String> {
    source
        .members()
        .iter()
        .filter(|m| m.kind.is_ok())
        .map(|m| format!("{zip}/{}", m.name))
        .collect()
}

/// The format of a registered file whose name says none: JSON when its first byte that is
/// not white space (after a byte order mark) is `[` or `{`, else CSV.
fn sniff(path: &std::path::Path) -> Format {
    let mut head = [0u8; 256];
    let n = std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .unwrap_or(0);
    let head = head.get(..n).unwrap_or_default();
    let head = head.strip_prefix(b"\xef\xbb\xbf".as_slice()).unwrap_or(head);
    match head.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'[' | b'{') => Format::Json,
        _ => Format::Csv,
    }
}
