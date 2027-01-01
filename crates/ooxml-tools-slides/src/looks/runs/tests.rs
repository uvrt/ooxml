#![allow(clippy::unwrap_used)]

use super::*;

/// The runs of a text, each the attributes and the fill of its properties and its words, after `names` gave way.
fn left(runs: &[(&str, &str, &str)], names: &[&str]) -> Vec<String> {
    let runs: String = runs
        .iter()
        .map(|(attributes, colour, words)| {
            let fill = match *colour {
                "" => String::new(),
                colour => format!(r#"<a:solidFill><a:srgbClr val="{colour}"/></a:solidFill>"#),
            };
            format!("<a:r><a:rPr{attributes}>{fill}</a:rPr><a:t>{words}</a:t></a:r>")
        })
        .collect();
    let xml = format!(
        r#"<p:txBody xmlns:p="p" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:bodyPr/><a:p>{runs}<a:endParaRPr sz="1200"/></a:p></p:txBody>"#
    );
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let mut body = Owned::open(tree.root());
    give_way(&mut body, names);
    let after = body.close();
    let paragraph = child(&after, "p").unwrap();
    let of = |run: &Element| {
        let said = ["sz", "b", "solidFill"].map(|name| run_says(run, name).unwrap_or_default());
        said.join(" ").trim().to_owned()
    };
    let runs = children(paragraph, "r").map(|run| of(child(run, "rPr").unwrap()));
    runs.chain([of(child(paragraph, "endParaRPr").unwrap())]).collect()
}

const SIZE: &[&str] = &["sz"];
const COLOUR: &[&str] = &["solidFill"];
const S12: &str = r#" sz="1200""#;

#[test]
fn what_the_whole_text_states_goes_and_only_what_is_asked_for() {
    let whole = [(S12, "333333", "Late trains"), (S12, "333333", "in May")];
    assert_eq!(left(&whole, SIZE), ["#333333", "#333333", ""]);
    assert_eq!(left(&whole, COLOUR), ["1200  ", "1200  ", "1200"].map(str::trim));
    assert_eq!(left(&whole, &[]), ["1200  #333333", "1200  #333333", "1200"]);
}

#[test]
fn what_most_letters_have_goes_and_the_rest_is_an_emphasis() {
    let runs = [("", "333333", "Trains that were late:"), ("", "C00000", "41")];
    assert_eq!(left(&runs, COLOUR), ["", "#C00000", "1200"]);
    // spaces are no letters, and half is not most
    let runs = [("", "333333", "ab          "), ("", "C00000", "cd")];
    assert_eq!(left(&runs, COLOUR), ["#333333", "#C00000", "1200"]);
    let runs = [("", "333333", "ab"), ("", "C00000", "cd"), ("", "00B050", "e")];
    assert_eq!(left(&runs, COLOUR), ["#333333", "#C00000", "#00B050", "1200"]);
}

#[test]
fn where_a_letter_states_none_what_the_others_state_stays() {
    let runs = [(r#" b="1""#, "", "Most of this is bold"), ("", "", "not")];
    assert_eq!(left(&runs, &["b"]), ["1", "", "1200"]);
    // a run of spaces alone is none
    let runs = [(S12, "", "Word"), ("", "", "  ")];
    assert_eq!(left(&runs, SIZE), ["", "", ""]);
}

#[test]
fn an_empty_text_states_nothing_after() {
    assert_eq!(left(&[], SIZE), [""]);
}
