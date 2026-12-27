#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::args::{AddTable, EditTable};
use crate::call::DeckCall;
use crate::recorder::Recorder;
use crate::tables::{add_table, edit_table};
use ooxml_opc::{Limits, Package};
use ooxml_slides::provenance::tags::{stored, FACTS_TAG};
use ooxml_slides::Deck;
use ooxml_tools::written::Written;
use ooxml_tools::{Outcome, ToolArgs};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `ppt_edit_table`'s made-up deck: slide 256 with `256.3`, 4x3 labelled Item, Q1, Q2 and
/// Revenue, Cost (full width), Margin, `256.4`, 4x4 with two merges, and `256.5`, 1x1.
const DECK: &[u8] = include_bytes!("../../tables/edit_table/edit-in.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const RELS: &str = "ppt/slides/_rels/slide1.xml.rels";
const PICTURE: &str = "ppt/media/image1.png";

fn deck() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

/// [`deck`] with relationships in `256.3`: `rLink` a link of cells 1,1 and 2,1; `rBoth` of cell
/// 1,2 and of the title; `rOne` of cell 3,1 alone; `rDot` the picture a second paragraph of cell
/// 3,2 has for its bullet; `rFill` the same picture filling cell 2,2.
fn linked() -> Package {
    let package = deck();
    let link = |id: &str| format!(r#"<a:rPr lang="en-US"><a:hlinkClick r:id="{id}"/></a:rPr>"#);
    let mut slide = text(&package, SLIDE);
    for (held, id) in [
        ("10", "rLink"),
        ("4", "rLink"),
        ("12", "rBoth"),
        ("6", "rOne"),
        ("Plan", "rBoth"),
    ] {
        let run = format!(r#"<a:rPr lang="en-US"/><a:t>{held}</a:t>"#);
        slide = slide.replacen(&run, &format!("{}<a:t>{held}</a:t>", link(id)), 1);
    }
    let end = r#"<a:endParaRPr lang="en-US"/></a:p></a:txBody><a:tcPr/>"#;
    let dotted = r#"</a:p><a:p><a:pPr><a:buBlip><a:blip r:embed="rDot"/></a:buBlip></a:pPr><a:r><a:rPr lang="en-US"/><a:t>more</a:t></a:r></a:p></a:txBody><a:tcPr/>"#;
    slide = slide.replacen(
        &format!("<a:t>7</a:t></a:r>{end}"),
        &format!("<a:t>7</a:t></a:r>{dotted}"),
        1,
    );
    let filled = format!(
        r#"{}<a:tcPr><a:blipFill><a:blip r:embed="rFill"/><a:stretch/></a:blipFill></a:tcPr>"#,
        end.trim_end_matches("<a:tcPr/>")
    );
    slide = slide.replacen(
        &format!("<a:t>5</a:t></a:r>{end}"),
        &format!("<a:t>5</a:t></a:r>{filled}"),
        1,
    );
    assert_eq!(
        slide.matches("r:id=\"r").count() + slide.matches("r:embed=\"r").count(),
        7
    );
    let kind = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut related = String::new();
    for id in ["rLink", "rBoth", "rOne"] {
        related.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{kind}/hyperlink" Target="https://example.com/{id}" TargetMode="External"/>"#
        ));
    }
    for id in ["rDot", "rFill"] {
        related.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{kind}/image" Target="../media/image1.png"/>"#
        ));
    }
    let rels = text(&package, RELS).replace("</Relationships>", &format!("{related}</Relationships>"));
    let types = text(&package, "[Content_Types].xml");
    let types = types.replacen(
        "<Default ",
        r#"<Default Extension="png" ContentType="image/png"/><Default "#,
        1,
    );
    package
        .with_bytes(SLIDE, Arc::from(slide.into_bytes()))
        .with_bytes(RELS, Arc::from(rels.into_bytes()))
        .with_bytes("[Content_Types].xml", Arc::from(types.into_bytes()))
        .with_bytes(PICTURE, Arc::from(&b"\x89PNG made up"[..]))
}

/// [`deck`] with `256.3`'s cell 1,1 holding a value written by reference.
fn factual() -> Package {
    let fact = json!({"source": "d:made/x/a", "text": "10", "p": 0, "at": 0, "cell": [1, 1]});
    let record = json!({"v": 1, "facts": [fact]}).to_string();
    let kept = stored(&deck(), SLIDE, "3", FACTS_TAG, Some(&record)).unwrap();
    kept.package.unwrap()
}

/// The values `cells[i].text` holds by reference: each `[i, start, text]`.
fn written(facts: &[(usize, usize, &str)]) -> Vec<Written> {
    let one = |(i, start, text): &(usize, usize, &str)| Written {
        field: format!("cells[{i}].text"),
        start: *start,
        end: start + text.chars().count(),
        text: (*text).to_owned(),
        record: json!({"source": format!("d:made/r{i}/a"), "text": text})
            .as_object()
            .unwrap()
            .clone(),
        brief: serde_json::Map::new(),
        markdown: None,
        note: None,
    };
    facts.iter().map(one).collect()
}

/// `tool` run on `package`: its reply, or its refusal, and the package as it left it; a refused
/// call has written nothing.
fn called(package: &Package, tool: &str, arguments: &Value, written: &[Written]) -> (Value, Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        written,
        ..DeckCall::bare(&deck, tool, &given)
    };
    let result = if tool == "ppt_add_table" {
        add_table(&AddTable::accept(arguments.clone(), Some("pptx")).unwrap().0, &call)
    } else {
        edit_table(&EditTable::accept(arguments.clone(), Some("pptx")).unwrap().0, &call)
    };
    let reply = match result.outcome {
        Outcome::Done(done) => {
            json!({"summary": done.summary, "changed": done.changed, "data": done.data, "warnings": result.warnings})
        }
        Outcome::Failed(error) => {
            assert!(recorder.parts().is_empty(), "{arguments}: refused, yet written");
            return (json!({"refused": error.to_json()}), package.clone());
        }
    };
    let mut after = package.clone();
    for (name, bytes) in recorder.parts() {
        after = match bytes {
            Some(bytes) => after.with_bytes(&name, Arc::from(bytes)),
            None => after.without(&name).unwrap(),
        };
    }
    (reply, after)
}

fn set_cells(package: &Package, target: &str, cells: &Value, facts: &[(usize, usize, &str)]) -> (Value, Package) {
    let arguments = json!({"doc": "d1", "target": target, "action": "set_cells", "cells": cells});
    called(package, "ppt_edit_table", &arguments, &written(facts))
}

/// Every part's bytes, by name.
fn parts(package: &Package) -> BTreeMap<String, Vec<u8>> {
    let names = package.part_names();
    names
        .into_iter()
        .map(|n| (n.to_string(), package.read(&n).unwrap().unwrap().to_vec()))
        .collect()
}

/// The relationships of the slide this file's decks added that it still has.
fn related(package: &Package) -> Vec<&'static str> {
    let rels = text(package, RELS);
    let ids = ["rLink", "rBoth", "rOne", "rDot", "rFill"];
    ids.into_iter()
        .filter(|id| rels.contains(&format!("\"{id}\"")))
        .collect()
}

/// The facts record of `256.3`, and how many tags parts the deck has.
fn facts(package: &Package) -> (Value, usize) {
    let held = ooxml_slides::provenance::tags::value(package, SLIDE, "3", FACTS_TAG).unwrap();
    let record = held.map_or(Value::Null, |v| serde_json::from_str(&v).unwrap());
    let count = parts(package).keys().filter(|n| n.starts_with("ppt/tags/tag")).count();
    (record, count)
}

fn at(row: usize, col: usize, text: &str) -> Value {
    json!({"row": row, "col": col, "text": text})
}

fn labelled(row: &str, col: usize, text: &str) -> Value {
    json!({"row_label": row, "col": col, "text": text})
}

/// A deck, the table written in it, the cells and the values in them by reference.
type Case = (
    &'static str,
    Package,
    &'static str,
    Value,
    Vec<(usize, usize, &'static str)>,
);

/// Calls that find rows and columns by labels the cells before change.
fn label_cases() -> Vec<Case> {
    let merge = json!({"doc": "d1", "target": "256.3", "action": "merge", "span": {"row": 1, "col": 0, "to_row": 2}});
    let merged = called(&deck(), "ppt_edit_table", &merge, &[]).1;
    vec![
        (
            "a label renamed",
            deck(),
            "256.3",
            json!([at(1, 0, "Sales"), labelled("Sales", 1, "11"), at(0, 1, "H1"),
                   {"row_label": "Margin", "col_label": "H1", "text": "8"}]),
            vec![],
        ),
        (
            "two alike, then one",
            deck(),
            "256.3",
            json!([
                at(3, 0, "Revenue"),
                at(1, 0, "Income"),
                labelled("Revenue", 2, "of row 3")
            ]),
            vec![],
        ),
        (
            "an empty label",
            deck(),
            "256.3",
            json!([
                at(2, 0, ""),
                labelled("", 1, "of row 2"),
                labelled(" Revenue ", 1, "spaced")
            ]),
            vec![],
        ),
        (
            "loosely",
            deck(),
            "256.3",
            json!([labelled("cost", 1, "44"), labelled("MARGIN", 1, "9")]),
            vec![],
        ),
        (
            "a merged label renamed",
            merged.clone(),
            "256.3",
            json!([
                at(1, 0, "Both"),
                labelled("Margin", 0, "Rest"),
                labelled("Rest", 1, "of row 3")
            ]),
            vec![],
        ),
    ]
}

/// Calls of `set_cells` that write every cell they name.
fn cases() -> Vec<Case> {
    let every = |rows: usize, columns: usize| -> Value {
        (0..rows)
            .flat_map(|r| (0..columns).map(move |c| at(r, c, &format!("Zz {r}.{c}\nk"))))
            .collect()
    };
    let mut out = label_cases();
    out.extend([
        ("every cell", linked(), "256.3", every(4, 3), vec![]),
        ("merged cells", deck(), "256.4", every(4, 4), vec![]),
        (
            "as it was",
            linked(),
            "256.3",
            json!([at(1, 1, "10"), at(0, 0, "Item")]),
            vec![],
        ),
        (
            "one twice",
            deck(),
            "256.3",
            json!([at(1, 1, "first"), at(1, 1, "fist")]),
            vec![],
        ),
        (
            "symbols",
            linked(),
            "256.3",
            json!([{"row": 1, "col": 1, "text": " done", "symbol": "Wingdings 2 F098"}, at(1, 0, "Zz")]),
            vec![],
        ),
        (
            "values by reference",
            deck(),
            "256.3",
            json!([at(1, 1, "is 21"), at(2, 1, "5"), {"row": 3, "col": 1, "text": "77", "symbol": "Wingdings 2 F098"}, at(2, 2, "x")]),
            vec![(0, 3, "21"), (1, 0, "5"), (2, 0, "77")],
        ),
        (
            "beside a value kept",
            factual(),
            "256.3",
            json!([at(2, 1, "5 of 6"), at(1, 1, "10 or more"), at(1, 1, "about 10")]),
            vec![(0, 0, "5"), (0, 5, "6")],
        ),
    ]);
    out
}

/// Each case's cells written by one call leave the deck that a call for each of them leaves,
/// byte for byte.
#[test]
fn cells_written_by_one_call_are_as_written_one_by_one() {
    for (name, package, target, cells, facts) in cases() {
        let (reply, together) = set_cells(&package, target, &cells, &facts);
        assert!(reply.get("refused").is_none(), "{name}: {reply}");
        let mut one_by_one = package;
        for (i, cell) in cells.as_array().unwrap().iter().enumerate() {
            let own: Vec<_> = facts.iter().filter(|f| f.0 == i).map(|f| (0, f.1, f.2)).collect();
            let (reply, after) = set_cells(&one_by_one, target, &json!([cell]), &own);
            assert!(reply.get("refused").is_none(), "{name}: {reply}");
            one_by_one = after;
        }
        // (the made-up records name the call's cell they were written by)
        let named = |parts: BTreeMap<String, Vec<u8>>| -> BTreeMap<String, String> {
            let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
            let unnumbered = |s: String| (0..4).fold(s, |s, i| s.replace(&format!("made/r{i}/"), "made/r/"));
            parts.into_iter().map(|(n, b)| (n, unnumbered(text(b)))).collect()
        };
        assert_eq!(named(parts(&together)), named(parts(&one_by_one)), "{name}");
    }
}

/// Labels are read as the cells before left them: a renamed one by its new name only, one of
/// two alike not at all, an empty one as any other, one over merged rows as two rows'.
#[test]
fn a_label_that_no_longer_names_one_row_is_refused_and_nothing_written() {
    let merge = json!({"doc": "d1", "target": "256.3", "action": "merge", "span": {"row": 1, "col": 0, "to_row": 2}});
    let merged = called(&deck(), "ppt_edit_table", &merge, &[]).1;
    let refusals = [
        (
            deck(),
            json!([at(1, 0, "Sales"), labelled("Revenue", 1, "x")]),
            "no row 'Revenue'; the rows are 'Item', 'Sales'",
        ),
        (
            deck(),
            json!([at(3, 0, "Revenue"), labelled("Revenue", 1, "x")]),
            "'Revenue' names 2 rows (1, 3)",
        ),
        (
            deck(),
            json!([at(1, 0, ""), at(3, 0, ""), labelled("", 1, "x")]),
            "'' names 2 rows (1, 3)",
        ),
        (
            merged,
            json!([at(1, 0, "Both"), labelled("Both", 1, "x")]),
            "'Both' names 2 rows (1, 2)",
        ),
        (
            deck(),
            json!([at(1, 1, "x"), {"row": 1, "col_label": "Q9", "text": "x"}]),
            "no column 'Q9'",
        ),
        (
            deck(),
            json!([at(1, 1, "x"), at(9, 1, "x")]),
            "no cell 9,1; the table is 4x3",
        ),
        (
            deck(),
            json!([at(1, 1, "x"), {"row": 1, "col": 1, "text": "x", "symbol": "?"}]),
            "?",
        ),
        (
            deck(),
            json!([at(1, 1, "x"), {"row": 1, "row_label": "Item", "col": 1, "text": "x"}]),
            "not both",
        ),
    ];
    for (package, cells, said) in refusals {
        // (`called` asserts that nothing was written)
        let (reply, _) = set_cells(&package, "256.3", &cells, &[(0, 0, "x")]);
        let message = reply["refused"]["message"]
            .as_str()
            .unwrap_or_else(|| panic!("{cells}: {reply}"));
        assert!(message.contains(said), "{cells}: {message}");
    }
}

/// A cell emptied (text written over a link's keeps the link):
/// a relationship is released once nothing in the slide refers to it, never while another cell,
/// the cell's own fill or another shape does.
#[test]
fn a_replaced_cells_relationships_go_only_where_nothing_else_uses_them() {
    let after = |cells: Value| {
        let (reply, after) = set_cells(&linked(), "256.3", &cells, &[]);
        assert!(reply.get("refused").is_none(), "{reply}");
        after
    };
    let all = ["rLink", "rBoth", "rOne", "rDot", "rFill"];
    assert_eq!(related(&after(json!([at(1, 1, "")]))), all, "one of two cells");
    assert_eq!(related(&after(json!([at(1, 1, ""), at(2, 1, "")]))), all[1..], "both");
    assert_eq!(related(&after(json!([at(1, 2, "")]))), all, "the title's too");
    assert_eq!(
        related(&after(json!([at(3, 1, "")]))),
        ["rLink", "rBoth", "rDot", "rFill"]
    );
    assert_eq!(related(&after(json!([at(2, 2, "")]))), all, "a cell's fill is no text");
    let bullet = after(json!([at(3, 2, ""), at(2, 2, "")]));
    assert_eq!(related(&bullet), ["rLink", "rBoth", "rOne", "rFill"]);
    assert!(bullet.has_part(PICTURE), "the fill still shows it");
}

/// A record dropped in the middle of a call and made again is one record in one tags part; one
/// left empty is gone with its part.
#[test]
fn a_facts_record_dropped_and_made_again_in_a_call_is_kept_once() {
    let (_, after) = set_cells(
        &factual(),
        "256.3",
        &json!([at(1, 1, "none"), at(2, 1, "5"), at(3, 1, "6")]),
        &[(1, 0, "5"), (2, 0, "6")],
    );
    let (record, count) = facts(&after);
    let cells: Vec<&Value> = record["facts"].as_array().unwrap().iter().map(|f| &f["cell"]).collect();
    assert_eq!((cells, count), (vec![&json!([2, 1]), &json!([3, 1])], 1));
    let again = json!([
        at(2, 1, "5"),
        at(3, 1, "6"),
        at(2, 1, "no"),
        at(3, 1, "no"),
        at(1, 1, "no")
    ]);
    let (_, after) = set_cells(&factual(), "256.3", &again, &[(0, 0, "5"), (1, 0, "6")]);
    assert_eq!(facts(&after), (Value::Null, 0));
}

/// A call's reads of parts, walks over a part's references and readings of the labels are as
/// many for a table of 40 rows as for one of 10.
#[test]
fn a_calls_work_does_not_grow_with_the_cells_it_writes() {
    use crate::edit::work::taken;
    let work = |rows: usize| {
        let data: Vec<Vec<String>> = (0..rows)
            .map(|r| (0..3).map(|c| format!("R{r} {c}")).collect())
            .collect();
        let data_facts: Vec<Written> = (0..rows)
            .flat_map(|r| {
                written(&[(r, 0, "R")]).into_iter().map(move |w| Written {
                    field: format!("data[{r}][1]"),
                    ..w
                })
            })
            .collect();
        let add = json!({"doc": "d1", "slide": "s:257", "box": {"x": 40, "y": 40, "w": 600, "h": 0}, "data": data});
        taken();
        let (reply, package) = called(&deck(), "ppt_add_table", &add, &data_facts);
        let added = taken();
        assert!(reply.get("refused").is_none(), "{reply}");
        let table = reply["changed"][0]
            .as_str()
            .or(reply["data"]["address"].as_str())
            .unwrap()
            .to_owned();
        let positions: Value = (0..rows).flat_map(|r| (0..3).map(move |c| at(r, c, "Zz"))).collect();
        let labels: Value = (0..rows)
            .flat_map(|r| {
                [
                    labelled(&format!("R{r} 0"), 0, &format!("N{r}")),
                    labelled(&format!("N{r}"), 1, "Zz"),
                ]
            })
            .collect();
        let values: Vec<_> = (0..rows * 3).map(|i| (i, 0, "Zz")).collect();
        let mut out = vec![added];
        for (cells, facts) in [(&positions, vec![]), (&labels, vec![]), (&positions, values)] {
            let (reply, _) = set_cells(&package, &table, cells, &facts);
            assert!(reply.get("refused").is_none(), "{reply}");
            out.push(taken());
        }
        out
    };
    let small = work(10);
    assert_eq!(small, work(40));
    assert!(
        small.iter().all(|w| w.reference_walks <= 4 && w.label_readings <= 1),
        "{small:?}"
    );
    assert_eq!(small[2].label_readings, 1);
}
