//! How wide PowerPoint lays a slide's letters out (decision text-eighths-2026-12-29): each advance
//! a whole number of eighths of a point at the size the letter is set at, and kerning, which is
//! not rounded, only from the size `kern` states. No probe of its own: the widths and places are
//! those other probes wrote down, at 1 to 60 pt, by the object model and from the PDF
//! (`powerpoint/observations/`: `italic-cuts`, `text-autofit-sizes`, `text-autofit-ties`,
//! `text-superscript`, `text-caps`, `text-spacing`).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_fonts::testing::{office_with_own_open_sans, repo_office_tables};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_text::{Advances, Faces, Setting, Style};
use serde_json::Value;

fn observed(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

/// Text of `size` points in `latin`, `kerned` or not.
fn set(latin: &str, size: f64, style: Style, kerned: bool) -> Setting<'_> {
    Setting {
        size,
        style,
        faces: Faces {
            latin: Some(latin),
            ..Faces::default()
        },
        spacing: 0.0,
        advances: Advances::Eighths { kerned, stated: size },
    }
}

/// `text`'s width, points.
fn width(text: &str, set: &Setting<'_>, measure: &TableMeasurer) -> f64 {
    set.width(text, measure) * 0.75
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn measure() -> TableMeasurer {
    TableMeasurer::for_rules(&POWERPOINT, repo_office_tables())
}

/// The object model's width of every line that ends in a blank (it counts more for a
/// paragraph's last): five families in four styles at 18 pt, Open Sans the 3.003 that Mac had.
#[test]
fn lines_are_as_wide_as_powerpoints() {
    let (measure, seen) = (
        TableMeasurer::for_rules(&POWERPOINT, office_with_own_open_sans()),
        observed(include_str!("../../powerpoint/observations/italic-cuts.json")),
    );
    let mut checked = 0;
    for (case, one) in seen["cases"].as_object().unwrap() {
        let look = one["style"].as_str().unwrap();
        let style = Style::new(look.starts_with("bold"), look.ends_with("italic"));
        let set = set(one["family"].as_str().unwrap(), number(&one["size"]), style, true);
        for line in one["lines"].as_array().unwrap() {
            let text = line["text"].as_str().unwrap();
            if text.ends_with(' ') {
                let (ours, theirs) = (width(text, &set, &measure), number(&line["width"]));
                assert!((ours - theirs).abs() < 0.02, "{case} {text:?}: {ours:.3} {theirs:.3}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 176, "every line that ends in a blank");
}

/// Text an autofit scales: the size it is drawn at, 5 to 37 pt, says whether it is kerned
/// (`kern="1200"`), not the size stated -- 18 pt drawn at 10, and 21 at 11, are not.
#[test]
fn the_size_drawn_says_whether_letters_are_kerned() {
    let measure = measure();
    let mut kerned = [0, 0];
    for json in [
        include_str!("../../powerpoint/observations/text-autofit-sizes.json"),
        include_str!("../../powerpoint/observations/text-autofit-ties.json"),
    ] {
        for shape in observed(json)["model"].as_array().unwrap() {
            let line = &shape["lines"][0];
            let (text, size) = (line["text"].as_str().unwrap(), number(&line["size"]));
            let set = set("Calibri", size, Style::REGULAR, size >= 12.0);
            let (ours, theirs) = (width(text, &set, &measure), number(&line["width"]));
            assert!(
                (ours - theirs).abs() < 0.02,
                "{} {size}: {ours:.3} {theirs:.3}",
                shape["name"]
            );
            kerned[usize::from(set.kerned())] += 1;
        }
    }
    assert_eq!(kerned, [7, 11], "boxes below 12 pt and from it");
}

/// The distances between a line's letters as the PDF draws them (two decimals).
fn steps(letters: &Value) -> Vec<f64> {
    let places: Vec<f64> = letters.as_array().unwrap().iter().map(|l| number(&l[1])).collect();
    places.windows(2).map(|w| w[1] - w[0]).collect()
}

/// A case's size as it is drawn, by its name: `size-10.5`, `scaled-24@92.5` (whole points).
fn drawn_size(case: &str) -> Option<f64> {
    if let Some(size) = case.strip_prefix("size-") {
        return size.parse().ok();
    }
    let (size, percent) = case.strip_prefix("scaled-")?.split_once('@')?;
    let (size, percent): (f64, f64) = (size.parse().ok()?, percent.parse().ok()?);
    Some((size * percent / 100.0 + 0.5).floor())
}

/// Every letter of a line in each cut of the faces a collection holds several of, on Windows: each
/// cut's own advances (decision text-cut-widths-2027-01-01). Another cut's were 1 to 28 pt off
/// over a line, Papyrus's 249. Kerned by the pairs of the `kern` tables of Windows' files, which the Mac's lack
/// some of (decision text-kerning-windows-2027-01-01).
#[test]
fn letters_of_each_cut_stand_where_powerpoint_for_windows_sets_them() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let seen = observed(include_str!("../../powerpoint/observations/windows/cut-widths.json"));
    let (mut checked, mut wrong) = (0, Vec::new());
    for line in seen["cases"].as_array().unwrap() {
        let [face, cut, text] = ["face", "cut", "text"].map(|key| line[key].as_str().unwrap());
        if (face, cut) == ("PT Serif Caption", "bold italic") {
            continue; // a family with an italic and no bold: Windows' is the italic, ours the upright
        }
        let style = Style::new(cut.starts_with("bold"), cut.ends_with("italic"));
        let set = set(face, number(&seen["size"]), style, true);
        let places = line["places"].as_array().unwrap();
        let (mut before, mut off) = (0.0, 0.0);
        for (i, (at, _)) in text.char_indices().enumerate().skip(1) {
            let through = width(&text[..=at], &set, &measure) - width(&text[at..=at], &set, &measure);
            off = through - number(&places[i]);
            if f64::abs(off - before) > 0.45 {
                wrong.push(format!("{face} {cut} {}: {:.2}", &text[at - 1..=at], off - before));
            }
            before = off;
            checked += 1;
        }
        if f64::abs(off) > 1.5 {
            wrong.push(format!("{face} {cut} {text}: {off:.2}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(checked > 2_000, "{checked}");
}

/// Pairs as PowerPoint for Windows kerns them, beside what their kerning adds here: by the `kern`
/// table, where the `GPOS` feature says otherwise too (Aptos, Segoe UI; Lato has the feature alone and is not
/// kerned), and of the characters that share a glyph the last alone (decision text-kerning-windows-2027-01-01).
#[test]
fn pairs_are_kerned_as_powerpoint_for_windows_kerns_them() {
    let (tables, measure) = (repo_office_tables(), measure());
    let seen = observed(include_str!("../../powerpoint/observations/windows/kerning.json"));
    let (mut wrong, mut checked) = (Vec::new(), 0);
    for (key, size) in [("pairs", 24.0), ("shared", 32.0)] {
        for case in seen[key].as_array().unwrap() {
            let [face, cut] = [0, 1].map(|i| case[i].as_str().unwrap());
            let style = Style::new(cut.starts_with("bold"), cut.ends_with("italic"));
            let table = tables.own_face(face).or_else(|| tables.metrics_for(face));
            // no table, or another face's widths (Meiryo UI), or no such cut of Segoe UI here
            let Some(table) =
                table.filter(|_| face != "Meiryo UI" && (face, cut.ends_with("italic")) != ("Segoe UI", true))
            else {
                continue;
            };
            for (pair, theirs) in case[2].as_object().unwrap() {
                if pair.chars().any(|ch| table.advance(ch, style).is_none()) {
                    continue; // U+2010, U+037E: in no table of ours
                }
                let [with, without] = [true, false].map(|kern| width(pair, &set(face, size, style, kern), &measure));
                let (ours, theirs) = ((with - without) / size * 1000.0, number(theirs));
                // (one reading of a place is up to 0.3 pt off: 5 of them by more than 0.009 em)
                if (ours - theirs).abs() > 14.0 {
                    wrong.push(format!("{key} {face} {cut} {pair:?}: {ours:.0}, there {theirs}"));
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 2_400, "{checked}");
    // the hyphen drawn at a soft one kerns as a hyphen
    for case in seen["soft_hyphen"].as_array().unwrap() {
        let [face, pair] = [0, 1].map(|i| case[i].as_str().unwrap());
        let [with, without] = [true, false].map(|kern| width(pair, &set(face, 20.0, Style::REGULAR, kern), &measure));
        let (ours, theirs) = ((with - without) / 20.0 * 1000.0, number(&case[2]));
        if (ours - theirs).abs() > 9.0 {
            wrong.push(format!("soft {face} {pair}: {ours:.0}, there {theirs}"));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Superscript (two thirds) and small capitals (four fifths) from 1 to 60 pt: what is rounded is
/// the advance at the size such a letter is set at, itself not rounded.
#[test]
fn raised_and_small_letters_are_rounded_at_their_own_size() {
    let measure = measure();
    let mut checked = 0;
    for (json, face, letters, share) in [
        (
            include_str!("../../powerpoint/observations/text-superscript.json"),
            "Calibri",
            &["H", "H", "x", "H"][..],
            2.0 / 3.0,
        ),
        (
            include_str!("../../powerpoint/observations/text-caps.json"),
            "Arial",
            &["H", "X"][..],
            0.8,
        ),
    ] {
        for (case, one) in observed(json)["cases"].as_object().unwrap() {
            let Some(size) = drawn_size(case) else { continue };
            for (i, (letter, step)) in letters.iter().zip(steps(&one["letters"])).enumerate() {
                let size = if i == 0 { size } else { size * share };
                let ours = width(letter, &set(face, size, Style::REGULAR, false), &measure);
                // (60 pt: the PDF's places are two hundredths off)
                assert!((ours - step).abs() < 0.03, "{face} {case} {i}: {ours:.3} {step:.3}");
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 55 + 54, "every size of both");
}

/// `AVAToWaTe` at 24 pt with `kern="1200"`, stated or inherited, and with `kern="0"`.
#[test]
fn letters_are_kerned_only_where_the_file_says_so() {
    let (measure, seen) = (
        measure(),
        observed(include_str!("../../powerpoint/observations/text-spacing.json")),
    );
    for (case, kerned) in [("kern-1200@300", true), ("kern-none@300", true), ("kern-0@300", false)] {
        let line = &seen["cases"][case]["C"]["lines"][0];
        let (text, places) = (line["text"].as_str().unwrap(), line["x"].as_array().unwrap());
        let set = set("Calibri", 24.0, Style::REGULAR, kerned);
        for (i, (at, _)) in text.char_indices().enumerate().skip(1) {
            let through = width(&text[..=at], &set, &measure) - width(&text[at..=at], &set, &measure);
            let theirs = number(&places[i]);
            // (the PDF's own places are up to 0.05 pt off by the end)
            assert!((through - theirs).abs() < 0.06, "{case} {i}: {through:.3} {theirs:.3}");
        }
    }
}
