//! `inherit` (decision inherit-back-2027-01-02): a cell's fill and lines and a text's colour taken off, so
//! that the table's style, the shape's own or its look shows again; what the reply says; one undo.

use crate::common::{call, session, DECK};
use crate::table_styles::{drawn, ok, open, package, part, table};
use ooxml_session::Session;
use serde_json::{json, Value};

const SLIDE: &str = "ppt/slides/slide1.xml";

struct Open {
    s: Session,
    doc: String,
    table: String,
}

impl Open {
    fn new() -> Open {
        let s = session();
        let doc = open(&s, DECK);
        let table = table(&s, &doc, "s:256");
        Open { s, doc, table }
    }

    #[track_caller]
    fn format(&self, mut cells: Value) -> Value {
        (cells["doc"], cells["target"], cells["action"]) = (json!(self.doc), json!(self.table), json!("format_cells"));
        ok(&self.s, "ppt_edit_table", cells)
    }

    #[track_caller]
    fn text(&self, target: &str, colour: &str) -> Value {
        let items = json!([{"target": target, "color": colour}]);
        ok(&self.s, "ppt_format_text", json!({"doc": self.doc, "items": items}))
    }

    fn slide(&self) -> String {
        part(&package(&self.s, &self.doc), SLIDE)
    }

    fn seen(&self) -> String {
        drawn(&self.s, &self.doc, 0)
    }
}

#[test]
fn a_cells_own_fill_goes_and_the_table_is_drawn_as_before_it() {
    let open = Open::new();
    let before = open.seen();
    open.format(json!({"rows": [1], "fill": "accent3"}));
    let filled = open.seen();
    assert_ne!(filled, before);
    let reply = open.format(json!({"rows": [1], "fill": "Inherit "}));
    assert_eq!(reply["changed"], json!([open.table]));
    assert_eq!(reply["summary"], json!(format!("format_cells on table {}", open.table)));
    assert_eq!(open.seen(), before);
    ok(&open.s, "undo", json!({"doc": open.doc}));
    assert_eq!(open.seen(), filled);
    // none is a fill of its own too
    open.format(json!({"rows": [1], "fill": "none"}));
    assert_ne!(open.seen(), before);
    open.format(json!({"fill": "inherit"}));
    assert_eq!(open.seen(), before);
}

#[test]
fn nothing_to_take_off_is_no_change_and_no_step() {
    let open = Open::new();
    let before = open.seen();
    open.format(json!({"rows": [1], "fill": "accent3"}));
    let filled = open.slide();
    let borders = json!([{"side": "all", "width": 0, "color": "inherit"}]);
    let reply = open.format(json!({"rows": [2], "fill": "inherit", "borders": borders}));
    assert_eq!(reply["changed"], json!([]), "{reply}");
    assert!(reply["summary"].as_str().unwrap().contains("no change"), "{reply}");
    assert_eq!(open.slide(), filled);
    // one undo goes past it, to before the fill
    ok(&open.s, "undo", json!({"doc": open.doc}));
    assert_eq!(open.seen(), before);
}

#[test]
fn a_line_goes_from_both_cells_of_its_edge_beside_a_merge_and_at_the_tables_edge() {
    for merge in [
        None,
        Some(json!({"row": 1, "col": 0, "to_row": 1, "to_col": 1})),
        Some(json!({"row": 1, "col": 0, "to_row": 2, "to_col": 0})),
    ] {
        let open = Open::new();
        if let Some(span) = &merge {
            ok(
                &open.s,
                "ppt_edit_table",
                json!({"doc": open.doc, "target": open.table, "action": "merge", "span": span}),
            );
        }
        let before = open.seen();
        let borders = |colour: &str, width: u32| json!([{"side": "all", "width": width, "color": colour}]);
        // one cell, every cell, and a line of none
        for (rows, columns) in [(json!([1]), json!([0])), (json!([0, 1, 2]), json!([0, 1]))] {
            for width in [3, 0] {
                open.format(json!({"rows": rows, "columns": columns, "borders": borders("#C00000", width)}));
                assert!(open.slide().contains("<a:lnB"), "{merge:?}");
                open.format(json!({"rows": rows, "columns": columns, "borders": borders("inherit", 1)}));
                let slide = open.slide();
                for line in ["<a:lnL", "<a:lnR", "<a:lnT", "<a:lnB"] {
                    assert!(!slide.contains(line), "{line} {merge:?}");
                }
                assert_eq!(open.seen(), before, "{merge:?}");
            }
        }
        // one side alone: the others stay
        let cell = |borders: Value| open.format(json!({"rows": [1], "columns": [0], "borders": borders}));
        let red = |side: &str| json!({"side": side, "width": 3, "color": "#C00000"});
        cell(json!([red("top"), red("left"), red("right")]));
        let three = open.seen();
        cell(json!([red("bottom")]));
        assert_ne!(open.seen(), three, "{merge:?}");
        cell(json!([{"side": "bottom", "width": 0, "color": "inherit"}]));
        assert_eq!(open.seen(), three, "{merge:?}");
    }
}

#[test]
fn the_reply_names_the_text_that_keeps_a_colour_and_only_where_there_is_one() {
    let open = Open::new();
    let (before, table) = (open.seen(), open.table.clone());
    let said = |reply: &Value| reply["summary"].as_str().unwrap().to_owned();
    let on =
        |place: &str| format!("text still has a colour of its own: ppt_format_text color inherit on {table}{place}");
    for (cells, place) in [
        (&["/cell2,1"][..], "/cell2,1"),
        (&["/row2"], "/row2"),
        (&["/row1", "/row2"], &format!("/row1, {table}/row2")),
        (&["/col1"], "/col1"),
        (&["/cell1,0", "/cell2,1"], &format!("/cell1,0, {table}/cell2,1")),
        (&[""], ""),
    ] {
        open.format(json!({"fill": "accent3"}));
        for cell in cells {
            open.text(&format!("{table}{cell}"), "bg1");
        }
        let reply = open.format(json!({"fill": "inherit"}));
        assert!(said(&reply).ends_with(&on(place)), "{reply}");
        // the fill alone is not the style's look yet; the call it names makes it so
        assert_ne!(open.seen(), before);
        for cell in cells {
            open.text(&format!("{table}{cell}"), "inherit");
        }
        assert_eq!(open.seen(), before);
        // a colour outside the cells named is none of this call's
        open.text(&format!("{table}/cell0,0"), "accent2");
        let reply = open.format(json!({"rows": [1, 2], "fill": "inherit"}));
        assert!(!said(&reply).contains("colour"), "{reply}");
        // nor of one that takes lines alone off
        let lines = json!([{"side": "all", "width": 0, "color": "inherit"}]);
        assert!(!said(&open.format(json!({"borders": lines}))).contains("colour"));
        open.text(&format!("{table}/cell0,0"), "inherit");
    }
}

#[test]
fn a_shapes_text_goes_back_to_its_looks_colour_and_follows_it() {
    let open = Open::new();
    let look = |words: &str| {
        let looks = json!([{"name": "card", "look": words}]);
        ok(&open.s, "ppt_set_theme", json!({"doc": open.doc, "looks": looks}))
    };
    look("fill bg1; line accent2 1; text accent2 14");
    let run = |text: &str, colour: &str| json!({"text": text, "color": colour});
    let item = json!({"preset": "rect", "look": "card", "box": {"x": 40, "y": 320, "w": 200, "h": 60},
        "paragraphs": [{"runs": [run("Berths ", "#C00000"), run("let", "accent4")]}]});
    let added = json!({"doc": open.doc, "slide": "s:256", "items": [item]});
    let shape = ok(&open.s, "ppt_add_shape", added)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let coloured = || {
        let slide = open.slide();
        let from = slide.find("Berths").unwrap();
        let from = slide[..from].rfind("<p:sp>").unwrap();
        slide[from..from + slide[from..].find("</p:sp>").unwrap()].to_owned()
    };
    assert!(coloured().contains("C00000"));
    // a run, then all of it
    open.text(&format!("{shape}/p0/r0"), "inherit");
    assert!(!coloured().contains("C00000") && coloured().contains("accent4"));
    open.text(&shape, "inherit");
    let now = coloured();
    assert!(!now.contains("accent4"), "{now}");
    let listed = |xml: &str| xml[xml.find("<a:lstStyle>").unwrap()..xml.find("</a:lstStyle>").unwrap()].to_owned();
    assert!(listed(&now).contains(r#"val="accent2""#), "{now}");
    // again: nothing there
    assert_eq!(open.text(&shape, "inherit")["changed"], json!([]));
    look("text accent6 14");
    let now = coloured();
    assert!(
        listed(&now).contains(r#"val="accent6""#) && !listed(&now).contains("accent2"),
        "{now}"
    );
}

#[test]
fn a_plain_shapes_text_goes_back_to_its_styles_colour() {
    let open = Open::new();
    let item = json!({"preset": "rect", "box": {"x": 40, "y": 320, "w": 200, "h": 60}, "text": "Ferries"});
    let added = json!({"doc": open.doc, "slide": "s:256", "items": [item]});
    let shape = ok(&open.s, "ppt_add_shape", added)["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let before = open.seen();
    open.text(&shape, "#C00000");
    assert_ne!(open.seen(), before);
    open.text(&shape, "inherit");
    assert_eq!(open.seen(), before);
    let refused = json!({"doc": open.doc, "items": [{"target": shape, "color": "inherited"}]});
    assert_eq!(call(&open.s, "ppt_format_text", refused)["ok"], json!(false));
}

/// The template check's fixes for cells called as they stand, until it has none.
#[test]
fn what_the_template_check_says_mends_cells_mends_them() {
    let open = Open::new();
    let told = || {
        let found = ok(&open.s, "check", json!({"doc": open.doc, "include": ["template"]}));
        let cells = found["data"]["template"]["cells"].as_array().unwrap().clone();
        let of_table = |cell: &Value| cell["at"][0].as_str().unwrap().starts_with(&open.table);
        cells.into_iter().filter(of_table).collect::<Vec<Value>>()
    };
    let (before, there) = (open.seen(), told().len());
    assert_eq!(there, 0);
    open.format(json!({"rows": [1, 2], "fill": "accent3"}));
    open.format(json!({"rows": [1], "borders": [{"side": "bottom", "width": 2, "color": "C00000"}]}));
    let departs = told();
    assert_eq!(departs.len(), 2, "{departs:?}");
    for cell in departs {
        let mut fix = cell["fix"].clone();
        assert_eq!(
            fix.as_object_mut().unwrap().remove("tool"),
            Some(json!("ppt_edit_table"))
        );
        open.format(fix);
    }
    assert_eq!(told(), [] as [Value; 0]);
    assert_eq!(open.seen(), before);
}
