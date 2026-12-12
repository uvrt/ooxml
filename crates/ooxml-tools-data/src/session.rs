//! Owns: a session's data exports ([`DataSession`]): the files and zips its host registered
//! by name ([`DataSession::register`]), with the key the application holds for each when it
//! gives one ([`RegisterOptions::key`]); the exports open in it (each an imported store, its
//! key, report and recipe), the least recently used closed past the open limit; opening one
//! -- a file, a zip's member, or every data member of a zip, listed instead when they are
//! more than may be open -- through the cache directory the host's settings name
//! ([`DataSettings`]), from the store recorded under the file's key without reading the file
//! when there is one; and the limits on them ([`DataLimits`]).
//!
//! Its locks are held for a lookup or an insert only, never while an export is read or a
//! query runs.
//!
//! Must not: take a path, a cache directory or bytes from a tool's arguments (only
//! registered names), name a host path in what it reports, or write JSON (the tools do).

use crate::archive::{format_of, ArchiveError, Member, ZipSource};
use ooxml_data::{
    CacheDir, CancelToken, ChunkCache, DataError, Format, Import, ImportReport, ImportWatch, Imported, SourceKey, Store,
};
use ooxml_numfmt::Locale;
use ooxml_zip::Limits as ZipLimits;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The limits of the data tools, beside the store's ([`ooxml_data::Limits`]) and the zip
/// reader's ([`ZipLimits`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataLimits {
    /// The exports open in a session at once: past it, the least recently used are closed
    /// (and named in the reply), and a zip with more data members lists them instead of
    /// opening them all.
    pub max_open: usize,
    /// A profile's distinct values counted exactly up to this many per column.
    pub profile_cap: usize,
}

impl Default for DataLimits {
    /// 32 open exports, distinct values exact up to 10,000.
    fn default() -> Self {
        Self {
            max_open: 32,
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

/// How the application registers a file, beside its name and path.
#[derive(Debug, Clone, Default)]
pub struct RegisterOptions {
    /// The SHA-256 digest the application holds for the file's bytes (the file at its path
    /// as given: a `.zst` or a zip is keyed as that file). Trusted, never checked: a store
    /// built from a file registered with this key opens without reading the file (or even
    /// with the file gone), and a wrong key opens that key's stores. Without one, the file
    /// is read at each open to find its store.
    pub key: Option<SourceKey>,
    /// The user's locale for this export (each of a zip's): it settles a column that reads
    /// both ways and nothing in the export settles, in place of the session's
    /// ([`DataSettings::user_locale`], which stays the documents'). `None`: the session's.
    pub locale: Option<Locale>,
}

/// A registered file: its path (never shown), whether it is a zip, its key if given, and
/// its own locale.
#[derive(Debug, Clone)]
struct Registered {
    path: PathBuf,
    zip: bool,
    key: Option<SourceKey>,
    locale: Option<Locale>,
}

/// A member of a registered zip, as a listing of the zip gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MemberBrief {
    /// The export: `<zip>/<member>`.
    pub export: String,
    /// Its uncompressed bytes, as the zip's directory states them.
    pub bytes: u64,
    /// `csv`, `tsv` or `json` for a data export; else why it is skipped.
    pub kind: String,
}

/// An export open in a session.
#[derive(Debug)]
pub(crate) struct Opened {
    /// Its name: the registered name, or `<zip>/<member>`.
    pub export: String,
    /// Its store.
    pub store: Store,
    /// Its content key, in hex: the store's (`ooxml_data::ContentKey`), the BLAKE3 hash of
    /// how the export was read (its recipe) and of its bytes as read (a zip member's
    /// inflated, a `.zst`'s decompressed). Not the file's SHA-256: see `registered_key`.
    pub key: String,
    /// The SHA-256 the application registered the file with ([`RegisterOptions::key`]; a
    /// zip's, for its member), in hex; `None` when it gave none.
    pub registered_key: Option<String>,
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
    /// The registered file is gone, and no store of it was recorded under its key: the
    /// registered name.
    Missing(String),
    /// The zip could not be read.
    Archive(ArchiveError),
    /// An export's import failed.
    Data(String, DataError),
}

/// What an open did: the exports open now (each new or reopened), the members skipped, the
/// exports closed to make room, or a zip's members listed instead of opened.
#[derive(Debug, Default)]
pub(crate) struct Opening {
    /// Exports closed to make room, the least recently used first.
    pub closed: Vec<String>,
    /// A zip with more data members than may be open: its members, none opened.
    pub listed: Option<Vec<MemberBrief>>,
    /// The exports, in the zip's order.
    pub opened: Vec<Arc<Opened>>,
    /// Each was already open as asked.
    pub unchanged: Vec<bool>,
    /// Members skipped: the export and why.
    pub skipped: Vec<(String, String)>,
    /// What the model is warned of: a file whose name and content say different formats.
    pub warnings: Vec<String>,
}

/// A session's data exports (see the module's notes).
pub struct DataSession {
    cache: CacheDir,
    chunks: Arc<ChunkCache>,
    settings: DataSettings,
    registered: Mutex<BTreeMap<String, Registered>>,
    /// The open exports, the least recently used first.
    open: Mutex<Vec<Arc<Opened>>>,
    /// The exports a reply said were opened with the default readings.
    told_defaults: Mutex<BTreeSet<String>>,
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
            told_defaults: Mutex::new(BTreeSet::new()),
        })
    }

    /// Registers the file at `path` (a CSV, TSV, JSON or NDJSON export, or a zip of them,
    /// told by its first bytes) under `name`, which the tools name it by, read as `options`
    /// say (its key, its locale). A name registered again names the new file, and its
    /// exports open now are closed.
    ///
    /// With a key, a file that cannot be read is registered still: a store recorded under
    /// the key opens without it (whether it is a zip comes from the record, else from its
    /// name), and with no such store an open is refused as not found.
    ///
    /// # Errors
    /// A name that is empty, longer than 200 characters, or holds `/` (which separates a
    /// zip's name from its member's); without a key, a file that cannot be read.
    pub fn register(&self, name: &str, path: impl Into<PathBuf>, options: RegisterOptions) -> Result<(), String> {
        if name.is_empty() || name.contains('/') || name.chars().count() > 200 {
            return Err(format!(
                "{name:?}: a registered name is 1 to 200 characters, without '/'"
            ));
        }
        let path = path.into();
        let mut head = [0u8; 4];
        let read = std::fs::File::open(&path).and_then(|mut f| std::io::Read::read(&mut f, &mut head));
        let zip = match (read, &options.key) {
            (Ok(n), _) => n == 4 && (head == *b"PK\x03\x04" || head == *b"PK\x05\x06"),
            (Err(_), Some(key)) => match self.cache.source_manifest(key) {
                Ok(Some(manifest)) => manifest.zip(),
                _ => name.to_ascii_lowercase().ends_with(".zip"),
            },
            (Err(e), None) => return Err(format!("{name}: the file cannot be read ({})", e.kind())),
        };
        let registered = Registered {
            path,
            zip,
            key: options.key,
            locale: options.locale,
        };
        locked(&self.registered).insert(name.to_owned(), registered);
        self.close(name);
        Ok(())
    }

    /// The registered names, in order.
    #[must_use]
    pub fn registered(&self) -> Vec<String> {
        locked(&self.registered).keys().cloned().collect()
    }

    /// The exports open, the least recently used first.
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

    /// The open export `export`, if it is open: now the most recently used.
    pub(crate) fn opened(&self, export: &str) -> Option<Arc<Opened>> {
        let mut open = locked(&self.open);
        let at = open.iter().position(|o| o.export == export)?;
        let found = open.remove(at);
        open.push(Arc::clone(&found));
        Some(found)
    }

    /// Closes the export `name`, or every member of the zip `name`: the exports closed.
    /// Their chunks leave the chunk cache now (a query still running on one keeps its own).
    pub(crate) fn close(&self, name: &str) -> Vec<String> {
        let prefix = format!("{name}/");
        let gone: Vec<Arc<Opened>> = {
            let mut open = locked(&self.open);
            let (gone, kept): (Vec<_>, Vec<_>) = open
                .drain(..)
                .partition(|o| o.export == name || o.export.starts_with(&prefix));
            *open = kept;
            gone
        };
        self.forget(gone)
    }

    /// Drops the chunks of the exports `gone` from the chunk cache: their names.
    fn forget(&self, gone: Vec<Arc<Opened>>) -> Vec<String> {
        gone.into_iter()
            .map(|o| {
                self.chunks.forget(&o.store);
                o.export.clone()
            })
            .collect()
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

    fn registration(&self, name: &str) -> Result<Registered, OpenError> {
        locked(&self.registered)
            .get(name)
            .cloned()
            .ok_or_else(|| OpenError::Unknown(self.registered()))
    }

    /// The store recorded under `registered`'s key for `member` (`""`: the file itself) read
    /// as `import`, if it has a key and there is one.
    fn by_key(&self, registered: &Registered, member: &str, import: &Import) -> Result<Option<Imported>, DataError> {
        match &registered.key {
            Some(key) => self.cache.open_by_source(key, member, import),
            None => Ok(None),
        }
    }

    /// Records `imported` under `registered`'s key, if it has one. A record not written
    /// costs only a read of the file at the next open, so it fails nothing.
    fn record(&self, registered: &Registered, member: &str, import: &Import, imported: &Imported) {
        if let Some(key) = &registered.key {
            let _ = self
                .cache
                .remember_source(key, registered.zip, member, import, &imported.key);
        }
    }

    /// Opens what `named` names, each export read as `import` says (its format set per
    /// export); an export already open as asked is kept, and one whose store is recorded
    /// under its file's key opens from it without reading the file. A zip's member that
    /// fails to import is skipped with why, unless it was named alone. A zip with more data
    /// members than may be open lists them ([`Opening::listed`]) and opens none. Past the
    /// open limit, the least recently used exports not opened by this call are closed.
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
                let registered = self.registration(name)?;
                let recorded = registered
                    .key
                    .as_ref()
                    .and_then(|key| self.cache.source_manifest(key).ok().flatten())
                    .and_then(|manifest| manifest.format(""));
                let named_format = format_of(name);
                let format = named_format.or(recorded).unwrap_or_else(|| sniff(&registered.path));
                let import = Import {
                    format,
                    ..import.clone()
                };
                if let Some(kept) = self.kept(name, &import) {
                    opening.opened.push(kept);
                    opening.unchanged.push(true);
                    return Ok(opening);
                }
                let data = |e| OpenError::Data(name.clone(), e);
                let imported = match self.by_key(&registered, "", &import).map_err(data)? {
                    Some(found) => found,
                    None if !registered.path.is_file() => return Err(OpenError::Missing(name.clone())),
                    None => {
                        if let Some(warning) = named_format.and_then(|f| disagreeing(name, f, &registered.path)) {
                            opening.warnings.push(warning);
                        }
                        let imported = self
                            .cache
                            .import_path_watched(&registered.path, &import, &watch)
                            .map_err(data)?;
                        self.record(&registered, "", &import, &imported);
                        imported
                    }
                };
                opening.opened.push(self.keep(name, &registered, imported, import));
                opening.unchanged.push(false);
            }
            Named::Zip(name, member) => {
                let registered = self.registration(name)?;
                if let Some(found) = self.member_by_key(&registered, name, member.as_deref(), import)? {
                    opening.unchanged.push(found.1);
                    opening.opened.push(found.0);
                } else {
                    if !registered.path.is_file() {
                        return Err(OpenError::Missing(name.clone()));
                    }
                    let source = ZipSource::open(&registered.path, &self.settings.zip).map_err(OpenError::Archive)?;
                    let chosen = self.members(&source, name, member.as_deref(), &mut opening)?;
                    if member.is_none() && chosen.len() > self.settings.data.max_open {
                        opening.skipped.clear();
                        opening.listed = Some(listing(&source, name));
                        return Ok(opening);
                    }
                    let zip = ZipOpen {
                        registered: &registered,
                        source: &source,
                        name,
                        import,
                        watch: &watch,
                    };
                    self.open_members(&zip, chosen, member.is_some(), &mut opening)?;
                }
            }
        }
        let keep: Vec<String> = opening.opened.iter().map(|o| o.export.clone()).collect();
        opening.closed = self.evict(&keep);
        Ok(opening)
    }

    /// The zip member `member` named alone, open already as asked (`true`) or opened from
    /// the store recorded under the zip's key (`false`), without reading the zip.
    fn member_by_key(
        &self,
        registered: &Registered,
        zip: &str,
        member: Option<&str>,
        import: &Import,
    ) -> Result<Option<(Arc<Opened>, bool)>, OpenError> {
        let Some((member, format)) = member.and_then(|m| Some((m, format_of(m)?))) else {
            return Ok(None);
        };
        let export = format!("{zip}/{member}");
        let import = Import {
            format,
            ..import.clone()
        };
        if let Some(kept) = self.kept(&export, &import) {
            return Ok(Some((kept, true)));
        }
        let found = self
            .by_key(registered, member, &import)
            .map_err(|e| OpenError::Data(export.clone(), e))?;
        Ok(found.map(|found| (self.keep(&export, registered, found, import), false)))
    }

    /// Opens the data members `chosen` of `zip` into `opening`.
    fn open_members(
        &self,
        zip: &ZipOpen<'_>,
        chosen: Vec<(&Member, Format)>,
        member_alone: bool,
        opening: &mut Opening,
    ) -> Result<(), OpenError> {
        let ZipOpen {
            registered,
            source,
            name: zip,
            import,
            watch,
        } = *zip;
        for (member, format) in chosen {
            let export = format!("{zip}/{}", member.name);
            let import = Import {
                format,
                ..import.clone()
            };
            if let Some(kept) = self.kept(&export, &import) {
                opening.opened.push(kept);
                opening.unchanged.push(true);
                continue;
            }
            let recorded = self.by_key(registered, &member.name, &import);
            if let Ok(Some(found)) = recorded {
                opening.opened.push(self.keep(&export, registered, found, import));
                opening.unchanged.push(false);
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
            match self.cache.import_reader_watched(reader, &import, watch) {
                Ok(imported) => {
                    self.record(registered, &member.name, &import, &imported);
                    opening.opened.push(self.keep(&export, registered, imported, import));
                    opening.unchanged.push(false);
                }
                Err(e @ DataError::Cancelled { .. }) => return Err(OpenError::Data(export, e)),
                Err(e) if member_alone => return Err(OpenError::Data(export, e)),
                Err(e) => opening.skipped.push((export, crate::reply::data_why(&e))),
            }
        }
        Ok(())
    }

    /// The data members of the registered zip `zip`, as exports (`<zip>/<member>`), from its
    /// directory alone.
    ///
    /// # Errors
    /// The zip is not registered, or cannot be read.
    pub(crate) fn data_members(&self, zip: &str) -> Result<Vec<String>, OpenError> {
        let registered = self.registration(zip)?;
        if !registered.path.is_file() {
            return Err(OpenError::Missing(zip.to_owned()));
        }
        let source = ZipSource::open(&registered.path, &self.settings.zip).map_err(OpenError::Archive)?;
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
        Ok(source.members().iter().filter_map(data).collect())
    }

    /// The export `export`, open already as `import` reads it.
    fn kept(&self, export: &str, import: &Import) -> Option<Arc<Opened>> {
        self.opened(export).filter(|o| o.import == *import)
    }

    /// Keeps `imported` open as `export` (replacing an open one of that name), the most
    /// recently used; `registered` is the file it was read from (a zip's, for a member).
    fn keep(&self, export: &str, registered: &Registered, imported: Imported, import: Import) -> Arc<Opened> {
        let opened = Arc::new(Opened {
            export: export.to_owned(),
            key: imported.key.hex(),
            registered_key: registered.key.as_ref().map(|k| k.hex().to_owned()),
            report: imported.report,
            store: imported.store,
            import,
        });
        let replaced: Vec<Arc<Opened>> = {
            let mut open = locked(&self.open);
            let (replaced, kept): (Vec<_>, Vec<_>) = open.drain(..).partition(|o| o.export == export);
            *open = kept;
            open.push(Arc::clone(&opened));
            replaced
        };
        self.forget(replaced);
        opened
    }

    /// Closes the least recently used open exports, other than `keep`, until no more than
    /// the limit are open: the exports closed, the least recently used first.
    fn evict(&self, keep: &[String]) -> Vec<String> {
        let gone: Vec<Arc<Opened>> = {
            let mut open = locked(&self.open);
            let mut past = open.len().saturating_sub(self.settings.data.max_open);
            let mut gone = Vec::new();
            open.retain(|o| {
                if past > 0 && !keep.contains(&o.export) {
                    past -= 1;
                    gone.push(Arc::clone(o));
                    return false;
                }
                true
            });
            gone
        };
        self.forget(gone)
    }
}

/// A zip being opened: its registration, its directory, its name, and how its members are
/// read.
#[derive(Clone, Copy)]
struct ZipOpen<'a> {
    registered: &'a Registered,
    source: &'a ZipSource,
    name: &'a str,
    import: &'a Import,
    watch: &'a ImportWatch<'a>,
}

/// Every member of `source` (the zip `zip`), as a listing gives it.
fn listing(source: &ZipSource, zip: &str) -> Vec<MemberBrief> {
    source
        .members()
        .iter()
        .map(|m| MemberBrief {
            export: format!("{zip}/{}", m.name),
            bytes: m.size,
            kind: match &m.kind {
                Ok(Format::Csv) => "csv".to_owned(),
                Ok(Format::Tsv) => "tsv".to_owned(),
                Ok(Format::Json) => "json".to_owned(),
                Err(why) => why.clone(),
            },
        })
        .collect()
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

/// The format of a registered file whose name says none: as its first bytes say, read as
/// the import reads them (decompressed when they are zstd's: [`Format::sniffed`]); CSV when
/// they cannot be read (the import then says why).
fn sniff(path: &std::path::Path) -> Format {
    std::fs::File::open(path)
        .ok()
        .and_then(|f| Format::sniffed(f).ok())
        .unwrap_or(Format::Csv)
}

/// The warning for the registered file `name` whose content starts as another format than
/// its name says (`named`, which decides).
fn disagreeing(name: &str, named: Format, path: &std::path::Path) -> Option<String> {
    let label = |f| if f == Format::Json { "JSON" } else { "CSV" };
    let content = sniff(path);
    ((content == Format::Json) != (named == Format::Json)).then(|| {
        format!(
            "{name} starts as {} but its name says {}: read as its name says (registered under a name ending \
             .{}, it reads as {})",
            label(content),
            label(named),
            if content == Format::Json { "json" } else { "csv" },
            label(content),
        )
    })
}

impl DataSession {
    /// Whether a reply tells now that `export` opened with the default readings: only the
    /// first time in the session, until `data_open` reads it as it asks
    /// ([`DataSession::reads_as_asked`]).
    pub(crate) fn first_told_defaults(&self, export: &str) -> bool {
        locked(&self.told_defaults).insert(export.to_owned())
    }

    /// `data_open` opened `export` as it asked: a later open with the defaults is told again.
    pub(crate) fn reads_as_asked(&self, export: &str) {
        locked(&self.told_defaults).remove(export);
    }
}
