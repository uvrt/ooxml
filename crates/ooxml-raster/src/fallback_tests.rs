//! Which face each glyph of a text is drawn in, and where, with the bundle's faces.

use crate::budget::Ledger;
use crate::raster::parse;
use crate::{Families, FontLoader, FontSet, RasterOptions};
use std::path::PathBuf;
use std::sync::OnceLock;

fn files() -> Vec<PathBuf> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).collect();
    files.retain(|p| p.extension().is_some_and(|e| e == "ttf"));
    files.sort();
    files
}

fn set_of(files: &[PathBuf]) -> FontSet {
    let mut loader = FontLoader::new(Families::platform_default());
    for file in files {
        loader.file(file).unwrap();
    }
    loader.build()
}

pub(crate) fn fonts() -> &'static FontSet {
    static FONTS: OnceLock<FontSet> = OnceLock::new();
    FONTS.get_or_init(|| set_of(&files()))
}

/// A glyph drawn: its text, its face, its number there and its x.
type Drawn = (String, String, u32, f32);

fn drawn_with(set: &FontSet, text: &str, attributes: &str) -> Vec<Drawn> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="60"><text x="0" y="40" xml:space="preserve" font-size="20" {attributes}>{text}</text></svg>"#
    );
    let tree = parse(&svg, None, &Ledger::default(), set, &RasterOptions::default()).unwrap();
    let database = set.database();
    let mut out = Vec::new();
    for node in tree.root().children() {
        let usvg::Node::Text(text) = node else { continue };
        for glyph in text.layouted().iter().flat_map(|span| &span.positioned_glyphs) {
            let face = database.face(glyph.font).unwrap().post_script_name.clone();
            out.push((glyph.text.clone(), face, glyph.id.0, glyph.outline_transform().tx));
        }
    }
    out
}

fn drawn(text: &str, attributes: &str) -> Vec<Drawn> {
    drawn_with(fonts(), text, attributes)
}

/// The faces of `text`'s characters, each run of one face once.
fn faces(drawn: &[Drawn]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (text, face, ..) in drawn {
        match out.last_mut() {
            Some((last, run)) if last == face => run.push_str(text),
            _ => out.push((face.clone(), text.clone())),
        }
    }
    out
}

fn named(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(f, t)| ((*f).to_owned(), (*t).to_owned()))
        .collect()
}

const STYLES: [(&str, &str, &str); 4] = [
    ("", "OpenSans-Regular", "Tinos-Regular"),
    (r#"font-weight="bold""#, "OpenSans-Bold", "Tinos-Bold"),
    (r#"font-style="italic""#, "OpenSans-Italic", "Tinos-Italic"),
    (
        r#"font-weight="bold" font-style="italic""#,
        "OpenSans-BoldItalic",
        "Tinos-BoldItalic",
    ),
];

/// A line with an arrow its face lacks: the arrow alone from Times New Roman's twin, in the
/// line's weight and slant (`symbol-fallback.json`), and the letters after it where their own
/// face's advances and the arrow's one em put them.
#[test]
fn only_the_missing_character_leaves_the_lines_face() {
    for (style, own, fallback) in STYLES {
        let attributes = format!(r#"font-family="Open Sans" {style}"#);
        let line = drawn("Plan → go", &attributes);
        assert_eq!(faces(&line), named(&[(own, "Plan "), (fallback, "→"), (own, " go")]));
        let before = drawn("Plan ", &attributes);
        let after = drawn(" go", &attributes);
        assert_eq!(line[..5], before[..]);
        let arrow = line[5].3;
        for (glyph, alone) in line[6..].iter().zip(&after) {
            assert_eq!((&glyph.0, &glyph.1, glyph.2), (&alone.0, &alone.1, alone.2));
            assert!((glyph.3 - (arrow + 20.0 + alone.3)).abs() < 0.001, "{style} {glyph:?}");
        }
        let start = drawn("Plan . ", &attributes);
        assert!((arrow - start[5].3).abs() < 0.001, "{style}");
    }
}

/// Several characters missing, each from the face chosen for it, whichever comes first.
#[test]
fn each_missing_character_has_its_own_face() {
    let bold = r#"font-family="Open Sans" font-weight="bold""#;
    let (own, times, symbols) = ("OpenSans-Bold", "Tinos-Bold", "NotoSansJP-Thin");
    assert_eq!(
        faces(&drawn("a → b ✓ c ≤ →", bold)),
        named(&[
            (own, "a "),
            (times, "→"),
            (own, " b "),
            (symbols, "✓"),
            (own, " c ≤ "),
            (times, "→")
        ])
    );
    assert_eq!(
        faces(&drawn("a ✓→ b", bold)),
        named(&[(own, "a "), (symbols, "✓"), (times, "→"), (own, " b")])
    );
}

/// What no other face has is the maths face's, in every style; what another has is not, nor an
/// Arabic letter but in a text that names the face.
#[test]
fn the_maths_face_draws_only_what_no_other_has() {
    for (style, own, _) in STYLES {
        for ch in "⟶⟵⟷↻↺⇑⇓⇕⟹⟸⟲⟳↩↪≔⟨𝑥".chars() {
            let line = drawn(&format!("a {ch} b"), &format!(r#"font-family="Open Sans" {style}"#));
            let sign = ch.to_string();
            let wanted = [(own, "a "), ("NotoSansMath-Regular", sign.as_str()), (own, " b")];
            assert_eq!(faces(&line), named(&wanted), "{style}");
        }
        for ch in "⇒⇔⊆∈ℝ✓①◆".chars() {
            let line = drawn(&ch.to_string(), &format!(r#"font-family="Open Sans" {style}"#));
            assert_ne!(line[0].1, "NotoSansMath-Regular", "{ch}");
            assert_ne!(line[0].2, 0, "{ch}");
        }
    }
    for ch in ["س", "\u{1EE00}"] {
        let line = drawn(&format!("a{ch}"), r#"font-family="Open Sans""#);
        assert!(line.iter().any(|g| g.0 == ch && g.2 == 0), "{line:?}");
        let asked = drawn(ch, r#"font-family="Noto Sans Math""#);
        assert_eq!((asked[0].1.as_str(), asked[0].2 == 0), ("NotoSansMath-Regular", false));
    }
}

/// A character no face has is the face's own missing glyph; the letters around it, and a
/// missing character after it, are drawn as without it.
#[test]
fn a_character_no_face_has_changes_nothing_around_it() {
    let line = drawn("a \u{13000} → b", r#"font-family="Open Sans""#);
    let own = "OpenSans-Regular";
    assert_eq!(
        faces(&line),
        named(&[(own, "a \u{13000} "), ("Tinos-Regular", "→"), (own, " b")])
    );
    assert_eq!(line[2].2, 0);
}

/// Letters joined, and marks on a letter, around a missing character: as their face shapes them.
#[test]
fn clusters_stay_as_their_face_shapes_them() {
    let lato = r#"font-family="Lato""#;
    let line = drawn("fi ✓ ffi", lato);
    assert_eq!(line.len(), 5);
    assert_eq!((&line[0], &line[1]), (&drawn("fi ", lato)[0], &drawn("fi ", lato)[1]));
    assert_eq!((line[4].0.as_str(), line[4].2), ("ffi", drawn("ffi", lato)[0].2));
    let sans = r#"font-family="Open Sans""#;
    let marked = drawn("e\u{301}x\u{323}\u{302} ✓ n", sans);
    let alone = drawn("e\u{301}x\u{323}\u{302} ", sans);
    assert_eq!(marked[..alone.len()], alone[..]);
    // a mark the face lacks takes its letter along, and no other
    let cut = faces(&drawn("ax\u{305}b", sans));
    assert_eq!((cut[0].1.as_str(), cut[2].1.as_str(), cut.len()), ("a", "b", 3));
    assert_eq!(cut[0].0, cut[2].0);
    assert_ne!(cut[0].0, cut[1].0);
}

/// Hebrew around an arrow: the letters keep their face, glyph and order.
#[test]
fn right_to_left_text_keeps_its_face_and_order() {
    let bold = r#"font-family="Open Sans" font-weight="bold""#;
    let line = drawn("אבג → דה", bold);
    let own = "OpenSans-Bold";
    assert_eq!(faces(&line), named(&[(own, "הד "), ("Tinos-Bold", "→"), (own, " גבא")]));
    let plain = drawn("אבג . דה", bold);
    let shift = 20.0 - (plain[4].3 - plain[3].3);
    for (at, (a, b)) in line.iter().zip(&plain).enumerate().filter(|(at, _)| *at != 3) {
        assert_eq!((&a.0, a.2), (&b.0, b.2));
        let moved = if at > 3 { shift } else { 0.0 };
        assert!((a.3 - b.3 - moved).abs() < 0.001, "{a:?} {b:?}");
    }
}

/// The face does not depend on the order the files are loaded in.
#[test]
fn the_order_of_the_files_changes_no_face() {
    let mut files = files();
    let texts = ["a → ✓ ⇒ α ж ● ☀", "é → fi"];
    let families = ["Open Sans", "Raleway", "Caladea", "Noto Sans Symbols 2"];
    let read = |set: &FontSet| -> Vec<Vec<Drawn>> {
        let mut out = Vec::new();
        for (text, family) in texts.iter().flat_map(|t| families.iter().map(move |f| (t, f))) {
            for (style, ..) in STYLES {
                out.push(drawn_with(set, text, &format!(r#"font-family="{family}" {style}"#)));
            }
        }
        out
    };
    let sorted = read(fonts());
    files.reverse();
    assert_eq!(read(&set_of(&files)), sorted);
    let middle = files.len() / 3;
    files.rotate_left(middle);
    assert_eq!(read(&set_of(&files)), sorted);
}
