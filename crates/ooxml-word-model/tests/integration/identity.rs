//! Blocks of the same XML are still two blocks: the parser shares equal small subtrees, so
//! two equal paragraphs, cells or tables may be one node, and every reading here tells them
//! apart by their place, never by node identity. These tests run under ooxml-xml's
//! `share-all` (this crate's dev-dependency), so the two are one node on every run, on
//! documents read as their bytes are (no ids given at open).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::support::{raw_package, Parts, Unlimited};
use ooxml_base::DigestKey;
use ooxml_word_model::docx::block_facts::BlockFact;
use ooxml_word_model::docx::formatting::Formatting;
use ooxml_word_model::docx::keeps::row_keeps;
use ooxml_word_model::docx::Docx;
use ooxml_word_model::model::Block;
use ooxml_word_model::{Model, WordDocument, WordPackage};
use ooxml_xml::Element;
use std::sync::Arc;

/// The document as its bytes are: no block given an id.
fn unstamped(parts: &Parts) -> Docx {
    Docx::open(&WordPackage::edited(raw_package(parts)), Arc::new(Unlimited)).unwrap()
}

/// The layout model of the document as its bytes are.
fn projected(parts: &Parts) -> WordDocument {
    let docx = Arc::new(unstamped(parts));
    Model::new(Arc::new(Unlimited), DigestKey::new(1, 2))
        .project(&docx, None)
        .unwrap()
}

/// The body's child elements.
fn blocks(docx: &Docx) -> Vec<Arc<Element>> {
    let body = docx.body().unwrap();
    body.root()
        .find(Some(ooxml_word_model::ids::W), "body")
        .unwrap()
        .child_elements()
        .cloned()
        .collect()
}

/// Two paragraphs of the same XML, paraId included (a copy-paste leaves it so): the second's
/// paraId repeats, so it is not its own. A reading kept by the first (whose key is its
/// paraId) is not the second's, though the second is the very node.
#[test]
fn a_repeated_paragraph_does_not_take_the_first_one_s_key() {
    let same = r#"<w:p w14:paraId="1A2B3C4D"><w:r><w:t>Same</w:t></w:r></w:p>"#;
    let parts = Parts {
        body: format!("{same}{same}"),
        ..Parts::default()
    };
    let docx = unstamped(&parts);
    let kids = blocks(&docx);
    assert!(Arc::ptr_eq(&kids[0], &kids[1]), "one node (share-all)");
    let document = projected(&parts);
    let keys: Vec<_> = document
        .body
        .iter()
        .map(|b| match b {
            Block::Paragraph(p) => p.key,
            Block::Table(t) => t.key,
        })
        .collect();
    assert_eq!(keys.len(), 2);
    assert!(keys[0].is_some_and(|k| k.durable()), "{keys:?}");
    assert_ne!(keys[0], keys[1], "the second is not keyed as the first");
}

/// A cell whose last paragraph mark is deleted, then a plain one of two paragraphs: in the
/// final view the two are one cell. A row of two such pairs of the same XML (one node each)
/// reads the second pair's plain cell at its own place.
#[test]
fn of_two_equal_merged_cell_pairs_the_second_takes_its_own_cell() {
    let deleted = r#"<w:tc><w:p><w:pPr><w:rPr><w:del w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p></w:tc>"#;
    let plain = r#"<w:tc><w:p><w:r><w:t>y</w:t></w:r></w:p><w:p><w:r><w:t>z</w:t></w:r></w:p></w:tc>"#;
    let parts = Parts {
        body: format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1"/><w:gridCol w:w="1"/><w:gridCol w:w="1"/><w:gridCol w:w="1"/></w:tblGrid><w:tr>{deleted}{plain}{deleted}{plain}</w:tr></w:tbl>"#
        ),
        ..Parts::default()
    };
    let docx = unstamped(&parts);
    let row = blocks(&docx)[0]
        .find(Some(ooxml_word_model::ids::W), "tr")
        .unwrap()
        .clone();
    let cells: Vec<_> = row.child_elements().cloned().collect();
    assert!(Arc::ptr_eq(&cells[1], &cells[3]), "one node (share-all)");
    let document = projected(&parts);
    let Block::Table(table) = &document.body[0] else {
        panic!("a table")
    };
    let named = |n: usize| -> Vec<String> {
        table.rows[0][n]
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(p) => p.unkeyed.as_ref().map(ToString::to_string),
                Block::Table(_) => None,
            })
            .collect()
    };
    assert_eq!(table.rows[0].len(), 2);
    // the second cell's own paragraphs: its first joined to the deleted mark's, its second
    // read from the fourth cell
    assert_eq!(
        named(1),
        [
            "w:body/w:tbl[1]/w:tr[1]/w:tc[3]/w:p[1]",
            "w:body/w:tbl[1]/w:tr[1]/w:tc[4]/w:p[2]"
        ]
    );
}

/// A block fact that reads its block's place (what a fact reading its cell does).
struct Place;

impl BlockFact for Place {
    type Value = Vec<u32>;

    fn weight(value: &Vec<u32>) -> usize {
        value.len() * 4
    }
}

/// Two cells of the same XML (one node, their paragraphs too) in one table: a fact of the
/// second cell's paragraph is its own, not the one kept for the first.
#[test]
fn a_block_fact_of_an_equal_paragraph_in_another_cell_is_its_own() {
    let cell = r#"<w:tc><w:p><w:r><w:t>Same</w:t></w:r></w:p></w:tc>"#;
    let parts = Parts {
        body: format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr><w:tr>{cell}</w:tr><w:tr>{cell}</w:tr></w:tbl>"#
        ),
        ..Parts::default()
    };
    let docx = unstamped(&parts);
    let formatting = Formatting::read(&docx);
    let body = docx.body().unwrap();
    let placed: Vec<_> = body.ids.paragraphs().placed().skip(1).collect();
    assert_eq!(placed.len(), 2);
    assert!(Arc::ptr_eq(placed[0].1, placed[1].1), "one node (share-all)");
    for (_, element, place) in &placed {
        let got = body.block_fact::<Place>(&formatting, element, place, || place.to_vec());
        assert_eq!(got, place.to_vec());
    }
}

/// Two nested tables of the same XML, paraId included (one node), in the first and the
/// second row of a table: the first's paragraph reads its cell's first-row region, whose
/// style keeps it with the next; the second's paraId repeats, so its paragraph has no key and
/// no cell. Each table's rows' keeps are read for itself, not taken from the other's.
#[test]
fn equal_nested_tables_in_two_cells_each_have_their_own_row_keeps() {
    let nested = r#"<w:tbl><w:tblPr><w:tblStyle w:val="Kept"/><w:tblLook w:firstRow="1"/></w:tblPr><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:tc><w:p w14:paraId="1A000001"><w:r><w:t>Same</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let cell = format!("<w:tc>{nested}<w:p/></w:tc>");
    let parts = Parts {
        body: format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr>{cell}</w:tr><w:tr>{cell}</w:tr></w:tbl>"#
        ),
        styles: Some(
            r#"<w:style w:type="table" w:styleId="Kept"><w:tblStylePr w:type="firstRow"><w:pPr><w:keepNext/></w:pPr></w:tblStylePr></w:style>"#
                .to_owned(),
        ),
        ..Parts::default()
    };
    let docx = unstamped(&parts);
    let formatting = Formatting::read(&docx);
    let body = docx.body().unwrap();
    let tables: Vec<_> = body.ids.tables().placed().skip(1).map(|t| t.path.to_vec()).collect();
    assert_eq!(tables.len(), 2);
    let at = |path: &[u32]| ooxml_word_model::docx::at_path(body.root(), path).unwrap().clone();
    assert!(Arc::ptr_eq(&at(&tables[0]), &at(&tables[1])), "one node (share-all)");
    let keeps: Vec<bool> = tables
        .iter()
        .map(|path| row_keeps(&docx, &formatting, body, path).unwrap()[0].keeps)
        .collect();
    assert_eq!(keeps, [true, false]);
}
