//! The cache directory: one file per export, built atomically, reused across processes.
//!
//! An export's file is `<key stem>.oxd` ([`ContentKey::stem`]). It is only ever made by a
//! rename of a whole, synced file, so a reader never sees half of one. Processes building
//! one key take turns by an advisory lock on `<key stem>.lock` (std's `File::try_lock`:
//! `flock` on Linux and macOS, `LockFileEx` on Windows):
//!
//! 1. a file that opens and names the key is reused, with no lock taken;
//! 2. otherwise the caller takes the lock, waiting at most `Limits::build_wait`, and looks
//!    again: a process that held the lock before it may have made the file;
//! 3. holding the lock, it deletes the key's temporary files: only a lock holder writes
//!    them, so any found now were left by a build whose process died;
//! 4. it writes `<key stem>.<pid>-<n>.tmp`, syncs it, renames it to the export's file,
//!    syncs the directory, and lets the lock go.
//!
//! A process that dies holding the lock loses it (the system closes its files), and the
//! next caller finds no file, deletes the temporary one and builds. Lock files are never
//! deleted: deleting one could let two processes lock two different files of the same name.

use crate::format::ChunkCodec;
use crate::{CancelToken, ContentKey, DataError, Limits, Store, StoreWriter};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The next temporary file's number in this process.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// The directory a host keeps its exports' stores in (from its configuration), with its
/// limits.
#[derive(Debug, Clone)]
pub struct CacheDir {
    root: PathBuf,
    limits: Limits,
    codec: ChunkCodec,
    /// The bytes an import's open chunks hold before the largest is written.
    pub(crate) chunk_bytes: usize,
}

/// Whether a store was found or built by this call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Another call (in this process or another) had built it.
    Reused,
    /// This call built it.
    Built,
}

/// An export's store, open, and where it came from.
#[derive(Debug)]
pub struct Built {
    /// The store.
    pub store: Store,
    /// Found or built.
    pub origin: Origin,
}

/// Lets the build lock go when dropped (and the system does when the process dies).
pub(crate) struct BuildLock(File);

impl Drop for BuildLock {
    fn drop(&mut self) {
        // Closing the file lets the lock go too; unlocking first frees it at once.
        let _ = self.0.unlock();
    }
}

impl CacheDir {
    /// The cache directory at `root`, made if missing.
    ///
    /// # Errors
    /// The directory cannot be made.
    pub fn new(root: impl Into<PathBuf>, limits: Limits) -> Result<Self, DataError> {
        let root = root.into();
        std::fs::create_dir_all(&root).map_err(|e| DataError::io(&root, e))?;
        Ok(Self {
            root,
            limits,
            codec: ChunkCodec::None,
            chunk_bytes: crate::import::CHUNK_BYTES,
        })
    }

    /// The directory, writing its stores' column chunks with `codec` (uncompressed by
    /// default; a store of either codec is read).
    #[must_use]
    pub fn with_chunk_codec(mut self, codec: ChunkCodec) -> Self {
        self.codec = codec;
        self
    }

    /// The directory itself.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The limits of its exports.
    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The file of the export keyed `key`.
    #[must_use]
    pub fn path_of(&self, key: &ContentKey) -> PathBuf {
        self.root.join(format!("{}.oxd", key.stem()))
    }

    /// The store of the export keyed `key`, if it has been built.
    ///
    /// # Errors
    /// The file is there but cannot be read.
    pub fn open(&self, key: &ContentKey) -> Result<Option<Store>, DataError> {
        match Store::open(&self.path_of(key)) {
            Ok(store) if store.key_hex() == Some(key.hex().as_str()) => Ok(Some(store)),
            // Damaged, or another key's: rebuilt under the lock, and replaced by the rename.
            Ok(_) | Err(DataError::Corrupt { .. }) => Ok(None),
            Err(DataError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => Ok(None),
            Err(other) => Err(other),
        }
    }

    /// The store of the export keyed `key` (read from a `source`, such as `csv`): reused if
    /// built, else built by `build` -- which is handed the writer, sets its schema and
    /// pushes its chunks -- unless another process is building it, in which case this call
    /// waits for that build (at most `Limits::build_wait`) and reuses it.
    ///
    /// # Errors
    /// `build`'s error (nothing is kept); the wait ran past `build_wait`; the directory or
    /// the file cannot be written or read.
    pub fn get_or_build(
        &self,
        key: &ContentKey,
        source: &str,
        build: impl FnOnce(&mut StoreWriter) -> Result<(), DataError>,
    ) -> Result<Built, DataError> {
        self.get_or_build_cancellable(key, source, None, build)
    }

    /// As [`CacheDir::get_or_build`], refused with [`DataError::Cancelled`] if `cancel` is
    /// cancelled while it waits for another process's build.
    pub(crate) fn get_or_build_cancellable(
        &self,
        key: &ContentKey,
        source: &str,
        cancel: Option<&CancelToken>,
        build: impl FnOnce(&mut StoreWriter) -> Result<(), DataError>,
    ) -> Result<Built, DataError> {
        if let Some(store) = self.open(key)? {
            return Ok(Built {
                store,
                origin: Origin::Reused,
            });
        }
        let _lock = self.lock(&format!("{}.lock", key.stem()), cancel)?;
        if let Some(store) = self.open(key)? {
            return Ok(Built {
                store,
                origin: Origin::Reused,
            });
        }
        self.sweep(&format!("{}.", key.stem()))?;
        let temp = self.temp_path(&key.stem());
        let written =
            StoreWriter::create(&temp, &key.hex(), source, &self.limits, self.codec).and_then(|mut writer| {
                build(&mut writer)?;
                writer.finish()
            });
        if let Err(err) = written {
            let _ = std::fs::remove_file(&temp);
            return Err(err);
        }
        let path = self.path_of(key);
        std::fs::rename(&temp, &path).map_err(|e| DataError::io(&path, e))?;
        self.sync_dir()?;
        let store = Store::open(&path)?;
        Ok(Built {
            store,
            origin: Origin::Built,
        })
    }

    /// A new temporary file's path for the file `name`: `<name>.<pid>-<n>.tmp`.
    pub(crate) fn temp_path(&self, name: &str) -> PathBuf {
        self.root.join(format!(
            "{name}.{}-{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ))
    }

    /// The lock file `name` (a store's `<key stem>.lock`, a source manifest's), waited for
    /// at most `build_wait`, or until `cancel`.
    pub(crate) fn lock(&self, name: &str, cancel: Option<&CancelToken>) -> Result<BuildLock, DataError> {
        let path = self.root.join(name);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| DataError::io(&path, e))?;
        let wait = self.limits.build_wait;
        let start = Instant::now();
        let mut pause = Duration::from_millis(1);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(BuildLock(file)),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => return Err(DataError::io(&path, e)),
            }
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return Err(DataError::Cancelled { at: Box::default() });
            }
            let waited = start.elapsed();
            if waited >= wait {
                let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
                return Err(DataError::Limit {
                    limit: "build_wait",
                    max: ms(wait),
                    found: ms(waited),
                    at: None,
                });
            }
            std::thread::sleep(pause.min(wait - waited));
            pause = (pause * 2).min(Duration::from_millis(50));
        }
    }

    /// Deletes the temporary files named `<prefix>...tmp`, left by writers whose process died
    /// (the caller holds their lock, so no live writer has one).
    pub(crate) fn sweep(&self, prefix: &str) -> Result<(), DataError> {
        let entries = std::fs::read_dir(&self.root).map_err(|e| DataError::io(&self.root, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| DataError::io(&self.root, e))?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(prefix) && name.ends_with(".tmp") {
                match std::fs::remove_file(entry.path()) {
                    Err(e) if e.kind() != ErrorKind::NotFound => return Err(DataError::io(&entry.path(), e)),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Syncs the directory, so the rename survives a crash of the system.
    #[cfg(unix)]
    fn sync_dir(&self) -> Result<(), DataError> {
        let sync = |root: &Path| File::open(root).and_then(|dir| dir.sync_all());
        sync(&self.root).map_err(|e| DataError::io(&self.root, e))
    }

    /// Windows makes a rename durable without a directory sync (and cannot open one).
    #[cfg(not(unix))]
    #[allow(clippy::unnecessary_wraps)]
    fn sync_dir(&self) -> Result<(), DataError> {
        Ok(())
    }
}
