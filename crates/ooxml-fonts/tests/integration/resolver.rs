//! One answer to a face name: a weight's own cut however it is spelt, from a folder, the
//! bundle or a variable face; what a name nothing holds gets; and which of two files that
//! differ is used. The rules are PowerPoint's
//! (`crates/ooxml-oracle/powerpoint/observations/named-weights.json`); the folders' files are
//! made up from the bundle's (`ooxml_fonts::testing::MadeCut`).

#![allow(clippy::unwrap_used)]

use ooxml_base::Style;
use ooxml_fonts::testing::{font_folder, repo_office, repo_office_tables, MadeCut, RepoDisk};
use ooxml_fonts::{FaceResolver, FolderTables, NamedFace, Standing};
use std::sync::Arc;

fn resolver(name: &str, cuts: &[MadeCut<'_>]) -> FaceResolver {
    let files: Vec<(String, Vec<u8>)> = cuts
        .iter()
        .map(|c| (format!("{}{}.ttf", c.names.0, c.names.1), c.file()))
        .collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, f)| (n.as_str(), f.clone())).collect();
    let folder = font_folder(name, &files);
    let tables = FolderTables::application(Arc::new(RepoDisk), std::slice::from_ref(&folder));
    // the files are read when asked for: ask before the folder goes
    let resolver = FaceResolver::new(Default::default(), repo_office_tables(), Some(Arc::new(tables)));
    for cut in cuts {
        let full = format!("{} {}", cut.names.0, cut.names.1);
        let postscript = format!("{}-{}", cut.names.0.replace(' ', ""), cut.names.1);
        for name in [cut.names.0.to_owned(), postscript, full] {
            let _ = resolver.face(&name);
        }
    }
    let _ = std::fs::remove_dir_all(folder);
    resolver
}

fn bare() -> FaceResolver {
    FaceResolver::new(Default::default(), repo_office_tables(), None)
}

fn width(face: &NamedFace, style: Style) -> u32 {
    let table = face.table().unwrap();
    "The harbour committee"
        .chars()
        .map(|c| table.advance(c, style).unwrap())
        .sum()
}

fn open_sans(sub: &str, weight: u16, advances: u32) -> MadeCut<'_> {
    MadeCut {
        from: "OpenSans-Regular.ttf",
        names: ("Open Sans", sub),
        weight,
        advances,
    }
}

#[test]
fn a_weight_in_a_folder_is_measured_and_drawn_as_itself_in_any_spelling() {
    let r = resolver(
        "weights",
        &[open_sans("Medium", 500, 960), open_sans("ExtraBold", 800, 1040)],
    );
    let regular = width(&r.face("Open Sans"), Style::REGULAR);
    for (name, weight, scale) in [
        ("Open Sans Medium", 500, 0.96),
        ("open sans medium", 500, 0.96),
        ("OpenSans-Medium", 500, 0.96),
        ("Open Sans ExtraBold", 800, 1.04),
        ("Open Sans Extrabold", 800, 1.04),
    ] {
        let face = r.face(name);
        assert_eq!(face.standing, Standing::Own, "{name}");
        assert!(!face.apart, "{name}");
        assert_eq!(&face.names[..1], [name]);
        assert!(face.names.iter().any(|n| n == "Open Sans"), "{name}: {:?}", face.names);
        let ratio = f64::from(width(&face, Style::REGULAR)) / f64::from(regular);
        assert!((ratio - scale).abs() < 0.002, "{name}: {ratio}");
        // no bold cut: a bold run is the same face; no italic one: slanted
        assert_eq!(
            (face.cut(false, false).weight, face.cut(true, false).weight),
            (weight, weight)
        );
        assert!(!face.table().unwrap().has_bold_widths());
        assert!(face.cut(false, true).slanted && !face.cut(false, false).slanted);
    }
}

/// A second family, a face whose weight class is no multiple of 100, and "X Bold" as a name.
#[test]
fn every_family_is_looked_up_alike() {
    let made = |sub, weight, advances| MadeCut {
        from: "Tinos-Regular.ttf",
        names: ("Harbour Serif", sub),
        weight,
        advances,
    };
    let r = resolver(
        "family",
        &[
            made("Thin", 250, 900),
            made("Bold", 700, 1100),
            open_sans("Bold", 700, 1080),
        ],
    );
    assert_eq!(r.face("Harbour Serif Thin").cut(false, false).weight, 200);
    assert_eq!(r.face("Harbour Serif Bold").cut(false, false).weight, 700);
    assert_eq!(r.face("Open Sans Bold").standing, Standing::Own);
    // the family's own name reaches what is held, nearest the style
    let family = r.face("Harbour Serif");
    assert_eq!((family.standing, family.cut(false, false).weight), (Standing::Own, 200));
}

#[test]
fn a_variable_faces_named_instances_are_its_weights() {
    // the bundle's Raleway and Noto Sans JP, whose files' default instances are Thin
    let r = bare();
    let thin = width(&r.face("Raleway Thin"), Style::REGULAR);
    let mut last = 0;
    for (name, weight) in [
        ("Raleway Thin", 100),
        ("Raleway Light", 300),
        ("Raleway SemiBold", 600),
        ("Raleway Black", 900),
    ] {
        let face = r.face(name);
        assert_eq!(
            (face.standing, face.cut(false, false).weight),
            (Standing::Own, weight),
            "{name}"
        );
        assert_eq!(face.cut(true, false).weight, weight, "{name} bold");
        let own = width(&face, Style::REGULAR);
        assert!(own > last, "{name}");
        last = own;
    }
    // the family's own name is its regular, not the default instance
    let regular = width(&r.face("Raleway"), Style::REGULAR);
    assert!(thin < regular && regular < width(&r.face("Raleway SemiBold"), Style::REGULAR));

    // a folder's: its family is its regular and its bold, not the default instance
    let r = resolver(
        "variable",
        &[MadeCut {
            from: "Raleway[wght].ttf",
            names: ("Harbour Grotesk", "Thin"),
            weight: 100,
            advances: 1000,
        }],
    );
    let family = r.face("Harbour Grotesk");
    let near = |a: u32, b: u32| f64::from(a.abs_diff(b)) < 0.004 * f64::from(b);
    assert!(near(width(&family, Style::REGULAR), regular));
    assert!(near(
        width(&family, Style::BOLD),
        width(&bare().face("Raleway"), Style::BOLD)
    ));
    assert_eq!(
        (family.cut(false, false).weight, family.cut(true, false).weight),
        (400, 700)
    );
}

/// The bundle's static weights (decision open-sans-weights-2026-12-24): each found by its own
/// name however it is spelt, with its own italic; a bold run stays the weight's own cut. A
/// folder's other copy of one is not used.
#[test]
fn the_bundles_static_weights_are_found_by_their_names() {
    let r = resolver("bundled", &[open_sans("Light", 300, 1500)]);
    let regular = width(&r.face("Open Sans"), Style::REGULAR);
    for (name, weight) in [
        ("Open Sans Light", 300),
        ("open sans light", 300),
        ("OpenSans-Light", 300),
        ("Open Sans SemiBold", 600),
        ("Open Sans Semibold", 600),
    ] {
        let face = r.face(name);
        assert_eq!((face.standing, face.apart), (Standing::Own, false), "{name}");
        assert_eq!(
            (face.cut(false, false).weight, face.cut(true, false).weight),
            (weight, weight),
            "{name}"
        );
        assert_eq!(width(&face, Style::REGULAR) < regular, weight < 400, "{name}");
        assert_eq!(
            width(&face, Style::BOLD),
            width(&face, Style::REGULAR),
            "{name}: bold is the same cut"
        );
        if name.starts_with("OpenSans-") {
            continue; // a PostScript name is one cut's alone
        }
        for bold in [false, true] {
            let italic = face.cut(bold, true);
            assert_eq!(
                (italic.weight, italic.italic, italic.slanted),
                (weight, true, false),
                "{name}"
            );
            assert!(
                width(&face, Style::new(bold, true)) < width(&face, Style::REGULAR),
                "{name}: the italic's own widths"
            );
        }
    }
}

#[test]
fn a_weight_nothing_holds_is_the_familys_upright_and_an_unknown_face_calibri() {
    let r = bare();
    let calibri = width(&r.face("Calibri"), Style::REGULAR);
    for name in [
        "Open Sans Medium",
        "Open Sans ExtraBold",
        "Open Sans Demibold",
        "Open Sans Bold",
    ] {
        let face = r.face(name);
        assert_eq!((face.standing, face.apart), (Standing::Upright, false), "{name}");
        assert!(std::ptr::eq(
            face.table().unwrap(),
            repo_office().bundle_faces()["open sans"].as_ref()
        ));
        assert_eq!(
            (face.cut(false, false).weight, face.cut(true, false).weight),
            (400, 700),
            "{name}"
        );
    }
    for name in ["Nosuchface", "Nosuchface Light"] {
        let face = r.face(name);
        assert_eq!(
            (face.standing, width(&face, Style::REGULAR)),
            (Standing::Missing, calibri)
        );
        assert_eq!(face.names.last().unwrap(), "Carlito");
    }
    // a second name's stand-in does not come before the chain's next name
    assert_eq!(
        r.stack(&["Nosuchface", "Alsonosuch", "Arial"]).unwrap(),
        "Nosuchface, Calibri, Carlito, Alsonosuch, Arial, Arimo, sans-serif"
    );
}

/// A cut whose widths are known and whose file is not held is drawn in the nearest one, each
/// glyph placed, its bold too where it has none; a family measured to its substitute's widths
/// flows.
#[test]
fn a_known_cut_is_drawn_apart_in_the_nearest_held() {
    let r = bare();
    for (name, standing, apart, weights) in [
        ("Lato Light", Standing::Drawn, true, (400, 400)),
        ("Lato Black", Standing::Drawn, true, (700, 700)),
        ("Arial Black", Standing::Drawn, true, (700, 700)),
        ("Calibri Light", Standing::Substitute, true, (400, 400)),
        ("Calibri", Standing::Substitute, false, (400, 700)),
        ("Cambria", Standing::Substitute, true, (400, 700)),
        ("Lato", Standing::Own, false, (400, 700)),
    ] {
        let face = r.face(name);
        let drawn = (face.cut(false, false).weight, face.cut(true, false).weight);
        assert_eq!((face.standing, face.apart, drawn), (standing, apart, weights), "{name}");
    }
}

#[test]
fn the_bundles_copy_wins_over_a_folders_that_differs() {
    let made = open_sans("Regular", 400, 1500);
    let r = resolver("copies", &[made]);
    let own = repo_office().bundle_faces()["open sans"].as_ref();
    assert!(std::ptr::eq(r.face("Open Sans").table().unwrap(), own));
}

/// The names of a folder are read once, with many decks asking at the same time.
#[test]
fn a_folders_names_are_read_once_for_every_deck() {
    let folder = font_folder("shared", &[("light.ttf", open_sans("Medium", 500, 960).file())]);
    let tables = Arc::new(FolderTables::application(
        Arc::new(RepoDisk),
        std::slice::from_ref(&folder),
    ));
    let answers: Vec<_> = std::thread::scope(|s| {
        let ask = || {
            let r = FaceResolver::new(Default::default(), repo_office_tables(), Some(Arc::clone(&tables)));
            r.face("Open Sans Medium")
        };
        let threads: Vec<_> = (0..8).map(|_| s.spawn(ask)).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let first = answers[0].table().unwrap();
    assert!(answers.iter().all(|a| std::ptr::eq(a.table().unwrap(), first)));
    let _ = std::fs::remove_dir_all(folder);
}

/// Bold in a cut that has no bold of its own is that cut, thickened below class 600: of a folder's
/// static files by the file's class, of a variable face by the weight drawn; never where the family
/// has a bold.
#[test]
fn a_cut_with_no_bold_is_thickened_by_the_weight_it_is_drawn_at() {
    let r = resolver(
        "thickened",
        &[
            open_sans("Medium", 500, 960),
            open_sans("Demi", 600, 960),
            open_sans("ExtraBold", 800, 1040),
        ],
    );
    let bold = |family: &str| {
        let face = r.face(family);
        let (plain, bold) = (face.cut(false, false), face.cut(true, false));
        assert!(!plain.thickened, "{family}");
        (bold.weight, bold.thickened)
    };
    for (family, weight, thickened) in [
        ("Open Sans Medium", 500, true),
        ("Open Sans Demi", 600, false),
        ("Open Sans ExtraBold", 800, false),
        ("Open Sans Light", 300, true),
        ("Open Sans SemiBold", 600, false),
        // variable faces' weights, and their families, which have a bold
        ("Raleway Light", 300, true),
        ("Raleway SemiBold", 600, false),
        ("Noto Sans JP Medium", 500, true),
        ("Raleway", 700, false),
        ("Noto Sans JP", 700, false),
        ("Open Sans", 700, false),
        // Office's: a bold of the same widths is a bold, an East Asian face's repeated ones are not
        ("Courier New", 700, false),
        ("Arial", 700, false),
        ("MS Gothic", 400, true),
        ("Impact", 400, true),
    ] {
        assert_eq!(bold(family), (weight, thickened), "{family}");
    }
}
