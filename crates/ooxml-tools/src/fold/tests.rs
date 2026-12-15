use super::*;

#[test]
fn folds_as_python_does() {
    // full-width forms, ligatures and compatibility letters (NFKC), then case folding
    assert_eq!(loose("ＡＢＣ　１２").as_deref(), Some("abc 12"));
    assert_eq!(loose("ﬁnance").as_deref(), Some("finance"));
    assert_eq!(loose("\u{212A}elvin").as_deref(), Some("kelvin"));
    // where Python's casefold is not its lower case
    assert_eq!(loose("Straße").as_deref(), Some("strasse"));
    assert_eq!(loose("ΣΟΦΟΣ σοφος").as_deref(), Some("σοφοσ σοφοσ"));
    assert_eq!(loose("\u{13A0}\u{AB70}").as_deref(), Some("\u{13A0}\u{13A0}"));
    assert_eq!(loose("North").as_deref(), Some("north"));
}

#[test]
fn newer_sorted() {
    assert!(NEWER.windows(2).all(|w| w[0].1 < w[1].0));
}

/// Every code point Python 3.12 knows the fold of, folded alone, against Python's own: the
/// SHA-256 of `unicodedata.normalize("NFKC", c).casefold()` for each code point in order
/// (surrogates and [`NEWER`] left out), each fold's UTF-8 followed by a 0xFF byte, as
/// CPython 3.12.5 (Unicode 15.0.0) gives it.
#[test]
fn every_character_folds_as_python_s() {
    let newer = |c: char| NEWER.iter().any(|&(low, high)| (low..=high).contains(&c));
    let mut digest = ooxml_base::sha256::Sha256::new();
    let mut count = 0;
    for c in (0..=0x10_FFFF).filter_map(char::from_u32).filter(|&c| !newer(c)) {
        let folded = loose(&c.to_string()).unwrap_or_default();
        digest.update(folded.as_bytes());
        digest.update(&[0xFF]);
        count += 1;
    }
    let hex: String = digest.finish().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(count, 1_111_793);
    assert_eq!(hex, "b597c0f82854d852ad6102e1dfb63dd038b1726bbc4552179cf71564dfdcdea3");
}

/// Unicode 15.0 (Python 3.12) left these unassigned; unicode-normalization 0.1.26 (Unicode
/// 18.0) or the standard library's case data changes each one (or composes or reorders
/// around it), so a text holding one has no answer.
#[test]
fn newer_characters_have_no_answer() {
    assert_eq!(unicode_normalization::UNICODE_VERSION, (18, 0, 0));
    for &(low, high) in NEWER {
        for c in low..=high {
            assert_eq!(loose(&format!("a{c}")), None, "U+{:04X}", c as u32);
        }
    }
    // the same characters as the fold would see them
    let changed = NEWER
        .iter()
        .flat_map(|&(low, high)| low..=high)
        .filter(|c| {
            let text = c.to_string();
            text.nfkc().collect::<String>() != text || c.to_lowercase().collect::<String>() != text
        })
        .count();
    assert!(changed > 0);
}
