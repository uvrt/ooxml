//! Owns: which font folders Word's layout finds faces in on a machine, in Word's order
//! ([`FolderWalks::word_folders`]): the application's own folders (`font_dirs`, else
//! [`FONT_DIRS_ENV`]: [`Machine::user_font_dirs`]) with the folders under them, then the
//! operating system's folders, Word's own bundle and Office's cloud-font cache
//! ([`WordPlaces`], from a [`Machine`]). And the walks of those folders, kept while no folder of them changed
//! ([`FolderWalks`]).
//!
//! Where the places are, as measured against Word for Mac:
//!
//! 1. **macOS's own folders**, `/System/Library/Fonts` (and `Supplemental`), `/Library/Fonts`,
//!    `~/Library/Fonts` ([`MACOS_FONT_DIRS`]), each read as it is (not walked);
//! 2. **Word's bundle**, `Microsoft Word.app/Contents/Resources/DFonts` ([`WORD_FONTS`]), where
//!    Office keeps Aptos, Calibri, Cambria and some two hundred faces macOS does not list --
//!    Word lays out with macOS's copy of a face both have, and draws with its bundle's
//!    ([`crate::catalogue::WORD_PREFER_BUNDLE`], [`crate::drawing`]);
//! 3. **Office's cloud-font cache** ([`OFFICE_CLOUD_FONTS`] under the home folder), one folder
//!    per family Office downloaded (Aptos Display lives only there).
//!
//! Elsewhere no Word runs to say otherwise: the usual system folders, each walked, so a face is
//! measured from the file the rasteriser draws it with.
//!
//! Must not: read the environment or the file system itself (a [`Machine`] is handed in, and
//! folders are listed through the [`FontStore`] port), or hold global state (a [`FolderWalks`]
//! is its owner's).

use crate::catalogue::{Folder, Location};
use crate::folders::{sort_paths, walk};
use crate::store::FontStore;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

/// The environment variable naming an application's own font folders, separated as the
/// platform separates paths (`:`; `;` on Windows).
pub const FONT_DIRS_ENV: &str = "OOXML_FONT_DIRS";

/// Word's own fonts, inside the application bundle.
pub const WORD_FONTS: &str = "/Applications/Microsoft Word.app/Contents/Resources/DFonts";

/// Office for Mac's cache of the faces it downloads on demand, under the home folder.
pub const OFFICE_CLOUD_FONTS: &str = "Library/Group Containers/UBF8T346G9.Office/FontCache/4/CloudFonts";

/// macOS's font folders in the order its own font list reads them (`~` the home folder).
pub const MACOS_FONT_DIRS: [&str; 4] = [
    "/System/Library/Fonts",
    "/System/Library/Fonts/Supplemental",
    "/Library/Fonts",
    "~/Library/Fonts",
];

/// The operating system a [`Machine`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// macOS: Word's places, as measured.
    MacOs,
    /// Windows.
    Windows,
    /// Linux and every other system.
    Other,
}

/// What the folder policy reads of a machine, handed in by its caller (which reads the
/// environment): the platform, the home folder, `WINDIR` and [`FONT_DIRS_ENV`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    /// The operating system.
    pub platform: Platform,
    /// The user's home folder (`HOME`; `USERPROFILE` on Windows).
    pub home: String,
    /// `WINDIR` (Windows; `None`: `C:/Windows`).
    pub windir: Option<String>,
    /// The value of [`FONT_DIRS_ENV`] (`None`: unset).
    pub font_dirs: Option<String>,
}

/// Where Word's layout finds faces after an application's own folders, in its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordPlaces {
    /// The operating system's folders.
    pub system: Vec<String>,
    /// Whether each system folder is read with the folders under it (elsewhere than macOS).
    pub walk_system: bool,
    /// Word's bundle (macOS).
    pub bundle: Option<String>,
    /// Office's cloud-font cache, whose family folders come last (macOS).
    pub cloud: Option<String>,
}

impl Machine {
    /// `path` with a leading `~` as the home folder.
    #[must_use]
    pub fn expand(&self, path: &str) -> String {
        if path == "~" {
            return self.home.clone();
        }
        match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
            Some(rest) => format!("{}/{rest}", self.home.trim_end_matches(['/', '\\'])),
            None => path.to_owned(),
        }
    }

    /// The folders [`FONT_DIRS_ENV`] names, in its order: entries trimmed, empty ones
    /// skipped, `~` expanded; none where it is unset.
    #[must_use]
    pub fn env_font_dirs(&self) -> Vec<String> {
        let separator = if self.platform == Platform::Windows { ';' } else { ':' };
        self.font_dirs
            .as_deref()
            .unwrap_or_default()
            .split(separator)
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(|part| self.expand(part))
            .collect()
    }

    /// An application's own font folders: `given` when it is given (an empty list is "none",
    /// and the environment is not read), else [`Machine::env_font_dirs`]; `~` expanded. They
    /// are searched before the operating system's folders, added to them, never in their
    /// place.
    #[must_use]
    pub fn user_font_dirs(&self, given: Option<&[String]>) -> Vec<String> {
        match given {
            Some(given) => given.iter().map(|path| self.expand(path)).collect(),
            None => self.env_font_dirs(),
        }
    }

    /// Where Word's layout finds faces on this machine.
    ///
    /// Known differences from the rasteriser's "system fonts" (fontdb's `load_system_fonts`),
    /// kept because the layout's are the measured or the production ones: on Linux fontdb asks
    /// fontconfig, which may name folders beyond these four (the order of these is
    /// fontconfig's default `fonts.conf`'s); on Windows it also reads
    /// `AppData/Roaming/Microsoft/Windows/Fonts`; on macOS it walks `/Library/Fonts` and
    /// `/System/Library/Fonts` and reads `/System/Library/AssetsV2` and
    /// `/Network/Library/Fonts`, where Word's measured order reads the four folders below.
    #[must_use]
    pub fn word_places(&self) -> WordPlaces {
        let home = self.home.trim_end_matches(['/', '\\']);
        match self.platform {
            Platform::MacOs => WordPlaces {
                system: MACOS_FONT_DIRS.iter().map(|path| self.expand(path)).collect(),
                walk_system: false,
                bundle: Some(WORD_FONTS.to_owned()),
                cloud: Some(format!("{home}/{OFFICE_CLOUD_FONTS}")),
            },
            Platform::Windows => WordPlaces {
                system: vec![
                    format!("{}/Fonts", self.windir.as_deref().unwrap_or("C:/Windows")),
                    format!("{home}/AppData/Local/Microsoft/Windows/Fonts"),
                ],
                walk_system: true,
                bundle: None,
                cloud: None,
            },
            Platform::Other => WordPlaces {
                system: vec![
                    "/usr/share/fonts".to_owned(),
                    "/usr/local/share/fonts".to_owned(),
                    format!("{home}/.local/share/fonts"),
                    format!("{home}/.fonts"),
                ],
                walk_system: true,
                bundle: None,
                cloud: None,
            },
        }
    }
}

/// One walk kept: every folder it found with its modification time, and the folders.
type Walk = (Vec<(String, i128)>, Vec<String>);

/// The folder walks and cloud-cache listings, kept per root.
///
/// Every text measurement asks for the folders, and a walk reads every entry of every folder:
/// on a slow mount (a network share, WSL's 9p) that was most of a run. So a root's walk is
/// kept with the modification time of every folder it found, and reused while those times
/// stand: one stamp per folder, none per file. A file added or removed anywhere changes its
/// folder's time (not its parent's, which is why every folder is checked); a new subfolder
/// changes its parent's. What a folder's time does not show -- a file rewritten in place, a
/// change within one tick of a coarse clock -- [`FolderWalks::forget`] picks up.
#[derive(Debug, Default)]
pub struct FolderWalks {
    walks: Mutex<HashMap<String, Walk>>,
    clouds: Mutex<HashMap<String, (i128, Vec<String>)>>,
}

fn modified(store: &dyn FontStore, folder: &str) -> Option<i128> {
    store.stamp(folder).map(|stamp| stamp.modified_ns)
}

impl FolderWalks {
    /// No walk kept yet.
    #[must_use]
    pub fn new() -> FolderWalks {
        FolderWalks::default()
    }

    /// Forget every walk and listing, so the next call reads the folders afresh.
    pub fn forget(&self) {
        self.walks.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.clouds.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// `root` and every folder under it (sorted after the root; a link to a folder listed,
    /// not descended), from the walk kept while no folder of it changed; none where `root` is
    /// not a folder.
    pub fn folders_under(&self, store: &dyn FontStore, root: &str) -> Vec<String> {
        let walks = || self.walks.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = walks().get(root).cloned();
        if let Some((stamps, folders)) = kept {
            if stamps
                .iter()
                .all(|(folder, time)| modified(store, folder) == Some(*time))
            {
                return folders;
            }
        }
        let Some(folders) = walk(store, root) else {
            walks().remove(root);
            return Vec::new();
        };
        let stamps: Option<Vec<(String, i128)>> = folders
            .iter()
            .map(|folder| Some((folder.clone(), modified(store, folder)?)))
            .collect();
        match stamps {
            Some(stamps) => walks().insert(root.to_owned(), (stamps, folders.clone())),
            None => walks().remove(root),
        };
        folders
    }

    /// Every folder of `roots` that is one, each followed by the folders under it
    /// ([`FolderWalks::folders_under`]); each folder once.
    pub fn with_subfolders(&self, store: &dyn FontStore, roots: &[String]) -> Vec<String> {
        let mut seen = HashSet::new();
        roots
            .iter()
            .flat_map(|root| self.folders_under(store, root))
            .filter(|path| seen.insert(path.clone()))
            .collect()
    }

    /// The family folders of a cloud-font cache at `root`, sorted; none where it is absent.
    /// Kept while the cache folder's own time stands (a family downloaded is a new folder).
    pub fn cloud_families(&self, store: &dyn FontStore, root: &str) -> Vec<String> {
        let Some(time) = modified(store, root) else {
            return Vec::new();
        };
        let clouds = || self.clouds.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((kept, families)) = clouds().get(root) {
            if *kept == time {
                return families.clone();
            }
        }
        if store.entries(root).is_none() {
            return Vec::new();
        }
        let mut families: Vec<String> = store.subfolders(root).into_iter().map(|(path, _)| path).collect();
        sort_paths(&mut families);
        clouds().insert(root.to_owned(), (time, families.clone()));
        families
    }

    /// Every folder Word's layout searches, in its order: `user` (an application's own folders,
    /// [`Location::Application`]) with the folders under them, before what happens to be
    /// installed (decision application-fonts-first-2026-12-29); then `places`' system folders
    /// (each with the folders under it where [`WordPlaces::walk_system`]), Word's bundle
    /// ([`Location::WordBundle`]) and the cloud cache's families.
    pub fn word_folders(&self, store: &dyn FontStore, places: &WordPlaces, user: &[String]) -> Vec<Folder> {
        let folder = |path: String| Folder {
            location: Location::Folder,
            path,
        };
        let own = self.with_subfolders(store, user).into_iter();
        let mut out: Vec<Folder> = own
            .map(|path| Folder {
                location: Location::Application,
                path,
            })
            .collect();
        for root in &places.system {
            if places.walk_system {
                out.extend(self.folders_under(store, root).into_iter().map(folder));
            } else {
                out.push(folder(root.clone()));
            }
        }
        out.extend(places.bundle.iter().map(|path| Folder {
            location: Location::WordBundle,
            path: path.clone(),
        }));
        if let Some(cloud) = &places.cloud {
            out.extend(self.cloud_families(store, cloud).into_iter().map(folder));
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::store::{FileStamp, FontFile};
    use crate::FontError;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// Folders by path with their modification times; a folder's subfolders are the paths one
    /// component under it. Made-up paths only.
    #[derive(Default)]
    struct Tree {
        folders: Mutex<BTreeMap<String, i128>>,
        links: HashSet<String>,
    }

    impl Tree {
        fn of(paths: &[&str]) -> Tree {
            let tree = Tree::default();
            for path in paths {
                tree.add(path);
            }
            tree
        }
        fn add(&self, path: &str) {
            self.folders.lock().unwrap().insert(path.to_owned(), 1);
        }
        fn touch(&self, path: &str) {
            *self.folders.lock().unwrap().get_mut(path).unwrap() += 1;
        }
    }

    impl FontStore for Tree {
        fn entries(&self, folder: &str) -> Option<Vec<String>> {
            self.folders.lock().unwrap().contains_key(folder).then(Vec::new)
        }
        fn open(&self, path: &str) -> Result<Box<dyn FontFile + '_>, FontError> {
            Err(FontError::Store(path.to_owned()))
        }
        fn read(&self, path: &str) -> Result<Arc<[u8]>, FontError> {
            Err(FontError::Store(path.to_owned()))
        }
        fn stamp(&self, path: &str) -> Option<FileStamp> {
            let modified_ns = *self.folders.lock().unwrap().get(path)?;
            Some(FileStamp { modified_ns, size: 0 })
        }
        fn subfolders(&self, folder: &str) -> Vec<(String, bool)> {
            let prefix = format!("{folder}/");
            self.folders
                .lock()
                .unwrap()
                .keys()
                .filter(|p| p.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/')))
                .map(|p| (p.clone(), !self.links.contains(p)))
                .collect()
        }
    }

    fn machine(platform: Platform, font_dirs: Option<&str>) -> Machine {
        Machine {
            platform,
            home: "/home/someone".to_owned(),
            windir: None,
            font_dirs: font_dirs.map(str::to_owned),
        }
    }

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn the_environment_variable_is_a_path_list() {
        let m = machine(Platform::Other, Some("/fonts/a::  ~/b  :"));
        assert_eq!(m.env_font_dirs(), ["/fonts/a", "/home/someone/b"]);
        assert_eq!(m.user_font_dirs(None), ["/fonts/a", "/home/someone/b"]);
        assert!(machine(Platform::Other, None).env_font_dirs().is_empty());
        let windows = machine(Platform::Windows, Some("C:/one;D:/two"));
        assert_eq!(windows.env_font_dirs(), ["C:/one", "D:/two"]);
    }

    #[test]
    fn an_explicit_list_wins_over_the_environment_even_empty() {
        let m = machine(Platform::Other, Some("/fonts/env"));
        assert_eq!(m.user_font_dirs(Some(&strings(&["~/given"]))), ["/home/someone/given"]);
        assert!(m.user_font_dirs(Some(&[])).is_empty());
    }

    #[test]
    fn word_places_per_platform() {
        let mac = machine(Platform::MacOs, None).word_places();
        assert_eq!(mac.system[3], "/home/someone/Library/Fonts");
        assert_eq!(mac.bundle.as_deref(), Some(WORD_FONTS));
        assert_eq!(
            mac.cloud.as_deref(),
            Some("/home/someone/Library/Group Containers/UBF8T346G9.Office/FontCache/4/CloudFonts")
        );
        assert!(!mac.walk_system);
        let linux = machine(Platform::Other, None).word_places();
        assert_eq!(
            linux.system,
            [
                "/usr/share/fonts",
                "/usr/local/share/fonts",
                "/home/someone/.local/share/fonts",
                "/home/someone/.fonts"
            ]
        );
        assert!(linux.walk_system && linux.bundle.is_none() && linux.cloud.is_none());
        let windows = Machine {
            windir: Some("D:/Win".to_owned()),
            ..machine(Platform::Windows, None)
        };
        assert_eq!(windows.word_places().system[0], "D:/Win/Fonts");
    }

    #[test]
    fn words_order_starts_with_the_applications_folders_and_marks_the_bundle() {
        let tree = Tree::of(&[
            "/s1",
            "/s1/deep",
            "/bundle",
            "/cloud",
            "/cloud/Lato",
            "/cloud/Aptos Display",
            "/app",
            "/app/sub",
        ]);
        let walks = FolderWalks::new();
        let mac = WordPlaces {
            system: strings(&["/s1", "/s2"]),
            walk_system: false,
            bundle: Some("/bundle".to_owned()),
            cloud: Some("/cloud".to_owned()),
        };
        let found = walks.word_folders(&tree, &mac, &strings(&["/app", "/missing", "/app"]));
        let paths: Vec<&str> = found.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "/app",
                "/app/sub",
                "/s1",
                "/s2",
                "/bundle",
                "/cloud/Aptos Display",
                "/cloud/Lato"
            ]
        );
        let of = |location| -> Vec<&str> {
            let found = found.iter().filter(|f| f.location == location);
            found.map(|f| f.path.as_str()).collect()
        };
        assert_eq!(of(Location::WordBundle), ["/bundle"]);
        assert_eq!(of(Location::Application), ["/app", "/app/sub"]);
        let linux = WordPlaces {
            system: strings(&["/s1", "/s2"]),
            walk_system: true,
            bundle: None,
            cloud: None,
        };
        let walked: Vec<String> = walks
            .word_folders(&tree, &linux, &[])
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(walked, ["/s1", "/s1/deep"]);
    }

    #[test]
    fn a_walk_is_kept_until_a_folder_at_any_depth_changes() {
        let tree = Tree::of(&["/f", "/f/a", "/f/a/deep", "/f/b"]);
        let walks = FolderWalks::new();
        assert_eq!(walks.folders_under(&tree, "/f"), ["/f", "/f/a", "/f/a/deep", "/f/b"]);
        // a new folder without its parent's time changing is not seen ...
        tree.add("/f/b/new");
        assert_eq!(walks.folders_under(&tree, "/f").len(), 4);
        // ... until the parent's time moves, however deep it is
        tree.touch("/f/b");
        assert!(walks.folders_under(&tree, "/f").contains(&"/f/b/new".to_owned()));
        tree.add("/f/a/deep/deeper");
        assert_eq!(walks.folders_under(&tree, "/f").len(), 5);
        walks.forget();
        assert_eq!(walks.folders_under(&tree, "/f").len(), 6);
        // a root that appears later is seen
        assert!(walks.folders_under(&tree, "/later").is_empty());
        tree.add("/later");
        assert_eq!(walks.folders_under(&tree, "/later"), ["/later"]);
    }

    #[test]
    fn a_link_to_a_folder_is_listed_not_descended() {
        let mut tree = Tree::of(&["/f", "/f/link", "/f/link/inside", "/f/real", "/f/real/inside"]);
        tree.links.insert("/f/link".to_owned());
        let walks = FolderWalks::new();
        assert_eq!(
            walks.folders_under(&tree, "/f"),
            ["/f", "/f/link", "/f/real", "/f/real/inside"]
        );
    }

    #[test]
    fn the_cloud_cache_is_one_folder_per_family_kept_while_its_time_stands() {
        let tree = Tree::of(&["/cloud", "/cloud/Lato"]);
        let walks = FolderWalks::new();
        assert!(walks.cloud_families(&tree, "/missing").is_empty());
        assert_eq!(walks.cloud_families(&tree, "/cloud"), ["/cloud/Lato"]);
        tree.add("/cloud/Aptos Display");
        assert_eq!(walks.cloud_families(&tree, "/cloud"), ["/cloud/Lato"]);
        tree.touch("/cloud");
        assert_eq!(
            walks.cloud_families(&tree, "/cloud"),
            ["/cloud/Aptos Display", "/cloud/Lato"]
        );
    }
}
