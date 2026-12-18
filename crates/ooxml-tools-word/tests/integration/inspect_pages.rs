//! `word_inspect`'s `detail` and pages (round 70 B3) on a made-up report: the outline is a
//! fifth of the full reply at most; the pages, joined, are the reply unpaged, at either
//! detail; a cursor of another version or target is refused with the first page's call
//! (rule 2); a reply over the budget without a cursor is cut by the envelope as before,
//! naming the paged call (rule 4); the definition's cost is pinned.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{Never, R, W};
use ooxml_base::Limits as PackageLimits;
use ooxml_opc::Package;
use ooxml_tools::{Limits, ToolArgs, ToolResult};
use ooxml_tools_word::{word_inspect, InspectDetail, Version, WordInspect};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// A made-up report: headings, paragraphs with a comment now and then, bold runs, shaded
/// tables, a block-level content control holding two paragraphs.
fn report(sections: usize) -> Package {
    let mut body = String::new();
    let mut comments = String::new();
    let mut id = 0x1000_u32;
    let mut next = || {
        id += 1;
        format!("{id:08X}")
    };
    for s in 0..sections {
        body.push_str(&format!(
            r#"<w:p w14:paraId="{}"><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Section {s}: results of the made-up survey</w:t></w:r></w:p>"#,
            next()
        ));
        for k in 0..6 {
            let commented = k == 2;
            if commented {
                comments.push_str(&format!(
                    r#"<w:comment w:id="{s}" w:author="Reviewer" w:initials="R" w:date="2026-12-18T00:00:00Z"><w:p><w:r><w:t>Check figure {s}</w:t></w:r></w:p></w:comment>"#
                ));
            }
            let (open, close) = if commented {
                (
                    format!(r#"<w:commentRangeStart w:id="{s}"/>"#),
                    format!(r#"<w:commentRangeEnd w:id="{s}"/><w:r><w:commentReference w:id="{s}"/></w:r>"#),
                )
            } else {
                (String::new(), String::new())
            };
            body.push_str(&format!(
                r#"<w:p w14:paraId="{}">{open}<w:r><w:t xml:space="preserve">Paragraph {k} of section {s} says the made-up figures rose by </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>{k}.{s} percent</w:t></w:r><w:r><w:t xml:space="preserve"> over the year, as the table shows.</w:t></w:r>{close}</w:p>"#,
                next()
            ));
        }
        // a numbered list counting on through the report: each page's numbers as the whole's
        for k in 0..3 {
            body.push_str(&format!(
                r#"<w:p w14:paraId="{}"><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Finding {k} of section {s}</w:t></w:r></w:p>"#,
                next()
            ));
        }
        let mut rows = String::new();
        for r in 0..3 {
            let mut cells = String::new();
            for c in 0..3 {
                let fill = if r == 0 { "1F3864" } else { "FFFFFF" };
                cells.push_str(&format!(
                    r#"<w:tc><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="{fill}"/></w:tcPr><w:p w14:paraId="{}"><w:r><w:t>r{r}c{c}</w:t></w:r></w:p></w:tc>"#,
                    next()
                ));
            }
            rows.push_str(&format!(r#"<w:tr w14:paraId="{}">{cells}</w:tr>"#, next()));
        }
        body.push_str(&format!(
            r#"<w:tbl><w:tblPr><w:tblStyle w:val="Grid"/></w:tblPr><w:tblGrid><w:gridCol/><w:gridCol/><w:gridCol/></w:tblGrid>{rows}</w:tbl>"#
        ));
        if s % 4 == 1 {
            body.push_str(&format!(
                r#"<w:sdt><w:sdtPr><w:id w:val="{s}"/><w:tag w:val="note{s}"/></w:sdtPr><w:sdtContent><w:p w14:paraId="{}"><w:r><w:t>Held in a control.</w:t></w:r></w:p><w:p w14:paraId="{}"><w:r><w:t>Also held.</w:t></w:r></w:p></w:sdtContent></w:sdt>"#,
                next(),
                next()
            ));
        }
    }
    package(&body, &comments)
}

fn package(body: &str, comments: &str) -> Package {
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    let document_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}styles" Target="styles.xml"/><Relationship Id="rId2" Type="{R}comments" Target="comments.xml"/><Relationship Id="rId3" Type="{R}numbering" Target="numbering.xml"/></Relationships>"#
    );
    let styles = format!(
        r#"<w:styles {W}><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:rPr><w:sz w:val="32"/></w:rPr></w:style><w:style w:type="table" w:styleId="Grid"><w:name w:val="Table Grid"/></w:style></w:styles>"#
    );
    let document = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
    let comments = format!("<w:comments {W}>{comments}</w:comments>");
    let numbering = format!(
        r#"<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let mut w = Writer::new();
    for (name, data) in [
        ("_rels/.rels", rels),
        ("word/_rels/document.xml.rels", document_rels),
        ("word/styles.xml", styles),
        ("word/comments.xml", comments),
        ("word/numbering.xml", numbering),
        ("word/document.xml", document),
    ] {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    Package::open(Arc::from(w.finish(b"").unwrap()), &PackageLimits::default()).unwrap()
}

fn args(target: &str, detail: Option<InspectDetail>, cursor: Option<&str>) -> WordInspect {
    WordInspect {
        doc: "d1".into(),
        target: target.into(),
        layout: None,
        detail,
        cursor: cursor.map(str::to_owned),
    }
}

fn limits(result_chars: usize) -> Limits {
    Limits {
        result_chars,
        ..Limits::DEFAULT
    }
}

/// Every page of `target` at `detail`: each page's data and its characters.
fn pages(version: &Version<'_>, target: &str, detail: Option<InspectDetail>) -> Vec<(Value, usize)> {
    let mut out = Vec::new();
    let mut cursor = String::new();
    loop {
        let done = word_inspect(&args(target, detail, Some(&cursor)), version, &Never).unwrap();
        let data = done.data.unwrap().into_value();
        let chars = data.to_string().chars().count();
        out.push((data, chars));
        assert!(out.len() < 1000, "pages never end");
        match done.next_cursor {
            Some(next) => cursor = next,
            None => return out,
        }
    }
}

/// The pages' data joined: their blocks one after the other; the notes, comments and
/// revisions each once, by id, a comment's paragraphs joined; the styles together.
fn joined(pages: &[(Value, usize)]) -> Value {
    let mut out = Map::new();
    let mut blocks = Vec::new();
    let mut styles = Map::new();
    let mut by_id: Vec<(&str, Vec<Value>)> = vec![("notes", vec![]), ("comments", vec![]), ("revisions", vec![])];
    for (page, _) in pages {
        blocks.extend(page["blocks"].as_array().cloned().unwrap_or_default());
        if let Some(own) = page.get("styles").and_then(Value::as_object) {
            styles.extend(own.clone());
        }
        for (key, items) in &mut by_id {
            for item in page.get(*key).and_then(Value::as_array).cloned().unwrap_or_default() {
                match items.iter_mut().find(|i| i["id"] == item["id"]) {
                    Some(kept) if *key == "comments" => {
                        let more = item["paragraphs"].as_array().cloned().unwrap_or_default();
                        kept["paragraphs"].as_array_mut().unwrap().extend(more);
                    }
                    Some(_) => {}
                    None => items.push(item),
                }
            }
        }
    }
    if !styles.is_empty() {
        let mut sorted: Vec<_> = styles.into_iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        out.insert("styles".into(), Value::Object(sorted.into_iter().collect()));
    }
    out.insert("blocks".into(), Value::Array(blocks));
    for (key, items) in by_id {
        if !items.is_empty() {
            out.insert(key.into(), Value::Array(items));
        }
    }
    Value::Object(out)
}

fn whole(version: &Version<'_>, target: &str, detail: Option<InspectDetail>) -> Value {
    let done = word_inspect(&args(target, detail, None), version, &Never).unwrap();
    assert_eq!(done.next_cursor, None);
    done.data.unwrap().into_value()
}

#[test]
fn the_pages_joined_are_the_reply_unpaged_at_either_detail() {
    let doc = crate::common::doc(&report(40));
    let version = crate::common::version("a.docx", &doc).with_limits(limits(9_000));
    let comments = whole(&version, "body", None)["comments"].as_array().map_or(0, Vec::len);
    assert_eq!(comments, 40, "every section's comment is in the reply");
    let last = whole(&version, "body", None)["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["list"]["number"].as_i64())
        .max();
    assert_eq!(last, Some(120), "the list counts on through the report");
    for detail in [None, Some(InspectDetail::Outline)] {
        let found = pages(&version, "body", detail);
        assert!(found.len() > 2, "{detail:?}: {} pages", found.len());
        for (_, chars) in &found {
            assert!(*chars <= 9_000 - 1_500, "{detail:?}: a page of {chars} characters");
        }
        assert_eq!(joined(&found), whole(&version, "body", detail), "{detail:?}");
    }
    // a span pages the same way, through the reader's windows; a section is selected whole
    // and paged by its records
    for target in ["p:00001001..", "p:00001003..p:00001060", "s:1"] {
        let found = pages(&version, target, None);
        assert!(found.len() > 1, "{target}");
        assert_eq!(joined(&found), whole(&version, target, None), "{target}");
    }
}

#[test]
fn a_page_says_its_blocks_and_the_next_one() {
    let doc = crate::common::doc(&report(40));
    let version = crate::common::version("a.docx", &doc).with_limits(limits(9_000));
    let done = word_inspect(&args("body", None, Some("")), &version, &Never).unwrap();
    let total = done.total.unwrap();
    assert!(
        done.summary.starts_with("Inspected body: blocks 1-"),
        "{}",
        done.summary
    );
    assert!(done.summary.ends_with(&format!(" of {total}")), "{}", done.summary);
    let next = done.next_cursor.clone().unwrap();
    // the envelope's cut of a page names the next page
    assert_eq!(done.ask.as_ref().unwrap().arguments["cursor"], json!(next));
}

#[test]
fn the_outline_is_a_fifth_of_the_full_reply_at_most() {
    let doc = crate::common::doc(&report(40));
    let version = crate::common::version("a.docx", &doc);
    let full = whole(&version, "body", None).to_string().len();
    let outline = whole(&version, "body", Some(InspectDetail::Outline));
    assert!(
        outline.to_string().len() * 5 <= full,
        "{} of {full}",
        outline.to_string().len()
    );
    let blocks = outline["blocks"].as_array().unwrap();
    assert_eq!(
        blocks[0],
        json!({"type": "paragraph", "id": "p:00001001", "style": "heading 1", "markdown": "heading", "level": 1,
               "t": "Section 0: results of the made-up survey"})
    );
    assert_eq!(blocks[1]["t"], "Paragraph 0 of section 0 says the made-up figure…");
    assert_eq!(blocks[10]["type"], "table");
    assert_eq!(blocks[10]["shape"], json!([3, 3]));
    let control = blocks.iter().find(|b| b["type"] == "content_control").unwrap();
    assert_eq!(control["blocks"].as_array().unwrap().len(), 2, "{control}");
    assert_eq!(outline.as_object().unwrap().keys().collect::<Vec<_>>(), ["blocks"]);
}

#[test]
fn a_cursor_of_another_version_or_target_is_refused_with_the_first_page() {
    let doc = crate::common::doc(&report(40));
    let version = crate::common::version("a.docx", &doc).with_limits(limits(9_000));
    let first = word_inspect(&args("body", None, Some("")), &version, &Never).unwrap();
    let next = first.next_cursor.unwrap();
    let later = Version::new("a.docx", doc.package(), 2)
        .with_word(Some(&doc))
        .with_limits(limits(9_000));
    let stale = word_inspect(&args("body", None, Some(&next)), &later, &Never)
        .unwrap_err()
        .to_json();
    assert_eq!(stale["code"], "refused", "{stale}");
    assert!(stale["message"].as_str().unwrap().contains("version 1"), "{stale}");
    assert_eq!(stale["try_call"]["arguments"]["cursor"], "", "{stale}");
    let elsewhere = word_inspect(&args("p:00001001..", None, Some(&next)), &version, &Never)
        .unwrap_err()
        .to_json();
    assert_eq!(elsewhere["code"], "invalid_arguments", "{elsewhere}");
    let made_up = word_inspect(&args("body", None, Some("c40")), &version, &Never)
        .unwrap_err()
        .to_json();
    assert_eq!(made_up["code"], "invalid_arguments", "{made_up}");
}

#[test]
fn without_a_cursor_a_reply_over_the_budget_is_cut_naming_the_paged_call() {
    let doc = crate::common::doc(&report(40));
    let version = crate::common::version("a.docx", &doc).with_limits(limits(9_000));
    let done = word_inspect(&args("body", None, None), &version, &Never).unwrap();
    assert_eq!(done.next_cursor, None);
    let text = ToolResult::done(done).to_text(Some(9_000));
    let cut: Value = serde_json::from_str(&text).unwrap();
    assert!(cut["truncated"].is_string(), "{cut}");
    assert_eq!(
        cut["try_call"],
        json!({"tool": "word_inspect", "arguments": {"doc": "d1", "target": "body", "cursor": ""}})
    );
}

#[test]
fn the_definition_costs_what_was_approved() {
    // round 70 B3: detail (+117 characters) and cursor (+86) on 587: +203, about +58
    // estimated tokens (characters / 3.5)
    let spec = WordInspect::spec();
    let cost = spec.cost(None);
    assert_eq!(cost.chars, 790, "{cost:?}");
}
