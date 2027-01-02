//! Many writers on one deck at once equal their serial order (phase 4, S2): each writer calls
//! deck tools, seeded, and its own undo and redo (a writer's undo takes its latest step out
//! from under the others'); every call that commits is kept by the store's commit number
//! (`app.commit`: an undo's state number may repeat an older one, or a take-out renumber the
//! later ones), and made again by replaying the committed calls one at a time in that order,
//! each answering the same version. As each commits, the concurrent run's version of that
//! number (where its history still numbers one so) must hold the serial replay's ids in the
//! file -- the slides' `sldId`s and each slide's shape ids (`cNvPr/@id`) -- and its content;
//! at the end, every number both histories keep must name the same id ledger in each, the ids
//! the session has seen since the deck was opened (its `DeckDoc`'s ledger) included. (The
//! ids seen are compared at the end, not as each version is published: a take-out gives a
//! state it rewrites, or an earlier one it puts back under a later step, the number of a
//! state whose ids in the file and content it holds but whose ids seen differ, and the
//! history keeps the head-most of the states so numbered.) The ported tools' calls commit (since T3a: ppt_add_shape
//! with the smallest arguments it takes); the rest are refused, committing nothing, and the
//! same harness compares each tool's commits as it is ported. Another editor (phase 4 CF-D1)
//! makes versions of its own beside them -- the head saved, one of the same calls run on it
//! in a session of its own -- taken in by `Session::refresh`; the serial replay takes each in
//! at its place and must hand back the same steps.
//!
//! Since CF-D2 the writers and the other editor call the tools on real targets, drawn from the
//! deck as it is when each call is made ([`real_call`]: the slides, shapes, tables and charts
//! it has, with text, moves, cells, new shapes, restacks, deletions, duplicated, new and deleted
//! slides, layouts, tables, charts, comments, undo and redo; since the CF audit a call whose
//! target another writer took out meanwhile is refused before it draws an id), each call that
//! answers `internal` failing the run, and each compared version
//! must hold the serial replay's content too, part by part, not only its ids: two writers of two shapes of one slide commit without preparing
//! again, the later one's patches moved past the earlier's, which must give the serial result.
//! The other editor mostly changes one shape of a slide, or adds one ([`shape_call`]): its
//! versions come in by shape, the writers' steps on the slide's other shapes kept. Since
//! CF-D2 PR3 both mixes spread over the tools that read by shape: text formatted or written as
//! paragraphs, shapes moved or filled, restacked, aligned, grouped and ungrouped, tables'
//! rows and cells changed, icons put in their cells (each kept with its row), and new shapes with
//! a paragraph or fitted to their text. Since
//! CF-D3 the other editor also comments ([`comment_call`]: a thread on a slide or a shape, or
//! a reply), and the writers reply as well as comment: both sides' comments merge by comment;
//! both sides also add and duplicate layouts ([`layout_call`]), which merge by layout, and add
//! shapes to one layout; the other editor makes groups of new shapes ([`grouped`]). Every shape
//! id is once in its part in every version. No
//! committed call sent an address given before for something else than their version brought
//! under it ([`Rule`]).

use crate::common::{session, DECK};
use ooxml_opc::Package;
use ooxml_session::{AnyVersion, CallContext, Caller, DocId, DocKind, RefreshFrom, Session};
use ooxml_session_slides::DeckDoc;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::table::table_of;
use ooxml_slides::{Deck, Seen, ShapeIndex};
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A seeded generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n as u64) as usize
    }
}

/// What a writer did that committed a version: a tool call, by name with its arguments.
#[derive(Debug, Clone)]
struct Op(String, Value);

/// What committed a version: a writer's call, or another editor's version made from the
/// version `base` and taken in, handing back the steps `back` (state numbers).
#[derive(Debug, Clone)]
enum Made {
    Call(String, Op),
    Foreign {
        base: u64,
        file: Arc<[u8]>,
        back: Vec<u64>,
        /// Whether a slide of theirs came in by shape (its blocks name shapes).
        by_shape: bool,
    },
}

/// Another editor's version of the deck `doc` of `session` taken in: made from the head as
/// it is (one call that changes something, run on it in a session of its own), with the
/// version it made, where it made one.
fn foreign(session: &Session, doc: &DocId, rng: &mut Rng) -> Option<((u64, u64), Made)> {
    loop {
        let head = session.snapshot(doc).unwrap();
        let base = head.version();
        let bytes: Arc<[u8]> = head.package().save().unwrap().into();
        let file = their_file(&bytes, rng);
        // (the writers work on meanwhile, so that both sides draw the same ids)
        let since = std::time::Instant::now();
        while session.snapshot(doc).unwrap().version() < base + 4 && since.elapsed().as_millis() < 100 {
            std::thread::yield_now();
        }
        let token = format!("{}-{base}", session.nonce());
        match session.refresh(
            doc,
            &RefreshFrom::token(&token),
            Arc::clone(&file),
            "Ada",
            &CallContext::default(),
        ) {
            // the head it was made from let go meanwhile: their next save, from the head now
            Err(ooxml_session::SessionError::RefreshBase(_)) => {}
            Err(error) => panic!("refresh on {base}: {error}"),
            Ok(done) => {
                let back: Vec<u64> = done.handed_back.iter().map(|h| h.step).collect();
                // (a shape's address: `256.3`; a slide's, `s:256`)
                let by_shape = done.blocks.iter().any(|b| b.contains('.'));
                let made = (done.changed || !back.is_empty()).then_some(((done.version, done.number), ()));
                return made.map(|(at, ())| {
                    (
                        at,
                        Made::Foreign {
                            base,
                            file,
                            back,
                            by_shape,
                        },
                    )
                });
            }
        }
    }
}

/// Their file: `bytes` opened in a session of their own, one call that changes something run
/// on it (the first of up to twenty drawn), saved: mostly a shape's text, its place or a new
/// shape on a slide the writers work on too ([`shape_call`]), else one of the writers' calls.
fn their_file(bytes: &Arc<[u8]>, rng: &mut Rng) -> Arc<[u8]> {
    let other = session();
    let doc = other.open(Arc::clone(bytes), DocKind::Pptx, "theirs.pptx").unwrap();
    for n in 0..20 {
        let op = match rng.below(10) {
            0..7 => shape_call(&other, &doc, rng, n),
            7 => comment_call(&other, &doc, rng, n),
            8 if rng.below(2) == 0 => {
                let head = other.snapshot(&doc).unwrap();
                let deck = Deck::read(head.package().clone()).unwrap();
                layout_call(&deck, rng, &doc.to_string(), &format!("their writer {n}"))
            }
            _ => real_call(&other, &doc, rng, "their writer", n),
        };
        if op.0 != "undo" && run(&other, "their writer", &op).is_some() {
            if op.0 == "ppt_add_shape" && rng.below(2) == 0 {
                grouped(&other, &doc, op);
            }
            break;
        }
    }
    other.save(&doc).unwrap().into()
}

/// The new shape the call `op` added to a slide of `doc`, and one more such, grouped: new
/// members in a new group, under ids the writers draw too. (A layout holds no group.)
fn grouped(session: &Session, doc: &DocId, op: Op) {
    let slide = op.1["slide"].as_str().unwrap_or_default().to_owned();
    if !slide.starts_with("s:") || run(session, "their writer", &op).is_none() {
        return;
    }
    let deck = Deck::read(session.snapshot(doc).unwrap().package().clone()).unwrap();
    let id = slide.trim_start_matches("s:").parse().unwrap();
    let index = deck.shape_index(&deck.slide(id).unwrap().part).unwrap();
    let top: Vec<String> = index
        .shapes()
        .iter()
        .filter(|s| s.path.len() == 1)
        .map(|s| format!("{id}.{}", s.local))
        .collect();
    let targets = top.get(top.len().saturating_sub(2)..).unwrap_or_default();
    let arguments = serde_json::json!({"doc": doc.to_string(), "targets": targets, "action": "group"});
    run(session, "their writer", &Op("ppt_arrange".into(), arguments));
}

/// Another editor's call on one shape of a slide (CF-D2: the writers work on the same
/// slides): its text (plain, as paragraphs, or formatted), its place or fill, its place in the
/// stack or on the slide, or a new text box beside it.
fn shape_call(session: &Session, doc: &DocId, rng: &mut Rng, n: usize) -> Op {
    let head = session.snapshot(doc).unwrap();
    let deck = Deck::read(head.package().clone()).unwrap();
    let d = doc.to_string();
    let Some(slide) = deck.slides().get(rng.below(deck.slides().len().max(1))) else {
        return Op(
            "ppt_add_slide".into(),
            serde_json::json!({"doc": d, "layout": "Authoring Contract Layout"}),
        );
    };
    let tree = head.package().tree(&slide.part).unwrap().unwrap();
    let index = ShapeIndex::of_part(tree.root());
    let top: Vec<String> = index
        .shapes()
        .iter()
        .filter(|s| s.path.len() == 1)
        .map(|s| format!("{}.{}", slide.id, s.local))
        .collect();
    let text = format!("their writer {n}");
    let pick = rng.below(100);
    if top.is_empty() || pick >= 75 {
        let sheet = sheet_of(rng, slide.id);
        return new_shape(rng, &d, &sheet, &text);
    }
    let target = &top[rng.below(top.len())];
    let (name, arguments) = match pick {
        0..30 => (
            "ppt_set_text",
            serde_json::json!({"doc": d, "items": [{"target": target, "text": text}]}),
        ),
        30..50 => text_call(rng, &d, target, &text),
        50..65 => shape_change(rng, &d, target),
        _ => arrange_call(rng, &d, (target, target), None),
    };
    Op(name.into(), arguments)
}

/// Another editor's comment (CF-D3): a reply to a thread the deck has, else a new thread on a
/// slide or one of its shapes.
fn comment_call(session: &Session, doc: &DocId, rng: &mut Rng, n: usize) -> Op {
    let head = session.snapshot(doc).unwrap();
    let deck = Deck::read(head.package().clone()).unwrap();
    let d = doc.to_string();
    let text = format!("their comment {n}");
    if let Some(reply) = reply_call(&deck, rng, &d, "their writer", &text) {
        return reply;
    }
    let Some(slide) = deck.slides().get(rng.below(deck.slides().len().max(1))) else {
        return Op(
            "ppt_add_slide".into(),
            serde_json::json!({"doc": d, "layout": "Authoring Contract Layout"}),
        );
    };
    let tree = head.package().tree(&slide.part).unwrap().unwrap();
    let index = ShapeIndex::of_part(tree.root());
    let mut targets: Vec<String> = index
        .shapes()
        .iter()
        .filter(|s| s.path.len() == 1)
        .map(|s| format!("{}.{}", slide.id, s.local))
        .collect();
    targets.push(format!("s:{}", slide.id));
    let target = &targets[rng.below(targets.len())];
    Op(
        "ppt_comments".into(),
        serde_json::json!({"doc": d, "action": "add", "author": "their writer", "items": [{"target": target, "text": text}]}),
    )
}

/// A reply by `author` to a thread of `deck` (one time in two where it has one).
fn reply_call(deck: &Deck, rng: &mut Rng, d: &str, author: &str, text: &str) -> Option<Op> {
    let threads = ooxml_slides::comments::threads(deck.package(), deck.presentation(), deck.slides()).ok()?;
    let modern: Vec<&ooxml_slides::comments::Thread> = threads.iter().filter(|t| !t.legacy).collect();
    if modern.is_empty() || rng.below(2) == 0 {
        return None;
    }
    let thread = modern[rng.below(modern.len())];
    Some(Op(
        "ppt_comments".into(),
        serde_json::json!({"doc": d, "action": "reply", "author": author, "items": [{"comment": thread.address, "text": text}]}),
    ))
}

/// Where a new shape goes: the slide `slide`, or one time in eight the first layout, which both
/// sides so add shapes to.
fn sheet_of(rng: &mut Rng, slide: u32) -> String {
    if rng.below(8) == 0 {
        return "L1".to_owned();
    }
    format!("s:{slide}")
}

/// A new shape on the slide or layout `sid`: a text box of plain text, of a paragraph, or fitted to
/// its text.
fn new_shape(rng: &mut Rng, d: &str, sid: &str, text: &str) -> Op {
    let (x, y) = (rng.below(600), rng.below(400));
    let mut item = serde_json::json!({"preset": "textbox", "text": text, "box": {"x": x, "y": y, "w": 120, "h": 40}});
    match rng.below(3) {
        0 => {}
        1 => {
            item.as_object_mut().unwrap().remove("text");
            item["paragraphs"] = serde_json::json!([{"runs": [{"text": text, "bold": true}], "bullet": "bullet"}]);
        }
        // (refused on a layout, once a preview has drawn an id: no commit of the call's)
        _ => item["fit_height"] = Value::Bool(sid != "L1"),
    }
    Op(
        "ppt_add_shape".into(),
        serde_json::json!({"doc": d, "slide": sid, "items": [item]}),
    )
}

/// A shape's text formatted (`ppt_format_text`), or written as a paragraph with a bullet
/// and a frame (`ppt_set_text`).
fn text_call(rng: &mut Rng, d: &str, target: &str, text: &str) -> (&'static str, Value) {
    if rng.below(2) == 0 {
        let size = 10 + rng.below(20);
        return (
            "ppt_format_text",
            serde_json::json!({"doc": d, "items": [{"target": target, "bold": rng.below(2) == 0, "size": size,
                "bullet": "bullet"}]}),
        );
    }
    (
        "ppt_set_text",
        serde_json::json!({"doc": d, "items": [{"target": target, "paragraphs": [{"runs": [{"text": text,
            "italic": true}], "bullet": "bullet"}], "frame": {"anchor": "middle"}}]}),
    )
}

/// A shape moved, or filled.
fn shape_change(rng: &mut Rng, d: &str, target: &str) -> (&'static str, Value) {
    let item = if rng.below(3) == 0 {
        let fill = ["accent1", "accent2", "#336699"][rng.below(3)];
        serde_json::json!({"target": target, "fill": fill})
    } else {
        serde_json::json!({"target": target, "x": rng.below(600), "y": rng.below(400)})
    };
    ("ppt_set_shape", serde_json::json!({"doc": d, "items": [item]}))
}

/// A table's rows, cells or sizes changed: a row inserted or deleted, its cells filled, a text that makes
/// its row taller or less tall, its rows fitted; or an icon put in a cell of it.
fn table_call(rng: &mut Rng, d: &str, table: &str) -> (&'static str, Value) {
    let arguments = match rng.below(8) {
        0 => serde_json::json!({"doc": d, "target": table, "action": "insert_row", "index": rng.below(2)}),
        2 => serde_json::json!({"doc": d, "target": table, "action": "delete_row", "index": rng.below(2)}),
        3 | 4 => {
            let icon = serde_json::json!({"image": "b1", "target": format!("{table}/cell{},0", rng.below(2))});
            return ("ppt_add_picture", serde_json::json!({"doc": d, "items": [icon]}));
        }
        1 => {
            let fill = ["accent2", "inherit"][rng.below(2)];
            serde_json::json!({"doc": d, "target": table, "action": "format_cells", "fill": fill, "rows": [0]})
        }
        5 | 6 => {
            let cell = serde_json::json!({"row": rng.below(2), "col": 1, "text": "line\n".repeat(rng.below(4))});
            serde_json::json!({"doc": d, "target": table, "action": "set_cells", "cells": [cell]})
        }
        _ => serde_json::json!({"doc": d, "target": table, "action": "fit_rows"}),
    };
    ("ppt_edit_table", arguments)
}

/// The shape `target` restacked or lined up on the slide; with `other`, the two grouped or moved
/// together; a `group` ungrouped.
fn arrange_call(
    rng: &mut Rng,
    d: &str,
    (target, other): (&str, &str),
    group: Option<&String>,
) -> (&'static str, Value) {
    let arguments = match rng.below(8) {
        4 => {
            let edge = ["left", "top", "center"][rng.below(3)];
            serde_json::json!({"doc": d, "targets": [target], "action": "align", "edge": edge, "to": "slide"})
        }
        5 if other != target => serde_json::json!({"doc": d, "targets": [target, other], "action": "group"}),
        6 if group.is_some() => serde_json::json!({"doc": d, "targets": [group], "action": "ungroup"}),
        7 => {
            let (dx, dy) = (rng.below(3) * 10, rng.below(3) * 10);
            serde_json::json!({"doc": d, "targets": [target, other], "action": "move", "dx": dx, "dy": dy})
        }
        pick => {
            let action = ["front", "back", "forward", "backward"][pick % 4];
            serde_json::json!({"doc": d, "targets": [target], "action": action})
        }
    };
    ("ppt_arrange", arguments)
}

/// A deck's id ledger at one version: each slide's `sldId` in order with the shape ids of its
/// part, and the ids seen since the deck was opened.
fn ledger(version: &AnyVersion) -> (BTreeMap<u32, Vec<String>>, Seen) {
    let seen = version
        .snapshot::<DeckDoc>()
        .expect("a deck's version")
        .doc()
        .seen()
        .added()
        .clone();
    (file_ids(version.package()), seen)
}

/// Each slide's `sldId` in order, with the shape ids of its part: no id twice, here or in a
/// layout or master.
fn file_ids(package: &Package) -> BTreeMap<u32, Vec<String>> {
    crate::one_id::each_once(package);
    let deck = Deck::read(package.clone()).unwrap();
    deck.slides()
        .iter()
        .map(|slide| {
            let tree = package.tree(&slide.part).unwrap().unwrap();
            let mut ids = Vec::new();
            shape_ids(tree.root(), &mut ids);
            (slide.id, ids)
        })
        .collect()
}

fn shape_ids(element: &Element, out: &mut Vec<String>) {
    if local(element) == "cNvPr" {
        out.extend(attr(element, "id").map(str::to_owned));
    }
    for child in ooxml_xml::view::elements(element) {
        shape_ids(child, out);
    }
}

/// A call on a real target of the deck `doc` of `session` as it is now: a shape's text
/// (plain, as paragraphs, or formatted), a table's cell, rows or fill, a shape moved or
/// filled, a text box added, a shape restacked, aligned, grouped, ungrouped or deleted, a slide
/// duplicated, added (at a place in the list), deleted or put on a layout, a table added, a
/// chart added or its legend moved, a comment added, a layout added or duplicated
/// ([`layout_call`]), the writer's undo or redo (`n`: the writer's op count, in its text).
fn real_call(session: &Session, doc: &DocId, rng: &mut Rng, writer: &str, n: usize) -> Op {
    let head = session.snapshot(doc).unwrap();
    let package = head.package();
    let deck = Deck::read(package.clone()).unwrap();
    let d = doc.to_string();
    let slides = deck.slides();
    if slides.is_empty() {
        // (writers and another editor may each delete one of the last two slides)
        return Op(
            "ppt_add_slide".into(),
            serde_json::json!({"doc": d, "layout": "Authoring Contract Layout"}),
        );
    }
    let slide = &slides[rng.below(slides.len())];
    let tree = package.tree(&slide.part).unwrap().unwrap();
    let index = ShapeIndex::of_part(tree.root());
    let top: Vec<(String, Option<&str>)> = index
        .shapes()
        .iter()
        .filter(|s| s.path.len() == 1)
        .map(|s| {
            let element = ooxml_slides::reshape::shape_at(tree.root(), &s.path);
            let kind = match element.map(local) {
                Some("grpSp") => Some("group"),
                Some("graphicFrame") => element.and_then(|e| ["tbl", "chart"].into_iter().find(|kind| holds(e, kind))),
                _ => None,
            };
            (format!("{}.{}", slide.id, s.local), kind)
        })
        .collect();
    let text = format!("{writer} {n}");
    let sid = format!("s:{}", slide.id);
    let pick = rng.below(100);
    if top.is_empty() || (50..56).contains(&pick) {
        let sheet = sheet_of(rng, slide.id);
        return new_shape(rng, &d, &sheet, &text);
    }
    let (target, _) = &top[rng.below(top.len())];
    let of = |kind: &str| -> Vec<&String> { top.iter().filter(|(_, k)| *k == Some(kind)).map(|(a, _)| a).collect() };
    let (tables, charts, groups) = (of("tbl"), of("chart"), of("group"));
    let set_text = || {
        (
            "ppt_set_text",
            serde_json::json!({"doc": d, "items": [{"target": target, "text": text}]}),
        )
    };
    let (name, arguments) = match pick {
        0..20 => set_text(),
        20..30 => text_call(rng, &d, target, &text),
        30..36 if !tables.is_empty() => (
            "ppt_edit_table",
            serde_json::json!({"doc": d, "target": tables[rng.below(tables.len())], "action": "set_cells",
                "cells": [{"row": rng.below(2), "col": rng.below(2), "text": text}]}),
        ),
        36..42 if !tables.is_empty() => {
            let table = tables[rng.below(tables.len())];
            table_call(rng, &d, table)
        }
        30..42 => set_text(),
        42..50 => shape_change(rng, &d, target),
        56..60 => {
            let other = &top[rng.below(top.len())].0;
            let group = groups.get(rng.below(groups.len().max(1))).copied();
            arrange_call(rng, &d, (target, other), group)
        }
        60..62 => (
            "ppt_arrange",
            serde_json::json!({"doc": d, "targets": [target], "action": "delete"}),
        ),
        62..74 => slide_call(rng, pick, (&d, &sid, &text), slides.len(), &charts).unwrap_or_else(set_text),
        74..80 => match reply_call(&deck, rng, &d, writer, &text) {
            Some(op) => return op,
            None => (
                "ppt_comments",
                serde_json::json!({"doc": d, "action": "add", "author": writer, "items": [{"target": target, "text": text}]}),
            ),
        },
        80..90 => ("undo", serde_json::json!({"doc": d})),
        90..96 => ("undo", serde_json::json!({"doc": d, "redo": true})),
        _ => return layout_call(&deck, rng, &d, &text),
    };
    Op(name.into(), arguments)
}

/// A layout added to the deck `d`'s first master (after one of its layouts, or last), or one
/// of its layouts duplicated, named `text` (CF-D3: both sides' layouts merge by layout).
fn layout_call(deck: &Deck, rng: &mut Rng, d: &str, text: &str) -> Op {
    let layouts = deck.layouts().unwrap_or_default();
    let layout = layouts.get(rng.below(layouts.len().max(1))).map(|l| l.key.to_string());
    let arguments = match (rng.below(3), layout) {
        (0, Some(layout)) => {
            serde_json::json!({"doc": d, "action": "duplicate_layout", "target": layout, "text": format!("{text} copy")})
        }
        (1, Some(layout)) => serde_json::json!({"doc": d, "action": "add_layout", "target": layout, "text": text}),
        _ => serde_json::json!({"doc": d, "action": "add_layout", "text": text}),
    };
    Op("ppt_edit_master".into(), arguments)
}

/// A call on the slide `sid` (of `count`) of the deck `d` (`pick` from 62 to 74): the slide
/// duplicated, a slide added at a place in the list as it is now (which another writer may
/// shorten before it commits), the slide deleted or put on the layout, a table or a chart added
/// on it, or one of its `charts` changed; `None` where there is no such call (the last slide
/// is not deleted).
fn slide_call(
    rng: &mut Rng,
    pick: usize,
    (d, sid, text): (&str, &str, &str),
    count: usize,
    charts: &[&String],
) -> Option<(&'static str, Value)> {
    Some(match pick {
        62..64 => (
            "ppt_manage_slides",
            serde_json::json!({"doc": d, "action": "duplicate", "slide": sid}),
        ),
        64..66 => (
            "ppt_add_slide",
            serde_json::json!({"doc": d, "layout": "Authoring Contract Layout", "at": rng.below(count + 1) + 1}),
        ),
        66..68 if count > 1 => (
            "ppt_manage_slides",
            serde_json::json!({"doc": d, "action": "delete", "slide": sid}),
        ),
        68..70 => (
            "ppt_add_table",
            serde_json::json!({"doc": d, "slide": sid, "rows": 2, "columns": 2,
                "box": {"x": rng.below(400), "y": rng.below(300), "w": 200, "h": 60}}),
        ),
        70..72 => (
            "ppt_manage_slides",
            serde_json::json!({"doc": d, "action": "set_layout", "slide": sid, "layout": "Authoring Contract Layout"}),
        ),
        72..74 if !charts.is_empty() && rng.below(2) == 0 => ("edit_chart", {
            let position = ["top", "bottom", "left", "right"][rng.below(4)];
            serde_json::json!({"doc": d, "target": charts[rng.below(charts.len())], "action": "set_legend",
                "position": position})
        }),
        72..74 => (
            "edit_chart",
            serde_json::json!({"doc": d, "target": sid, "action": "add", "chart_type": "column",
                "box": {"x": rng.below(400), "y": rng.below(300), "w": 200, "h": 150},
                "categories": ["Q1", "Q2"], "data": [{"name": text, "values": [1, 2]}]}),
        ),
        _ => return None,
    })
}

/// Whether the graphic frame `frame` holds a `kind` (`tbl`, `chart`).
fn holds(frame: &Element, kind: &str) -> bool {
    local(frame) == kind || ooxml_xml::view::elements(frame).any(|e| holds(e, kind))
}

/// Whether two versions hold the same content, part by part (as each would save it).
fn same_content(a: &Package, b: &Package) -> bool {
    a.changed_parts(b).is_empty() && b.changed_parts(a).is_empty()
}

fn context(writer: &str) -> CallContext {
    CallContext {
        caller: Caller::named(writer),
        blobs: Some(crate::common::dot()),
        ..CallContext::default()
    }
}

/// One op of `writer`: the store's commit number and the version it committed, if it
/// committed one.
fn run(session: &Session, writer: &str, op: &Op) -> Option<(u64, u64)> {
    let Op(name, arguments) = op;
    let result = session.call(name, arguments.clone(), &context(writer));
    let commit = result.app.commit;
    let reply = Value::Object(result.to_json());
    // a call that changed something says what (a read, a refusal or a call that changed
    // nothing commits no version: one that did would put the serial replay's numbers out of
    // step with the commit order, which the replay checks); its version is the one it made,
    // where a read's is the head's, which another writer may have moved meanwhile
    let changed = ["created", "changed", "removed"]
        .iter()
        .any(|key| reply[*key].as_array().is_some_and(|said| !said.is_empty()));
    // a refusal is the call's answer, never a fault: an internal error is one wherever it is
    assert_ne!(
        reply["error"]["code"].as_str(),
        Some("internal"),
        "{writer}'s {name}: {reply}"
    );
    if reply["ok"] != Value::Bool(true) || !changed {
        return None;
    }
    Some((commit?, reply["version"].as_u64()?))
}

/// What one run did: the ops committed, another editor's versions taken in, the steps they
/// handed back.
#[derive(Debug, Default, Clone, Copy)]
struct Counts {
    committed: usize,
    foreign: usize,
    /// Their versions a slide of which came in by shape, and those that handed steps back.
    by_shape: usize,
    handing_back: usize,
    back: usize,
    /// The store's commits and the commits prepared again (conflicts) in the concurrent run.
    commits: u64,
    conflicts: u64,
}

impl Counts {
    fn add(self, other: Counts) -> Counts {
        Counts {
            committed: self.committed + other.committed,
            foreign: self.foreign + other.foreign,
            by_shape: self.by_shape + other.by_shape,
            handing_back: self.handing_back + other.handing_back,
            back: self.back + other.back,
            commits: self.commits + other.commits,
            conflicts: self.conflicts + other.conflicts,
        }
    }

    /// The store's commits, and how many times each was prepared on average.
    fn prepares(&self) -> String {
        #[allow(clippy::cast_precision_loss, reason = "a count of commits")]
        let per = (self.commits + self.conflicts) as f64 / self.commits.max(1) as f64;
        format!(
            "{} store commits, {} prepared again, {per:.2} prepares per commit",
            self.commits, self.conflicts
        )
    }
}

/// `writers` writers of `per_writer` ops each on one deck at once, and another editor's
/// `foreign_versions` beside them; each committed version's ledger against the serial
/// replay's.
fn writers_run(seed: u64, writers: usize, per_writer: usize, foreign_versions: usize) -> Counts {
    writers_calling(real_call, seed, writers, per_writer, foreign_versions)
}

/// [`writers_run`] of writers that each draw their ops by `call`.
fn writers_calling(
    call: fn(&Session, &DocId, &mut Rng, &str, usize) -> Op,
    seed: u64,
    writers: usize,
    per_writer: usize,
    foreign_versions: usize,
) -> Counts {
    let shared = session();
    let doc = shared.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let mut records: Vec<((u64, u64), Made)> = Vec::new();
    std::thread::scope(|scope| {
        let other = {
            let (shared, doc) = (&shared, &doc);
            scope.spawn(move || {
                let mut rng = Rng(seed ^ 0x00C0_FFEE);
                (0..foreign_versions)
                    .filter_map(|_| {
                        std::thread::yield_now();
                        foreign(shared, doc, &mut rng)
                    })
                    .collect::<Vec<_>>()
            })
        };
        let handles: Vec<_> = (0..writers)
            .map(|w| {
                let (shared, doc) = (&shared, &doc);
                scope.spawn(move || {
                    let mut rng = Rng(seed ^ (w as u64 + 1).wrapping_mul(0x9E37_79B9));
                    let name = format!("writer {w}");
                    let mut out = Vec::new();
                    for n in 0..per_writer {
                        let op = call(shared, doc, &mut rng, &name, n);
                        if let Some(made) = run(shared, &name, &op) {
                            out.push((made, Made::Call(name.clone(), op)));
                        }
                    }
                    out
                })
            })
            .collect();
        for handle in handles {
            records.extend(handle.join().unwrap());
        }
        records.extend(other.join().unwrap());
    });
    records.sort_by_key(|r| r.0);
    let stats = shared.store_stats(&doc).unwrap();
    replay_serially(seed, &records, &shared, &doc);
    let start = Counts {
        commits: stats.commits,
        conflicts: stats.conflicts,
        ..Counts::default()
    };
    records.iter().fold(start, |c, (_, made)| match made {
        Made::Call(..) => Counts {
            committed: c.committed + 1,
            ..c
        },
        Made::Foreign { back, by_shape, .. } => Counts {
            foreign: c.foreign + 1,
            by_shape: c.by_shape + usize::from(*by_shape),
            handing_back: c.handing_back + usize::from(!back.is_empty()),
            back: c.back + back.len(),
            ..c
        },
    })
}

/// Each slide's shapes' local ids.
type Locals = BTreeMap<u32, BTreeSet<String>>;

fn locals(package: &Package) -> Locals {
    let deck = Deck::read(package.clone()).unwrap();
    let on = |slide: &ooxml_slides::SlideEntry| {
        let index = deck.shape_index(&slide.part).unwrap();
        (slide.id, index.shapes().iter().map(|s| s.local.clone()).collect())
    };
    deck.slides().iter().map(on).collect()
}

/// What the addresses given so far stand for, told from the versions alone: no committed call
/// names a slide or a shape of theirs by an address that was here before for another.
#[derive(Default)]
struct Rule {
    /// The addresses of each version, by the store's commit number.
    versions: BTreeMap<u64, Locals>,
    /// Theirs under an address given before: a slide whole, or a shape on one.
    theirs: BTreeSet<(u32, Option<String>)>,
}

impl Rule {
    /// Their version `file`, made from the version `base`, lands.
    fn landed(&mut self, base: u64, file: &Package) {
        let Some(on) = self.versions.get(&base).cloned() else {
            return;
        };
        for (slide, shapes) in locals(file) {
            let given = |local: Option<&String>| {
                let mut before = self.versions.values().filter_map(|v| v.get(&slide));
                before.any(|had| local.is_none_or(|local| had.contains(local)))
            };
            match on.get(&slide) {
                None if given(None) => {
                    self.theirs.insert((slide, None));
                }
                None => {}
                Some(had) => {
                    let new: Vec<String> = shapes
                        .into_iter()
                        .filter(|l| !had.contains(l) && given(Some(l)))
                        .collect();
                    self.theirs.extend(new.into_iter().map(|local| (slide, Some(local))));
                }
            }
        }
    }

    /// A call that commits sends the arguments `sent`.
    fn kept(&self, sent: &Value) {
        match sent {
            Value::Array(items) => items.iter().for_each(|item| self.kept(item)),
            Value::Object(map) => map.values().for_each(|item| self.kept(item)),
            Value::String(text) => {
                let address = text
                    .strip_prefix("s:")
                    .unwrap_or(text)
                    .split('/')
                    .next()
                    .unwrap_or_default();
                let (slide, local) = address.split_once('.').map_or((address, None), |(s, l)| (s, Some(l)));
                let Ok(slide) = slide.parse() else { return };
                let theirs = |local: Option<&str>| self.theirs.contains(&(slide, local.map(str::to_owned)));
                assert!(
                    !theirs(None) && !local.is_some_and(|local| theirs(Some(local))),
                    "{text} was given for another"
                );
            }
            _ => {}
        }
    }
}

/// `records`, in commit order, replayed on the deck as opened: each call and each of their
/// versions committing the same version, handing back the same steps; every version's
/// ledger the concurrent run's (`shared`'s `doc`).
fn replay_serially(seed: u64, records: &[((u64, u64), Made)], shared: &Session, doc: &DocId) {
    let serial = session();
    let replayed = serial.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let mut rule = Rule::default();
    let opened = serial.snapshot(&replayed).unwrap();
    rule.versions.insert(opened.version(), locals(opened.package()));
    for (at, (made, what)) in records.iter().enumerate() {
        match what {
            Made::Call(writer, op) => {
                rule.kept(&op.1);
                assert_eq!(
                    run(&serial, writer, op),
                    Some(*made),
                    "seed {seed}: commit order ({op:?})"
                );
            }
            Made::Foreign { base, file, back, .. } => {
                let package = Package::open(Arc::clone(file), &ooxml_base::Limits::default()).unwrap();
                rule.landed(*base, &package);
                let token = format!("{}-{base}", serial.nonce());
                let done = serial
                    .refresh(
                        &replayed,
                        &RefreshFrom::token(&token),
                        Arc::clone(file),
                        "Ada",
                        &CallContext::default(),
                    )
                    .unwrap();
                let again: Vec<u64> = done.handed_back.iter().map(|h| h.step).collect();
                assert_eq!(&again, back, "seed {seed}: the steps handed back at {made:?}");
                assert_eq!(
                    (done.version, done.number),
                    *made,
                    "seed {seed}: commit order (their version)"
                );
            }
        }
        let here = serial.snapshot(&replayed).unwrap();
        rule.versions.insert(here.version(), locals(here.package()));
        // the concurrent run's version of that number, where the history still numbers one so
        // (a later take-out renumbers the states after the step it takes) and no later call
        // published that number again, against the serial replay's head: its ids in the file
        // and its content (its ids seen, at the end)
        let version = made.1;
        if records
            .get(at + 1..)
            .unwrap_or_default()
            .iter()
            .any(|later| later.0 .1 == version)
        {
            continue;
        }
        let Some(theirs) = shared.numbered(doc, version).unwrap() else {
            continue;
        };
        let mine = serial.snapshot(&replayed).unwrap();
        assert_eq!(
            file_ids(mine.package()),
            file_ids(theirs.package()),
            "seed {seed}: version {version}"
        );
        assert!(
            same_content(mine.package(), theirs.package()),
            "seed {seed}: version {version}'s content: {:?}",
            mine.package().changed_parts(theirs.package())
        );
    }
    same_histories(seed, records, (shared, doc), (&serial, &replayed));
}

/// The histories of `shared`'s `doc` and of the serial replay's, `records` committed: alike at
/// every version both still number, and at the head.
fn same_histories(
    seed: u64,
    records: &[((u64, u64), Made)],
    (shared, doc): (&Session, &DocId),
    (serial, replayed): (&Session, &DocId),
) {
    // every version both histories still number, as each history keeps it at the end: the
    // same ledger, ids seen included (a take-out keeps an earlier state's number for a state
    // it rewrites, carrying the ids seen since: compared at the end, not as it was published)
    let numbers: BTreeSet<u64> = records.iter().map(|r| r.0 .1).collect();
    for version in numbers {
        let theirs = shared.numbered(doc, version).unwrap();
        let mine = serial.numbered(replayed, version).unwrap();
        assert_eq!(theirs.is_some(), mine.is_some(), "seed {seed}: version {version} kept");
        let (Some(theirs), Some(mine)) = (theirs, mine) else {
            continue;
        };
        assert_eq!(
            ledger(mine.any()),
            ledger(theirs.any()),
            "seed {seed}: version {version} as the history keeps it"
        );
        assert!(
            same_content(mine.package(), theirs.package()),
            "seed {seed}: version {version}'s content as the history keeps it"
        );
    }
    // the head of both is the same ledger, and a refused call left the deck as opened
    let head = shared.snapshot(doc).unwrap();
    let mine = serial.snapshot(replayed).unwrap();
    assert_eq!(ledger(head.any()), ledger(mine.any()));
    assert!(
        same_content(head.package(), mine.package()),
        "seed {seed}: the head's content"
    );
}

/// A writer's own undo taken out from under another writer's later step stays across a new
/// step (ooxml-edit drops only plain own undos), and its redo is refused, entangled, in
/// ooxml-edit's words where the later writer changed what it changed since.
#[test]
fn an_own_undo_taken_out_comes_back_unless_what_it_changed_changed_since() {
    let shared = session();
    let doc = shared.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let d = doc.to_string();
    let call = |writer: &str, name: &str, arguments: Value| {
        Value::Object(shared.call(name, arguments, &context(writer)).to_json())
    };
    let text = |writer: &str, target: &str, words: &str| {
        let reply = call(
            writer,
            "ppt_set_text",
            serde_json::json!({"doc": d, "items": [{"target": target, "text": words}]}),
        );
        assert_eq!(reply["ok"], Value::Bool(true), "{reply}");
    };
    let undo = |writer: &str, redo: bool| call(writer, "undo", serde_json::json!({"doc": d, "redo": redo}));
    let added = call(
        "b",
        "ppt_add_slide",
        serde_json::json!({"doc": d, "layout": "Authoring Contract Layout"}),
    );
    assert_eq!(added["ok"], Value::Bool(true), "{added}");
    let slide = added["created"][0].as_str().unwrap_or("s:257").to_owned();
    let shape = |words: &str| {
        let reply = call(
            "b",
            "ppt_add_shape",
            serde_json::json!({"doc": d, "slide": slide, "items": [{"preset": "textbox", "text": words,
                "box": {"x": 10, "y": 10, "w": 120, "h": 40}}]}),
        );
        assert_eq!(reply["ok"], Value::Bool(true), "{reply}");
    };
    // taken out from under b's step (on a slide of its own), kept across b's next one, and
    // brought back
    text("a", "256.2", "a 1");
    shape("b 2");
    assert_eq!(undo("a", false)["ok"], Value::Bool(true));
    shape("b 3");
    let redone = undo("a", true);
    assert_eq!(redone["ok"], Value::Bool(true), "{redone}");
    // b changed what a's undone step changed: refused, entangled, nothing changed
    text("b", "256.1", "b 4");
    assert_eq!(undo("a", false)["ok"], Value::Bool(true));
    text("b", "256.2", "b 5");
    let refused = undo("a", true);
    assert_eq!(refused["error"]["code"], "entangled", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("cannot come back"), "{message}");
}

/// A writer's change of a table stays its own to take back after another writer added a layout: that
/// lays out no slide otherwise.
#[test]
fn a_table_edit_is_undone_beside_a_layout_added_later() {
    let shared = session();
    let doc = shared.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let d = doc.to_string();
    let call = |writer: &str, name: &str, arguments: Value| {
        let reply = Value::Object(shared.call(name, arguments, &context(writer)).to_json());
        assert_eq!(reply["ok"], Value::Bool(true), "{name}: {reply}");
    };
    let cell = serde_json::json!([{"row": 1, "col": 1, "text": "Plan"}]);
    let edit = serde_json::json!({"doc": d, "target": "256.5", "action": "set_cells", "cells": cell});
    call("a", "ppt_edit_table", edit);
    let layout = serde_json::json!({"doc": d, "action": "add_layout", "text": "Wide"});
    call("b", "ppt_edit_master", layout);
    call("a", "undo", serde_json::json!({"doc": d}));
}

#[test]
fn writers_on_one_deck_equal_their_serial_order() {
    for seed in [31u64, 32] {
        // (the ported tools' calls commit where a writer draws them; each commit's ledger is
        // compared with the serial replay's in the run)
        writers_run(seed, 4, 8, 0);
    }
}

/// Rows put in, taken out and made taller in the tables of one slide while others put icons in their
/// cells, or align one there is to a cell, which ties it to that: an icon put in beside such an edit goes with its row or moves along, as when one follows the
/// other. An edit that moves an icon looks at every shape of the slide, for the connectors glued to it; one
/// of a table without icons does not, so each writer makes a table, whose first icon comes in beside. (It
/// fails where the patch that ties an icon leaves out the table's key: `sheet_patch`.)
#[test]
fn writers_of_tables_rows_and_icons_equal_their_serial_order() {
    let on_a_table = |session: &Session, doc: &DocId, rng: &mut Rng, _: &str, n: usize| {
        let (d, place) = (
            doc.to_string(),
            serde_json::json!({"x": 20, "y": 20, "w": 200, "h": 60}),
        );
        if n == 0 {
            let data = serde_json::json!([["", "one"], ["", "two"], ["", "three"]]);
            let table = serde_json::json!({"doc": d, "slide": "s:256", "data": data, "box": place});
            return Op("ppt_add_table".into(), table);
        }
        let head = session.snapshot(doc).unwrap();
        let deck = Deck::read(head.package().clone()).unwrap();
        let tree = head.package().tree(&deck.slide(256).unwrap().part).unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let tables = index.shapes().iter();
        let tables = tables.filter(|s| shape_at(tree.root(), &s.path).and_then(table_of).is_some());
        let tables: Vec<String> = tables.map(|s| format!("256.{}", s.local)).collect();
        let table = &tables[rng.below(tables.len())];
        let pictures = index.shapes().iter();
        let pictures = pictures.filter(|s| shape_at(tree.root(), &s.path).is_some_and(|s| local(s) == "pic"));
        let icons: Vec<String> = pictures.map(|s| format!("256.{}", s.local)).collect();
        if !icons.is_empty() && rng.below(4) == 0 {
            let (icon, to) = (
                &icons[rng.below(icons.len())],
                format!("{table}/cell{},0", rng.below(2)),
            );
            let align = serde_json::json!({"doc": d, "targets": [icon], "action": "align", "to": to});
            return Op("ppt_arrange".into(), align);
        }
        let (name, arguments) = table_call(rng, &d, table);
        Op(name.into(), arguments)
    };
    let all = (400..416u64).fold(Counts::default(), |all, seed| {
        all.add(writers_calling(on_a_table, seed, 6, 6, 0))
    });
    assert!(all.committed > 300, "{}", all.committed);
}

/// Drawings that name one image put on one slide while others delete its shapes: the image's relationship
/// and its file go with the last picture that shows it, and not from under one drawn beside.
#[test]
fn writers_of_one_slides_pictures_equal_their_serial_order() {
    let on_the_slide = |session: &Session, doc: &DocId, rng: &mut Rng, writer: &str, n: usize| {
        let (d, head) = (doc.to_string(), session.snapshot(doc).unwrap());
        let tree = head.package().tree("ppt/slides/slide1.xml").unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let shapes: Vec<_> = index.shapes().iter().filter(|s| s.path.len() == 1).collect();
        if rng.below(5) < 2 && shapes.len() > 2 {
            let gone = format!("256.{}", shapes[rng.below(shapes.len())].local);
            let gone = serde_json::json!({"doc": d, "targets": [gone], "action": "delete"});
            return Op("ppt_arrange".into(), gone);
        }
        let svg = format!(
            "<svg viewBox='0 0 960 540'><image href='b1' width='9' x='{n}'/><text y='40'>{writer}</text></svg>"
        );
        Op(
            "ppt_add_svg".into(),
            serde_json::json!({"doc": d, "slide": "s:256", "svg": svg}),
        )
    };
    let all = (500..508u64).fold(Counts::default(), |all, seed| {
        all.add(writers_calling(on_the_slide, seed, 6, 8, 0))
    });
    assert!(all.committed > 250, "{}", all.committed);
}

#[test]
fn another_editors_versions_beside_writers_equal_their_serial_order() {
    let mut taken = 0;
    for seed in [51u64, 52, 53] {
        taken += writers_run(seed, 4, 6, 2).foreign;
    }
    assert!(taken > 0, "another editor's versions should come in");
}

/// Sixty seeds of eight writers (the gate's seeds job: `--ignored`, in release).
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn sixty_seeds_of_eight_writers() {
    let all = (300..360u64).fold(Counts::default(), |all, seed| all.add(writers_run(seed, 8, 6, 0)));
    println!(
        "60 seeds, 8 writers x 6 ops: {} ops committed; {}",
        all.committed,
        all.prepares()
    );
}

/// Sixty seeds of eight writers and another editor's four versions (the gate's seeds job:
/// `--ignored`, in release): per seed, the versions taken in and the steps handed back.
#[test]
#[ignore = "the end gate's long run: cargo test --release -- --ignored"]
fn sixty_seeds_of_eight_writers_and_another_editor() {
    let mut all = Counts::default();
    for seed in 300..360u64 {
        let c = writers_run(seed, 8, 6, 4);
        println!(
            "seed {seed}: another editor's {} versions ({} by shape, {} handing back), {} steps handed back, {} ops committed",
            c.foreign, c.by_shape, c.handing_back, c.back, c.committed
        );
        all = all.add(c);
    }
    println!(
        "60 seeds, 8 writers x 6 ops, another editor x 4: {} versions taken in ({} by shape, {} handing back), {} steps handed back, {} ops committed; {}",
        all.foreign,
        all.by_shape,
        all.handing_back,
        all.back,
        all.committed,
        all.prepares()
    );
}
