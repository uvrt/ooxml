//! Decisions made in a work that holds only a stretch of its container (lane
//! fix-move-read-2): each gives what the whole container would, as docx-agent decides it on
//! the whole part -- or keeps what the whole-part answer would lose.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::editor_with_body;
use ooxml_store::Caller;
use ooxml_word_edit::{DeleteBlock, Editor, RemoveControl, RevisionPolicy, Tracking};

const DATE: &str = "2026-11-17T10:00:00Z";

fn body(editor: &Editor) -> String {
    let tree = editor
        .store()
        .snapshot()
        .doc()
        .tree("word/document.xml")
        .unwrap()
        .unwrap();
    String::from_utf8(tree.write()).unwrap()
}

fn paragraph(id: &str, text: &str) -> String {
    format!(r#"<w:p w14:paraId="{id}" w14:textId="77777777"><w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

fn control(id: u32, paragraph_id: &str) -> String {
    format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="{id}"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
        paragraph(paragraph_id, "Inside")
    )
}

/// `cc:402` between a bookmark start Word displaced by the control before it (`prev`) and a
/// paragraph: the start is still beside that control once `cc:402` goes.
fn displaced_beside_two_controls() -> Editor {
    editor_with_body(&format!(
        r#"{}{}<w:bookmarkStart w:id="7" w:name="kept" w:displacedByCustomXml="prev"/>{}<w:p w14:paraId="1A2B4004" w14:textId="77777777"><w:r><w:t>After</w:t></w:r><w:bookmarkEnd w:id="7"/></w:p>"#,
        paragraph("1A2B4001", "Before"),
        control(401, "1A2B4002"),
        control(402, "1A2B4003"),
    ))
}

#[test]
fn a_mark_displaced_by_the_control_before_it_stays_so_when_the_next_control_is_deleted() {
    let editor = displaced_beside_two_controls();
    editor
        .run(
            &Caller::anonymous(),
            &DeleteBlock {
                target: ooxml_word_model::address::Address::from("cc:402".to_owned()),
                policy: RevisionPolicy::Untracked,
            },
        )
        .unwrap();
    let body = body(&editor);
    assert!(!body.contains("1A2B4003"), "the control went with its content");
    assert!(
        body.contains(r#"w:name="kept" w:displacedByCustomXml="prev""#),
        "{body}"
    );
}

#[test]
fn a_mark_displaced_by_the_control_before_it_stays_so_when_the_next_control_is_taken_out() {
    let editor = displaced_beside_two_controls();
    editor
        .run(
            &Caller::anonymous(),
            &RemoveControl {
                control: "cc:402".to_owned(),
                policy: RevisionPolicy::Untracked,
            },
        )
        .unwrap();
    let body = body(&editor);
    assert!(body.contains("1A2B4003"), "its content kept");
    assert!(
        body.contains(r#"w:name="kept" w:displacedByCustomXml="prev""#),
        "{body}"
    );
}

fn ins(id: u32, author: &str) -> String {
    format!(r#"<w:ins w:id="{id}" w:author="{author}" w:date="{DATE}"/>"#)
}

/// A table of one row, the row and its paragraph's mark inserted by `A`, its text by
/// `text_by`.
fn table(row_id: &str, paragraph_id: &str, ids: u32, text_by: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr w14:paraId="{row_id}" w14:textId="77777777"><w:trPr>{}</w:trPr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p w14:paraId="{paragraph_id}" w14:textId="77777777"><w:pPr><w:rPr>{}</w:rPr></w:pPr><w:ins w:id="{}" w:author="{text_by}" w:date="{DATE}"><w:r><w:t>Theirs {row_id}</w:t></w:r></w:ins></w:p></w:tc></w:tr></w:tbl>"#,
        ins(ids, "A"),
        ins(ids + 1, "A"),
        ids + 2,
    )
}

/// A's own empty paragraph, inserted with a table beside a table.
fn separator(id: &str) -> String {
    format!(
        r#"<w:p w14:paraId="{id}" w14:textId="77777777"><w:pPr><w:rPr>{}</w:rPr></w:pPr></w:p>"#,
        ins(90, "A")
    )
}

fn delete_tracked(editor: &Editor, table: &str) {
    editor
        .run(
            &Caller::anonymous(),
            &DeleteBlock {
                target: ooxml_word_model::address::Address::from(table.to_owned()),
                policy: RevisionPolicy::Tracked(Tracking {
                    author: "A".to_owned(),
                    date: DATE.to_owned(),
                }),
            },
        )
        .unwrap();
}

/// The id of the body table whose first row is `row`.
fn table_id(editor: &Editor, row: &str) -> String {
    let docx = editor.store().snapshot().doc().docx().unwrap();
    let body = docx.body().unwrap();
    let id = body
        .ids
        .tables()
        .iter()
        .find(|t| t.rows.first().is_some_and(|(_, id)| id.contains(row)))
        .map(|t| t.id.clone())
        .unwrap();
    id
}

/// A's table between a table and A's separator: deleted by A, its row goes (A's own) with
/// B's text moved to the paragraph after it, the separator, which then holds B's text.
#[test]
fn a_separator_holding_text_moved_out_of_the_table_stays() {
    let editor = editor_with_body(&format!(
        "{}{}{}{}{}",
        paragraph("1A2B4101", "Before"),
        table("1A2B4110", "1A2B4111", 10, "B"),
        separator("1A2B4120"),
        table("1A2B4130", "1A2B4131", 20, "A"),
        paragraph("1A2B4140", "After"),
    ));
    let table = table_id(&editor, "1A2B4110");
    delete_tracked(&editor, &table);
    let body = body(&editor);
    assert!(!body.contains(r#"w14:paraId="1A2B4110""#), "the table went: {body}");
    assert!(body.contains("Theirs 1A2B4110"), "B's text is kept: {body}");
}

/// A's separator between a table and A's table, a table after that: once A's table goes,
/// the separator still keeps the two tables apart.
#[test]
fn a_separator_still_between_two_tables_stays() {
    let editor = editor_with_body(&format!(
        "{}{}{}{}{}{}",
        paragraph("1A2B4201", "Before"),
        table("1A2B4210", "1A2B4211", 10, "A"),
        separator("1A2B4220"),
        table("1A2B4230", "1A2B4231", 20, "B"),
        table("1A2B4240", "1A2B4241", 30, "A"),
        paragraph("1A2B4250", "After"),
    ));
    let table = table_id(&editor, "1A2B4230");
    delete_tracked(&editor, &table);
    let body = body(&editor);
    assert!(!body.contains(r#"w14:paraId="1A2B4230""#), "the table went: {body}");
    assert!(body.contains("1A2B4220"), "the separator stays: {body}");
}
