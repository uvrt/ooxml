//! A picture an SVG links to outside itself is never opened, whatever the link looks like and
//! wherever the SVG comes in (made-up pictures in a temporary folder).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ooxml_raster::inline::inline_metafile_images;
use ooxml_raster::{rasterise, FontSet, RasterOptions};
use std::path::{Path, PathBuf};

/// A folder of its own, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("ooxml-links-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path.canonicalize().unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A made-up picture: 4 x 4 px, green.
fn picture() -> Vec<u8> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(4, 4).unwrap();
    pixmap.fill(resvg::tiny_skia::Color::from_rgba8(0, 128, 0, 255));
    pixmap.encode_png().unwrap()
}

/// Whether drawing `svg` leaves any pixel.
fn draws(svg: &str) -> bool {
    let raster = rasterise(svg, &FontSet::empty(), &RasterOptions::default()).unwrap();
    raster.premultiplied().iter().any(|b| *b != 0)
}

/// The two elements that link to a picture, as a drawing's content.
fn linking(href: &str) -> [String; 2] {
    [
        format!(r#"<image width="8" height="8" href="{href}"/>"#),
        format!(
            r#"<filter id="f" x="0" y="0" width="1" height="1"><feImage href="{href}"/></filter><rect width="8" height="8" filter="url(#f)"/>"#
        ),
    ]
}

fn document(content: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">{content}</svg>"#)
}

/// `path` from the working folder.
fn relative(path: &Path) -> String {
    let up = "../".repeat(std::env::current_dir().unwrap().components().count() - 1);
    format!("{up}{}", path.strip_prefix("/").unwrap_or(path).display())
}

#[test]
fn a_linked_file_is_not_drawn() {
    let folder = Folder::new("named");
    let plain = folder.0.join("made up.png");
    let percent = folder.0.join("made%20up.png");
    let svg = folder.0.join("made-up.svg");
    std::fs::write(&plain, picture()).unwrap();
    std::fs::write(&percent, picture()).unwrap();
    std::fs::write(&svg, document(r#"<rect width="8" height="8"/>"#)).unwrap();
    let mut links = vec![
        percent.display().to_string(),
        format!("file://{}", percent.display()),
        format!("file://{}", plain.display()),
        plain.display().to_string(),
        svg.display().to_string(),
    ];
    if cfg!(unix) {
        links.push(relative(&plain));
    }
    let mut drawn = Vec::new();
    for link in &links {
        for content in linking(link) {
            if draws(&document(&content)) {
                drawn.push(content);
            }
        }
    }
    assert!(drawn.is_empty(), "drawn from files: {drawn:#?}");
    // the same picture held in the document draws
    let held = format!("data:image/png;base64,{}", ooxml_base::base64::encode(&picture()));
    for content in linking(&held) {
        assert!(draws(&document(&content)), "{content}");
    }
}

/// A metafile's drawing is written inline in the page's SVG, where links are read at the top
/// level: a picture there that links to a file draws nothing either.
#[test]
fn a_file_linked_from_a_picture_written_inline_is_not_drawn() {
    let folder = Folder::new("inline");
    let file = folder.0.join("made-up.png");
    std::fs::write(&file, picture()).unwrap();
    for content in linking(&file.display().to_string()) {
        let inner = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" data-ooxml-metafile="gdi" viewBox="0 0 8 8">{content}</svg>"#
        );
        let page = document(&format!(
            r#"<image width="8" height="8" href="data:image/svg+xml;base64,{}"/>"#,
            ooxml_base::base64::encode(inner.as_bytes())
        ));
        let page = inline_metafile_images(&page);
        assert!(page.contains("made-up.png"), "written inline");
        assert!(!draws(&page), "{content}");
    }
}

/// Not opened at all, rather than opened and not drawn: nobody reads a named pipe linked to
/// (its writer waits for a reader; a read would get a whole picture, so nothing hangs).
#[cfg(unix)]
#[test]
fn a_linked_file_is_not_opened() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let folder = Folder::new("pipe");
    let pipe = folder.0.join("made-up.png");
    assert!(std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap()
        .success());
    let read = Arc::new(AtomicBool::new(false));
    let writer = std::thread::spawn({
        let (pipe, read) = (pipe.clone(), Arc::clone(&read));
        move || {
            // opens once somebody opens it to read
            let mut to = std::fs::OpenOptions::new().write(true).open(pipe).unwrap();
            read.store(true, Ordering::SeqCst);
            let _ = std::io::Write::write_all(&mut to, &picture());
        }
    });
    let [image, _] = linking(&pipe.display().to_string());
    let drawn = draws(&document(&image));
    let opened = read.load(Ordering::SeqCst);
    if !opened {
        // let the writer go
        let _ = std::fs::read(&pipe);
    }
    writer.join().unwrap();
    assert!(!opened && !drawn, "opened {opened}, drawn {drawn}");
}

/// The library code that reads and draws an SVG names no way to a file, a process or the
/// network, and ours reads an SVG only with options that follow no link.
#[test]
fn no_library_code_opens_a_link() {
    fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    let mut search = |folder: PathBuf, words: &[&str], but: &str| {
        let mut files = Vec::new();
        sources(&folder, &mut files);
        assert!(!files.is_empty(), "{}", folder.display());
        for file in files.iter().filter(|f| !f.ends_with(but)) {
            let text = std::fs::read_to_string(file).unwrap();
            found.extend(
                words
                    .iter()
                    .filter(|w| text.contains(**w))
                    .map(|w| format!("{}: {w}", file.display())),
            );
        }
    };
    // the programs beside the libraries (src/main.rs) are not built here
    for library in ["usvg", "resvg"] {
        let words = ["std::fs", "fs::", "File::", "std::net", "std::process", "std::env"];
        search(
            root.join("third_party").join(library).join("src"),
            &words,
            "src/main.rs",
        );
    }
    // `reading_options` is where usvg's own defaults are taken
    let words = [
        "usvg::Options::default()",
        "ImageHrefResolver::default()",
        "default_string_resolver",
    ];
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let source = entry.unwrap().path().join("src");
        if source.is_dir() {
            search(source, &words, "ooxml-raster/src/raster.rs");
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}
