//! A face the application supplies goes before the same face in the font package (decision
//! application-fonts-first-2026-12-29): by face, for measuring and for the files a rasteriser is
//! handed alike; the package's other cuts of the family stay. The application's files are made up
//! from the package's, their advances changed so that a width says which file measured it.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use ooxml_base::Style;
use ooxml_fonts::testing::{
    font_folder, repo_office, repo_office_tables, repo_office_with, BoxFace, MadeCut, REPO_BUNDLE,
};
use ooxml_fonts::{
    DrawingFonts, DrawingIndex, DrawnFile, FaceResolver, Folder, Location, OfficeTables, WordFontOptions,
};
use ooxml_fonts::{NamedFace, WordFonts};
use std::path::Path;
use std::sync::Arc;

/// One and a half times as wide.
const WIDE: u32 = 1500;

fn made<'a>(from: &'a str, names: (&'a str, &'a str), weight: u16) -> MadeCut<'a> {
    MadeCut {
        from,
        names,
        weight,
        advances: WIDE,
    }
}

/// The tables of an application that has `files` (name, bytes), and its folder.
fn supplied(name: &str, files: &[(&str, Vec<u8>)]) -> (Arc<OfficeTables>, String) {
    let folder = font_folder(&format!("application-{name}"), files);
    (repo_office_with(std::slice::from_ref(&folder)), folder)
}

fn face(office: &Arc<OfficeTables>, family: &str) -> Arc<NamedFace> {
    FaceResolver::new(Default::default(), Arc::clone(office)).face(family)
}

/// A line's width in ems.
fn width(office: &Arc<OfficeTables>, family: &str, style: Style) -> f64 {
    let face = face(office, family);
    let table = face.table().unwrap();
    let units: u32 = "The harbour committee"
        .chars()
        .map(|c| table.advance(c, style).unwrap())
        .sum();
    f64::from(units) / f64::from(table.units_per_em)
}

/// How much wider `family` is than without the application's files.
fn wider(office: &Arc<OfficeTables>, family: &str, style: Style) -> f64 {
    let ratio = width(office, family, style) / width(&repo_office_tables(), family, style);
    (ratio * 100.0).round() / 100.0
}

/// The package's files drawn with, by name, with how each is filed.
fn package(office: &Arc<OfficeTables>) -> Vec<DrawnFile> {
    let drawn = office.folders().unwrap().drawn();
    let name = |path: &str| Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
    let of_package = drawn.into_iter().filter(|f| f.path.starts_with(REPO_BUNDLE));
    of_package
        .map(|f| DrawnFile {
            path: name(&f.path),
            filed: f.filed,
        })
        .collect()
}

const STYLES: [Style; 4] = [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC];

#[test]
fn the_supplied_cut_is_used_and_the_packages_for_the_others() {
    let regular = made("OpenSans-Regular.ttf", ("Open Sans", "Regular"), 400);
    let (office, _) = supplied("one", &[("theirs.ttf", regular.file())]);
    assert_eq!(STYLES.map(|s| wider(&office, "Open Sans", s)), [1.5, 1.0, 1.0, 1.0]);
    let found = face(&office, "Open Sans");
    assert!(found.supplied && !found.apart);
    let cuts = [(false, false), (true, false), (false, true), (true, true)].map(|(b, i)| found.cut(b, i));
    assert_eq!(cuts.map(|c| c.weight), [400, 700, 400, 700]);
    assert!(cuts.iter().all(|c| !c.thickened && !c.slanted));
    // the file it replaces is not drawn with, its others are, as they are
    let rest = package(&office);
    let open: Vec<&str> = rest
        .iter()
        .map(|f| f.path.as_str())
        .filter(|f| f.starts_with("OpenSans"))
        .collect();
    assert_eq!(open.len(), 7, "{open:?}");
    assert!(!open.contains(&"OpenSans-Regular.ttf"));
    assert!(rest.iter().all(|f| f.filed.is_empty()));
    // other families and weights are as they were
    for family in ["Lato", "Open Sans Light", "Raleway", "Calibri"] {
        assert!(!face(&office, family).supplied, "{family}");
        assert_eq!(wider(&office, family, Style::REGULAR), 1.0, "{family}");
    }
    // who asks the tables alone, a chart and a metafile, gets the same file's widths
    let ask = |o: &OfficeTables| {
        let widths = [o.metrics_for("Open Sans"), o.own_face("Open Sans"), o.cut("Open Sans")];
        widths.map(|t| t.unwrap().advance('H', Style::REGULAR).unwrap())
    };
    let (own, before) = (ask(&office), ask(repo_office()));
    assert!(
        own.iter().zip(before).all(|(a, b)| a.abs_diff(b * 3 / 2) <= 1),
        "{own:?} {before:?}"
    );
}

#[test]
fn a_named_weight_is_a_face_of_its_own() {
    let light = made("OpenSans-Light.ttf", ("Open Sans", "Light"), 300);
    let (office, _) = supplied("light", &[("light.ttf", light.file())]);
    for name in ["Open Sans Light", "open sans light", "OpenSans-Light"] {
        assert_eq!(wider(&office, name, Style::REGULAR), 1.5, "{name}");
        assert_eq!(face(&office, name).cut(false, false).weight, 300, "{name}");
    }
    assert_eq!(STYLES.map(|s| wider(&office, "Open Sans", s)), [1.0; 4]);
    assert_eq!(wider(&office, "Open Sans SemiBold", Style::REGULAR), 1.0);
}

/// A static cut of a family the package has as a variable file: that file stays for the weights
/// left, each filed by itself so that a rasteriser finds the bold in it.
#[test]
fn a_static_cut_takes_one_weight_of_a_variable_file() {
    let regular = made("OpenSans-Regular.ttf", ("Raleway", "Regular"), 400);
    let (office, _) = supplied("static", &[("raleway.ttf", regular.file())]);
    let plain = repo_office_tables();
    let own = width(&office, "Raleway", Style::REGULAR);
    assert!(
        (own - 1.5 * width(&plain, "Open Sans", Style::REGULAR)).abs() < 0.01,
        "{own}"
    );
    let bold = width(&office, "Raleway", Style::BOLD) / width(&plain, "Raleway", Style::BOLD);
    assert!((bold - 1.0).abs() < 0.001, "{bold}");
    let found = face(&office, "Raleway");
    assert_eq!(
        (found.cut(false, false).weight, found.cut(true, false).weight),
        (400, 700)
    );
    assert!(!found.cut(true, false).thickened);
    assert_eq!(wider(&office, "Raleway Light", Style::REGULAR), 1.0);
    // a weight supplied without its italic has the variable file's
    let light = made("OpenSans-Light.ttf", ("Raleway", "Light"), 300);
    let (thin, _) = supplied("static-light", &[("light.ttf", light.file())]);
    let italic = face(&thin, "Raleway Light").cut(false, true);
    assert_eq!((italic.weight, italic.slanted), (300, false));
    let rest = package(&office);
    let filed = |name: &str| rest.iter().find(|f| f.path == name).unwrap().filed.clone();
    assert_eq!(
        filed("Raleway[wght].ttf")[0].weights,
        [100, 200, 300, 500, 600, 700, 800, 900]
    );
    assert!(filed("Raleway-Italic[wght].ttf").is_empty());
}

/// A variable file replaces every static cut on its axis, upright; the italics stay.
#[test]
fn a_variable_file_takes_every_weight_on_its_axis() {
    let every = made("Raleway[wght].ttf", ("Open Sans", "Thin"), 100);
    let (office, folder) = supplied("variable", &[("open.ttf", every.file())]);
    for (name, style) in [
        ("Open Sans", Style::REGULAR),
        ("Open Sans", Style::BOLD),
        ("Open Sans Light", Style::REGULAR),
        ("Open Sans SemiBold", Style::REGULAR),
    ] {
        assert!(face(&office, name).supplied, "{name}");
        assert!(wider(&office, name, style) > 1.2, "{name}");
    }
    assert_eq!(wider(&office, "Open Sans", Style::ITALIC), 1.0);
    let found = face(&office, "Open Sans");
    assert_eq!(
        (found.cut(false, false).weight, found.cut(true, false).weight),
        (400, 700)
    );
    let rest = package(&office);
    let open: Vec<&str> = rest
        .iter()
        .map(|f| f.path.as_str())
        .filter(|f| f.starts_with("OpenSans"))
        .collect();
    assert_eq!(open.len(), 4, "{open:?}");
    assert!(open.iter().all(|f| f.contains("Italic")), "{open:?}");
    let first = office.folders().unwrap().drawn().remove(0);
    assert_eq!(first.path, format!("{folder}/open.ttf"));
}

/// A face Office has and the package stands in for: its file measures it, though a table of it is
/// known, and the stand-in's cuts are used for the ones not supplied, under its name.
#[test]
fn a_supplied_office_face_is_measured_from_its_file() {
    let regular = made("Carlito-Regular.ttf", ("Calibri", "Regular"), 400);
    let (office, _) = supplied("calibri", &[("calibri.ttf", regular.file())]);
    assert_eq!(STYLES.map(|s| wider(&office, "Calibri", s)), [1.5, 1.0, 1.0, 1.0]);
    assert_eq!(face(&office, "Calibri").names[0], "Calibri");
    let rest = package(&office);
    let bold = rest.iter().find(|f| f.path == "Carlito-Bold.ttf").unwrap();
    let families: Vec<Option<&str>> = bold.filed.iter().map(|f| f.family.as_deref()).collect();
    assert_eq!(families, [None, Some("Calibri")]);
    // an unknown family is laid out and drawn in it too
    assert_eq!(wider(&office, "Nosuchface", Style::REGULAR), 1.5);
    // the line a file and its table give is the same, its gap too
    let line = |o: &OfficeTables| {
        o.metrics_for("Calibri")
            .map(|t| (t.ascender, t.descender, t.line_gap))
            .unwrap()
    };
    assert_eq!(line(&office), line(repo_office()));
}

/// The application's own version of a stand-in draws the Office face's text, each glyph at the
/// Office face's advance.
#[test]
fn a_supplied_stand_in_draws_at_the_widths_of_the_face_named() {
    let carlito = made("Carlito-Regular.ttf", ("Carlito", "Regular"), 400);
    let (office, _) = supplied("carlito", &[("carlito.ttf", carlito.file())]);
    let calibri = face(&office, "Calibri");
    assert!(calibri.apart && !calibri.supplied);
    assert_eq!(wider(&office, "Calibri", Style::REGULAR), 1.0);
    assert_eq!(wider(&office, "Carlito", Style::REGULAR), 1.5);
    // the same version: nothing to place apart
    let same = std::fs::read(format!("{REPO_BUNDLE}/Carlito-Regular.ttf")).unwrap();
    let (office, _) = supplied("carlito-same", &[("carlito.ttf", same)]);
    assert!(!face(&office, "Calibri").apart && face(&office, "Carlito").supplied);
}

/// Of two files with one face the first is used, for measuring and for drawing: by folder as
/// given, then by name.
#[test]
fn of_two_copies_the_first_is_used_always() {
    let cut = |advances| MadeCut {
        advances,
        ..made("OpenSans-Regular.ttf", ("Open Sans", "Regular"), 400)
    };
    let one = font_folder(
        "application-one",
        &[("b.ttf", cut(1500).file()), ("a.ttf", cut(1200).file())],
    );
    let two = font_folder("application-two", &[("0.ttf", cut(1300).file())]);
    for (roots, first, scale) in [
        ([one.clone(), two.clone()], format!("{one}/a.ttf"), 1.2),
        ([two.clone(), one.clone()], format!("{two}/0.ttf"), 1.3),
    ] {
        let office = repo_office_with(&roots);
        assert_eq!(wider(&office, "Open Sans", Style::REGULAR), scale);
        assert_eq!(office.folders().unwrap().drawn()[0].path, first);
    }
}

/// A file that cannot be used is named, and the package's face stays, measured and drawn.
#[test]
fn a_damaged_file_is_told_and_the_packages_face_stays() {
    let whole = made("OpenSans-Regular.ttf", ("Open Sans", "Regular"), 400).file();
    let short = whole[..whole.len() / 2].to_vec();
    let bold = made("OpenSans-Bold.ttf", ("Open Sans", "Bold"), 700).file();
    let (office, folder) = supplied(
        "damaged",
        &[
            ("bold.ttf", bold),
            ("none.ttf", b"no font".to_vec()),
            ("short.ttf", short),
        ],
    );
    let folders = office.folders().unwrap();
    assert_eq!(
        folders.unusable(),
        ["none.ttf", "short.ttf"].map(|f| format!("{folder}/{f}"))
    );
    assert_eq!(STYLES.map(|s| wider(&office, "Open Sans", s)), [1.0, 1.5, 1.0, 1.0]);
    let drawn: Vec<String> = folders.drawn().into_iter().map(|f| f.path).collect();
    assert_eq!(drawn[0], format!("{folder}/bold.ttf"));
    assert!(!drawn
        .iter()
        .any(|f| f.ends_with("short.ttf") || f.ends_with("none.ttf")));
    assert!(drawn.iter().any(|f| f.ends_with("OpenSans-Regular.ttf")));
}

/// What a developer is told: the file and version of each cut, and the mix with the package's.
#[test]
fn the_mix_of_two_versions_is_said_in_one_line() {
    let regular = made("OpenSans-Regular.ttf", ("Open Sans", "Regular"), 400);
    let own = made("Tinos-Regular.ttf", ("Harbour Serif", "Regular"), 400);
    let (office, folder) = supplied("said", &[("open.ttf", regular.file()), ("harbour.ttf", own.file())]);
    let said = office.folders().unwrap().said();
    assert_eq!(said.len(), 1, "{said:?}");
    let start = format!("the application's fonts are used for Open Sans: regular from {folder}/open.ttf (");
    assert!(said[0].starts_with(&start), "{said:?}");
    assert!(
        said[0].contains("; from the font package: bold, bold italic, italic, weight 300,"),
        "{said:?}"
    );
    assert!(said[0].ends_with("(Version 3.003)"), "{said:?}");
}

/// Two readings of an application's folders are never the same tables, whatever their bundle.
#[test]
fn tables_with_other_folders_are_other_tables() {
    let cut = made("OpenSans-Regular.ttf", ("Open Sans", "Regular"), 400).file();
    let (one, _) = supplied("equal-one", &[("a.ttf", cut.clone())]);
    let (two, _) = supplied("equal-two", &[("a.ttf", cut)]);
    let again = one.with_application(Arc::clone(one.folders().unwrap()));
    assert!(*one == again && *one == *one.clone());
    assert!(*one != *two && *one != **repo_office() && **repo_office() != *two);
    let resolver = |o: &Arc<OfficeTables>| FaceResolver::new(Default::default(), Arc::clone(o));
    assert!(resolver(&one) != resolver(&two) && resolver(&one) == resolver(&Arc::new(again)));
}

/// Word: a face the application supplies is laid out and drawn with before an installed one and
/// before Word's own bundle's; a cut it does not supply is the installed one.
#[test]
fn word_takes_an_applications_face_before_an_installed_one() {
    let regular = made("OpenSans-Regular.ttf", ("Open Sans", "Regular"), 400);
    let own = font_folder("application-word", &[("Open Sans.ttf", regular.file())]);
    let at = |location, path: &str| Folder {
        location,
        path: path.to_owned(),
    };
    let folders = [
        at(Location::Application, &own),
        at(Location::Folder, REPO_BUNDLE),
        at(Location::WordBundle, REPO_BUNDLE),
    ];
    let store = Arc::new(ooxml_fonts::testing::RepoDisk);
    let options = WordFontOptions::default;
    let laid = WordFonts::new(store.clone(), &folders, &[], Default::default(), options());
    let index = Arc::new(DrawingIndex::new(store, &folders));
    let drawing = DrawingFonts::new(index, &[], Default::default(), options());
    let theirs = |family: &str, bold: bool| {
        let face = drawing.drawing_face(family, bold, false).unwrap();
        let ooxml_fonts::LayoutFace::Sfnt(measured) = laid.resolve(family, bold, false).face.unwrap() else {
            panic!("no file of {family}");
        };
        assert_eq!(face.source(), measured.source(), "{family} {bold}");
        face.source().starts_with(&own)
    };
    assert!(theirs("Open Sans", false) && !theirs("Open Sans", true) && !theirs("Lato", false));
}

/// `file` with these words of its `OS/2` table, by their place in it.
fn reaching(mut file: Vec<u8>, words: &[(usize, i16)]) -> Vec<u8> {
    let long = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    let tables = usize::from(u16::from_be_bytes([file[4], file[5]]));
    let entry = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|at| &file[*at..at + 4] == b"OS/2");
    let table = long(entry.unwrap() + 8);
    for (at, value) in words {
        file[table + at..table + at + 2].copy_from_slice(&value.to_be_bytes());
    }
    file
}

/// Where a line stands is the supplied file's to say, by the numbers Windows reads: not the row's
/// measured of another version of the face, nor its `hhea` metrics (decision
/// text-reaches-2026-12-30).
#[test]
fn a_supplied_face_reaches_as_its_own_file_says() {
    let win = [(62, 0x40), (74, 1500), (76, 500)];
    let typo = [(62, 0xc0), (68, 1200), (70, -400), (72, 300), (74, 1500), (76, 500)];
    let cut = |family| made("OpenSans-Regular.ttf", (family, "Regular"), 400).file();
    let bold = |family| made("OpenSans-Bold.ttf", (family, "Bold"), 700).file();
    let upright = Style::REGULAR;
    let variable = std::fs::read(Path::new(REPO_BUNDLE).join("Raleway[wght].ttf")).unwrap();
    let (office, _) = supplied(
        "reach",
        &[
            ("a.ttf", reaching(cut("Harbour Sans"), &win)),
            ("b.ttf", reaching(cut("Consolas"), &typo)),
            ("c.ttf", reaching(bold("Arial"), &win)),
            ("d.ttf", reaching(variable, &typo)),
            ("e.ttf", reaching(bold("Harbour Sans"), &typo)),
            ("f.ttf", reaching(cut("Helvetica Neue"), &win)),
        ],
    );
    let ems = |up: f64, down: f64, em: f64| Some((up / em, down / em));
    assert_eq!(office.reach("Harbour Sans", upright), ems(1500.0, 500.0, 2048.0));
    assert_eq!(
        office.reach("Consolas", upright),
        ems(1500.0, 400.0, 2048.0),
        "not its row's"
    );
    // each cut by its own file, a bold italic of a family without one by the bold's
    for style in [Style::BOLD, Style::BOLD_ITALIC] {
        assert_eq!(office.reach("Harbour Sans", style), ems(1500.0, 400.0, 2048.0));
    }
    assert_eq!(office.reach("Harbour Sans", Style::ITALIC), ems(1500.0, 500.0, 2048.0));
    // the bold alone is theirs: the upright stands as Arial's
    assert_eq!(office.reach("Arial", Style::BOLD), ems(1500.0, 500.0, 2048.0));
    assert_eq!(office.reach("Arial", upright), ems(1854.0, 434.0, 2048.0));
    // variable, with a line gap: its hhea metrics
    assert_eq!(office.reach("Raleway", upright), ems(940.0, 234.0, 1000.0));
    // theirs, not the Arial that stands in for it
    let own = face(&office, "Helvetica Neue");
    assert!(own.supplied && own.stand_in().is_none());
    assert_eq!(office.reach("Helvetica Neue", upright), ems(1500.0, 500.0, 2048.0));
    // without the application's files
    let plain = repo_office();
    assert_eq!(plain.reach("Harbour Sans", upright), None);
    assert_eq!(plain.reach("Consolas", upright), ems(1884.0, 514.0, 2048.0));
}

fn boxes<'a>(family: &'a str, typographic: Option<(&'a str, &'a str)>, advance: i16) -> BoxFace<'a> {
    BoxFace {
        family,
        typographic,
        class: (400, 5),
        height: 1000,
        advance,
        kern: None,
    }
}

/// Faces of one typographic family, weight and style: the file a name is drawn from is the one its
/// table was read from, whichever is first in the folder and however the name is written.
#[test]
fn a_name_is_drawn_from_the_file_it_is_measured_from() {
    let regular = boxes("Harbour", None, 1200).file();
    let display = boxes("Harbour Display", Some(("Harbour", "Display")), 900).file();
    for (name, first, second) in [("one", "a.ttf", "b.ttf"), ("two", "b.ttf", "a.ttf")] {
        let files = [(first, regular.clone()), (second, display.clone())];
        let (office, folder) = supplied(&format!("drawn-by-{name}"), &files);
        let folders = office.folders().unwrap();
        for (family, file, advance) in [
            ("Harbour", first, 1200),
            ("Harbour Display", second, 900),
            ("harbour display", second, 900),
        ] {
            let found = face(&office, family);
            assert_eq!(
                found.table().unwrap().advance('n', Style::REGULAR),
                Some(advance),
                "{family}"
            );
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let cut = found.cut(bold, italic);
                // both have no italic: slanted, whichever way it is asked for
                for asked in [cut.italic, italic] {
                    let drawn = folders.drawn_by(family, (cut.weight, 5, asked));
                    assert_eq!(
                        drawn,
                        Some((&*format!("{folder}/{file}"), 0)),
                        "{family} {bold} {italic}"
                    );
                }
            }
        }
        assert_eq!(folders.drawn_by("Harbour", (300, 5, false)), None);
        assert_eq!(folders.drawn_by("Nosuchface", (400, 5, false)), None);
    }
}

/// A supplied Display cut is no copy of the package's regular, which stays, measured and drawn.
#[test]
fn a_supplied_display_cut_leaves_the_packages_regular() {
    let display = boxes("Open Sans Display", Some(("Open Sans", "Display")), 900).file();
    let (office, folder) = supplied("display", &[("display.ttf", display)]);
    assert_eq!(STYLES.map(|s| wider(&office, "Open Sans", s)), [1.0; 4]);
    assert!(!face(&office, "Open Sans").supplied && face(&office, "Open Sans Display").supplied);
    let folders = office.folders().unwrap();
    let drawn = |family| folders.drawn_by(family, (400, 5, false)).unwrap().0;
    assert!(drawn("Open Sans").ends_with("/OpenSans-Regular.ttf"));
    assert_eq!(drawn("Open Sans Display"), format!("{folder}/display.ttf"));
}

/// PowerPoint kerns a static face by its `kern` table and a viewer by its `GPOS` feature: a
/// supplied file's pairs of both are known, and only the first are laid out with.
#[test]
fn a_supplied_static_face_has_the_pairs_a_viewer_kerns_it_by() {
    use ooxml_fonts::KerningSource;
    let kerned = BoxFace {
        kern: Some((-100, -160)),
        ..boxes("Harbour", None, 1200)
    };
    let (office, _) = supplied("kerned", &[("kerned.ttf", kerned.file())]);
    let found = face(&office, "Harbour");
    let kern = |source| found.table().unwrap().kern_from(source, 'A', 'V', Style::REGULAR);
    assert_eq!(kern(KerningSource::POWERPOINT), -100);
    assert_eq!(kern(KerningSource::WORD), -100);
    assert_eq!(kern(KerningSource::FEATURE), -160);
}
