//! Owns: whether a font folder (or the library, or the font bundle) is on a slow file system
//! -- WSL's mounts of Windows drives (9p, drvfs) and network file systems -- read from a
//! mount table in `/proc/self/mountinfo`'s form ([`mounts`], [`slow_mount`]), and the
//! warning that says so once per process per folder ([`SlowChecks`]).
//!
//! Rasterising opens a face's file again for every run of text it shapes, and the folders are
//! walked and their headers read for a measurement that misses the caches. On the local disk
//! an open is microseconds; on these mounts every open crosses to another machine or the
//! Windows host, and a slide that rasterises in a fraction of a second takes seconds. Nothing
//! in the output says so; the warning does, and says what to do.
//!
//! Must not: read the mount table or resolve a path itself (its caller hands both in), or log
//! (it returns the warnings).

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

/// File system types where every file open crosses to another machine or to a Windows host,
/// with what they are. `fuse.*` types are FUSE mounts, named by the program serving them.
pub const SLOW_TYPES: [(&str, &str); 24] = [
    ("9p", "WSL's mount of a Windows drive (9p)"),
    ("drvfs", "WSL's mount of a Windows drive (drvfs)"),
    ("nfs", "a network file system (NFS)"),
    ("nfs4", "a network file system (NFS)"),
    ("cifs", "a network file system (SMB/CIFS)"),
    ("smb3", "a network file system (SMB)"),
    ("smbfs", "a network file system (SMB)"),
    ("afs", "a network file system (AFS)"),
    ("ceph", "a network file system (CephFS)"),
    ("glusterfs", "a network file system (GlusterFS)"),
    ("lustre", "a network file system (Lustre)"),
    ("davfs", "a network file system (WebDAV)"),
    ("fuse.sshfs", "a network file system (SSHFS)"),
    ("fuse.rclone", "a network file system (rclone)"),
    ("fuse.s3fs", "a network file system (s3fs)"),
    ("fuse.goofys", "a network file system (goofys)"),
    ("fuse.gcsfuse", "a network file system (Cloud Storage FUSE)"),
    ("fuse.blobfuse", "a network file system (BlobFuse)"),
    ("fuse.blobfuse2", "a network file system (BlobFuse)"),
    ("fuse.juicefs", "a network file system (JuiceFS)"),
    ("fuse.glusterfs", "a network file system (GlusterFS)"),
    ("fuse.ceph-fuse", "a network file system (CephFS)"),
    ("fuse.davfs2", "a network file system (WebDAV)"),
    (
        "fuse.grpcfuse",
        "a host folder shared into a container (Docker Desktop)",
    ),
];

/// What a slow file system type is, or `None` for one that is not slow.
#[must_use]
pub fn slow_type(kind: &str) -> Option<&'static str> {
    SLOW_TYPES.iter().find(|(k, _)| *k == kind).map(|(_, what)| *what)
}

/// One mount: where it is mounted, its file system type and its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// The mount point.
    pub point: String,
    /// The file system type.
    pub kind: String,
    /// The source (a device, a server's share).
    pub source: String,
}

/// A mountinfo path field: spaces, tabs, newlines and backslashes are octal escapes.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let digits = bytes.get(i + 1..i + 4).filter(|d| d.iter().all(u8::is_ascii_digit));
        match digits.and_then(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 8).ok()) {
            Some(code) if byte == b'\\' => {
                out.push(code);
                i += 4;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Every mount of a mountinfo file's `text` (proc(5)): field 5, and the two fields after the
/// `-` separator. A line without them is skipped.
#[must_use]
pub fn mounts(text: &str) -> Vec<Mount> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(dash) = fields.iter().skip(6).position(|f| *f == "-").map(|k| k + 6) else {
            continue;
        };
        let (Some(point), Some(kind), Some(source)) = (fields.get(4), fields.get(dash + 1), fields.get(dash + 2))
        else {
            continue;
        };
        out.push(Mount {
            point: unescape(point),
            kind: (*kind).to_owned(),
            source: unescape(source),
        });
    }
    out
}

/// The mount `path` is on -- the longest mount point it is under -- when its type is slow
/// ([`SLOW_TYPES`]); else `None`.
#[must_use]
pub fn slow_mount<'t>(path: &str, table: &'t [Mount]) -> Option<&'t Mount> {
    let mut best: Option<&Mount> = None;
    for mount in table {
        let under = path == mount.point
            || path.starts_with(&format!("{}/", mount.point.trim_end_matches('/')))
            || mount.point == "/";
        if under && best.is_none_or(|b| mount.point.len() > b.point.len()) {
            best = Some(mount);
        }
    }
    best.filter(|mount| slow_type(&mount.kind).is_some())
}

/// The warning for `what` (`"font folder"`, `"font bundle"`, `"package"`) at `path`, on
/// `mount`.
#[must_use]
pub fn warning(what: &str, path: &str, mount: &Mount) -> String {
    let extra = if what == "package" {
        " For the library itself, install the environment on the local disk too."
    } else {
        ""
    };
    format!(
        "{what} {path} is on {} ({}, {} mounted at {}): every font file opened there crosses to the other \
         side, which makes measuring and rasterising slow -- seconds a slide. Keep it on the local disk: copy \
         the fonts into this machine's, container's or WSL's own file system (bake them into the image, or copy \
         them to a local folder at start) and point OOXML_FONT_DIRS or font_dirs there.{extra}",
        slow_type(&mount.kind).unwrap_or(&mount.kind),
        mount.kind,
        mount.source,
        mount.point,
    )
}

/// The paths checked already, each warned about at most once.
#[derive(Debug, Default)]
pub struct SlowChecks {
    checked: Mutex<HashSet<(String, String)>>,
}

impl SlowChecks {
    /// Nothing checked yet.
    #[must_use]
    pub fn new() -> SlowChecks {
        SlowChecks::default()
    }

    /// The warnings for those of `paths` not checked before as `what` that are on a slow
    /// file system of `table`; `resolve` gives a path's real path (links resolved), `None`
    /// where it cannot.
    pub fn check(
        &self,
        what: &str,
        paths: &[String],
        table: &[Mount],
        resolve: impl Fn(&str) -> Option<String>,
    ) -> Vec<String> {
        let fresh: Vec<&String> = {
            let mut checked = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
            paths
                .iter()
                .filter(|path| checked.insert((what.to_owned(), (*path).clone())))
                .collect()
        };
        fresh
            .into_iter()
            .filter_map(|path| {
                let real = resolve(path)?;
                slow_mount(&real, table).map(|mount| warning(what, path, mount))
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// A made-up mount table: a local root, WSL's C: drive, a WSL 1 drive, an NFS share, a
    /// folder with a space in its name on SMB, and a local mount under the NFS one.
    const MOUNTINFO: &str = "\
22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw
40 22 0:50 / /mnt/c rw,noatime - 9p C:\\134 rw,dirsync
41 22 0:51 / /mnt/wsl1 rw - drvfs D: rw
42 22 0:52 / /srv/fonts rw shared:7 master:2 - nfs4 server:/export/fonts rw
43 22 0:53 / /mnt/team\\040share rw - cifs //host/team rw
44 42 8:2 / /srv/fonts/local rw - ext4 /dev/sdb1 rw
not a mount line
";

    fn table() -> Vec<Mount> {
        mounts(MOUNTINFO)
    }

    #[test]
    fn the_mount_table_is_read_with_its_escapes() {
        let t = table();
        assert_eq!(t.len(), 6);
        assert_eq!(t[1].source, "C:\\");
        assert_eq!(t[3].kind, "nfs4");
        assert_eq!(t[4].point, "/mnt/team share");
    }

    #[test]
    fn the_longest_mount_point_decides() {
        let t = table();
        for (path, kind) in [
            ("/mnt/c/Users/someone/fonts", "9p"),
            ("/mnt/wsl1/fonts", "drvfs"),
            ("/srv/fonts/office", "nfs4"),
            ("/mnt/team share/fonts", "cifs"),
        ] {
            assert_eq!(slow_mount(path, &t).unwrap().kind, kind, "{path}");
        }
        for path in ["/usr/share/fonts", "/srv/fonts/local/x", "/mnt/cdrom"] {
            assert!(slow_mount(path, &t).is_none(), "{path}");
        }
    }

    #[test]
    fn each_path_is_warned_about_once() {
        let t = table();
        let checks = SlowChecks::new();
        let paths = vec!["/mnt/c/fonts".to_owned(), "/usr/share/fonts".to_owned()];
        let warned = checks.check("font folder", &paths, &t, |p| Some(p.to_owned()));
        assert_eq!(warned.len(), 1);
        assert!(warned[0].starts_with(
            "font folder /mnt/c/fonts is on WSL's mount of a Windows drive (9p) (9p, C:\\ mounted at /mnt/c)"
        ));
        assert!(warned[0].contains("OOXML_FONT_DIRS"));
        assert!(checks
            .check("font folder", &paths, &t, |p| Some(p.to_owned()))
            .is_empty());
        // the same path as another kind of thing is its own check
        let package = checks.check("package", &paths[..1], &t, |p| Some(p.to_owned()));
        assert!(package[0].ends_with("install the environment on the local disk too."));
    }

    #[test]
    fn nothing_is_said_without_a_table() {
        let checks = SlowChecks::new();
        assert!(checks
            .check("font folder", &["/mnt/c/fonts".to_owned()], &[], |p| Some(p.to_owned()))
            .is_empty());
    }
}
