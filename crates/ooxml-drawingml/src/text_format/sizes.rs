//! Owns: a paragraph's sizes written run by run, with the spacing it has in points ([`size_paragraph`]):
//! what making a text smaller changes.
//!
//! Must not: work a size out (the layout that fits the text does).

use super::{paragraph_properties, py_round, run_properties, set_spacing};
use crate::drawable::Paragraph;
use crate::text::Spacing;
use ooxml_xml::owned::Owned;

/// `paragraph`, which says `was`, given the sizes and the spacing in points that `now` has otherwise, as
/// PowerPoint writes a size given to a whole cell: on each run, field and line break, and on the
/// paragraph's end where that states one or its line has no text.
pub fn size_paragraph(paragraph: &mut Owned, was: &Paragraph, now: &Paragraph) {
    let hundredths = |points: f64| py_round(points * 100.0).to_string();
    let runs = paragraph.elements().into_iter();
    let runs: Vec<usize> = runs
        .filter(|(_, name)| matches!(name.as_str(), "r" | "fld" | "br"))
        .map(|(at, _)| at)
        .collect();
    for (at, (was, now)) in runs.into_iter().zip(was.runs.iter().zip(&now.runs)) {
        let size = now.properties.font_size;
        let size = size.filter(|size| was.properties.font_size != Some(*size));
        if let (Some(run), Some(size)) = (paragraph.at(at), size) {
            run_properties(run).set_attr("sz", &hundredths(size));
        }
    }
    let end = |paragraph: &Paragraph| paragraph.end_properties.as_ref().and_then(|end| end.font_size);
    if let Some(size) = end(now).filter(|size| end(was) != Some(*size)) {
        let has_text = now.runs.iter().any(|run| !run.text.is_empty());
        if !has_text && paragraph.place("endParaRPr").is_none() {
            let like = paragraph.name().clone();
            paragraph.push(Owned::like(&like, "endParaRPr"));
        }
        let end = paragraph.child("endParaRPr");
        if let Some(end) = end.filter(|end| !has_text || end.attr("sz").is_some()) {
            end.set_attr("sz", &hundredths(size));
        }
    }
    let (was, now) = (&was.properties, &now.properties);
    for (tag, was, now) in [
        ("lnSpc", was.line_spacing, now.line_spacing),
        ("spcBef", Some(was.space_before), Some(now.space_before)),
        ("spcAft", Some(was.space_after), Some(now.space_after)),
    ] {
        if let Some(Spacing::Points(points)) = now.filter(|_| was != now) {
            set_spacing(paragraph_properties(paragraph), tag, "spcPts", py_round(points));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::drawable::{ParagraphProperties, RunProperties, TextRun};
    use ooxml_xml::{parse, Limits};

    const A: &str = r#"<a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#;

    fn at(size: f64) -> RunProperties {
        RunProperties {
            font_size: Some(size),
            ..RunProperties::default()
        }
    }

    /// A paragraph of runs, each a text and its size, its end's size, and its spacing.
    fn paragraph(runs: &[(&str, f64)], end: f64, [line, before, after]: [f64; 3]) -> Paragraph {
        let run = |(text, size): &(&str, f64)| TextRun {
            text: (*text).to_owned(),
            properties: at(*size),
        };
        Paragraph {
            runs: runs.iter().map(run).collect(),
            end_properties: Some(at(end)),
            properties: ParagraphProperties {
                line_spacing: (line > 0.0).then_some(Spacing::Points(line)),
                space_before: Spacing::Points(before),
                space_after: Spacing::Points(after),
                ..ParagraphProperties::default()
            },
        }
    }

    /// The paragraph holding `inner`, which says `was`, made `now`.
    fn sized(inner: &str, was: &Paragraph, now: &Paragraph) -> String {
        let tree = parse(format!("{A}{inner}</a:p>").as_bytes(), &Limits::default()).unwrap();
        let mut paragraph = Owned::open(tree.root());
        size_paragraph(&mut paragraph, was, now);
        let written = String::from_utf8(paragraph.close().write()).unwrap();
        let start = written.find(A).unwrap() + A.len();
        written[start..written.len() - "</a:p>".len()].to_owned()
    }

    #[test]
    fn a_size_goes_on_every_run_field_and_break_that_changes() {
        let text = r#"<a:pPr><a:spcAft><a:spcPts val="600"/></a:spcAft></a:pPr><a:r><a:rPr b="1" sz="1200"/><a:t>One</a:t></a:r><a:br/><a:r><a:t>two</a:t></a:r><a:endParaRPr lang="en-US" sz="1200"/>"#;
        let was = paragraph(
            &[("One", 12.0), ("\n", 18.0), ("two", 7.0)],
            12.0,
            [1400.0, 300.0, 600.0],
        );
        let now = paragraph(
            &[("One", 11.5), ("\n", 17.5), ("two", 7.0)],
            11.5,
            [1342.0, 288.0, 575.0],
        );
        assert_eq!(
            sized(text, &was, &now),
            r#"<a:pPr><a:lnSpc><a:spcPts val="1342"/></a:lnSpc><a:spcBef><a:spcPts val="288"/></a:spcBef><a:spcAft><a:spcPts val="575"/></a:spcAft></a:pPr><a:r><a:rPr b="1" sz="1150"/><a:t>One</a:t></a:r><a:br><a:rPr sz="1750"/></a:br><a:r><a:t>two</a:t></a:r><a:endParaRPr lang="en-US" sz="1150"/>"#
        );
        assert_eq!(sized(text, &was, &was), text);
    }

    #[test]
    fn the_end_of_a_paragraph_is_written_where_it_counts() {
        let none = [0.0; 3];
        // a line without text is as tall as its end says, also where the file has no such element
        let (was, now) = (paragraph(&[], 18.0, none), paragraph(&[], 12.0, none));
        assert_eq!(sized("", &was, &now), r#"<a:endParaRPr sz="1200"/>"#);
        // after a text it says nothing of a height: one that states no size is left alone
        let text = r#"<a:r><a:t>One</a:t></a:r><a:endParaRPr lang="nl-NL"/>"#;
        let (was, now) = (
            paragraph(&[("One", 7.0)], 18.0, none),
            paragraph(&[("One", 7.0)], 17.5, none),
        );
        assert_eq!(sized(text, &was, &now), text);
    }
}
