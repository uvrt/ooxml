//! `ppt_set_theme`'s `table_style` through a host (made-up data; decision
//! table-style-made-2026-12-31): the default style is the one of every table made after it in the same
//! batch, of typed cells, of a dataset's rows and of a drafted slide; two styles made in one batch;
//! one undo step.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_tiles::{host, ok, DECK};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use serde_json::{json, Value};
use std::sync::Arc;

fn package(s: &HostSession) -> Package {
    let bytes = s.session().save(&DocId::parse("d1").unwrap()).unwrap();
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// The style id of every table on the deck's slides.
fn styles(package: &Package) -> Vec<String> {
    let slides = package
        .part_names()
        .into_iter()
        .filter(|n| n.starts_with("ppt/slides/slide"));
    let xml = slides.map(|n| String::from_utf8(package.read(&n).unwrap().unwrap().to_vec()).unwrap());
    let ids = |xml: String| {
        let pieces = xml.split("<a:tableStyleId>").skip(1);
        pieces
            .map(|p| p.split('<').next().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    xml.flat_map(ids).collect()
}

fn op(tool: &str, mut arguments: Value) -> Value {
    arguments["doc"] = json!("d1");
    json!({"tool": tool, "arguments": arguments})
}

#[test]
fn every_table_made_after_it_in_one_batch_has_the_default_style() {
    let s = host(DECK, 3);
    let before = styles(&package(&s)).len();
    let style = |name: &str, default: bool, fill: &str| {
        let regions = json!([{"region": "header", "fill": fill}]);
        op(
            "ppt_set_theme",
            json!({"table_style": {"name": name, "default": default, "regions": regions}}),
        )
    };
    let at = |y: i64| json!({"x": 40, "y": y, "w": 400, "h": 60});
    let ops = json!([
        style("House", true, "accent1"),
        style("Other", false, "accent2"),
        op(
            "ppt_add_table",
            json!({"slide": "s:258", "box": at(100), "data": [["Part", "Score"], ["Access", "2"]]})
        ),
        op(
            "ppt_add_table",
            json!({"slide": "s:258", "box": at(200), "from": "d:areas", "from_columns": ["name", "score"]})
        ),
        op(
            "ppt_draft_slides",
            json!({"markdown": "# Scores\n\n| Part | Score |\n|---|---|\n| Access | 2 |"})
        ),
        op(
            "ppt_add_table",
            json!({"slide": "s:258", "box": at(300), "style": "other", "data": [["Part"], ["Access"]]})
        ),
    ]);
    let reply = ok(&s, "batch", json!({"ops": ops, "detail": "full"}));
    let id = |n: usize| {
        let id = &reply["data"]["ops"][n]["data"]["table_style"]["id"];
        id.as_str().unwrap_or_else(|| panic!("{reply:#}")).to_owned()
    };
    let (house, other) = (id(0), id(1));
    assert_ne!(house, other);
    let found = styles(&package(&s));
    let count = |id: &str| found.iter().filter(|f| *f == id).count();
    assert_eq!(
        (found.len() - before, count(&house), count(&other)),
        (4, 3, 1),
        "{found:?}"
    );
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(styles(&package(&s)).len(), before);
}
