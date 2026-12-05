#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The edits on a small data model; byte-equality with 0.1 on whole decks is
//! ooxml-tools-slides' (smartart/tests.rs).

use super::{drawing_relationship, new_model_id, Diagram, DiagramError, Drawing};
use crate::diagram::diagram_nodes;
use ooxml_xml::{parse, Limits, Tree};
use std::collections::HashSet;

/// A list of two nodes, the first presented by the drawing shape `s1`, with a drawing named.
const MODEL: &str = r#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst><dgm:pt modelId="d" type="doc"><dgm:prSet/></dgm:pt><dgm:pt modelId="1"><dgm:prSet phldr="1"/><dgm:spPr/><dgm:t><a:bodyPr/><a:p><a:r><a:t>One</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="2"><dgm:prSet/><dgm:spPr/></dgm:pt><dgm:pt modelId="p1" type="pres"><dgm:prSet presAssocID="1"/></dgm:pt></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="c1" srcId="d" destId="1" srcOrd="0" parTransId="t1" sibTransId="t2"/><dgm:cxn modelId="c2" srcId="d" destId="2" srcOrd="1"/><dgm:cxn modelId="c3" type="presOf" srcId="1" destId="s1"/></dgm:cxnLst><dgm:extLst><a:ext uri="x"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="rId9"/></a:ext></dgm:extLst></dgm:dataModel>"#;
const DRAWING: &str = r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp modelId="s1"><dsp:txBody><a:bodyPr/><a:p><a:r><a:rPr b="1"/><a:t>One</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;

fn tree(xml: &str) -> Tree {
    parse(xml.as_bytes(), &Limits::default()).unwrap()
}

fn written(element: &ooxml_xml::Element) -> String {
    String::from_utf8(element.write()).unwrap()
}

#[test]
fn model_ids_are_pythons_uuid5_in_0_1s_namespace() {
    // python3: '{%s}' % str(uuid.uuid5(uuid.UUID('2f0c6a8e-...-7d41b8e2c905'), 'p:3:40:New:node:0')).upper()
    let id = new_model_id("p:3:40:New:node", &HashSet::new());
    assert_eq!(id, "{6CF51E7B-2210-5A2C-9D13-FD6D48B03D9F}");
    let taken = HashSet::from([id.clone()]);
    assert_ne!(new_model_id("p:3:40:New:node", &taken), id);
}

#[test]
fn set_text_patches_the_drawing_shape_that_presents_the_node() {
    let (model, drawing) = (tree(MODEL), tree(DRAWING));
    let diagram = Diagram {
        model: model.root(),
        drawing: Some(drawing.root()),
        language: "en-US",
    };
    let nodes = diagram_nodes(model.root()).unwrap();
    let edit = diagram.set_text(&nodes[0], "Two").unwrap().unwrap();
    let text = written(&edit.model);
    assert!(text.contains("<a:t>Two</a:t>") && !text.contains("phldr"), "{text}");
    let Drawing::Patched(drawing) = edit.drawing else {
        panic!("{:?}", edit.drawing)
    };
    assert!(written(&drawing).contains(r#"<a:r><a:rPr b="1"/><a:t>Two</a:t></a:r>"#));
    // the same text: nothing
    assert!(diagram.set_text(&nodes[0], "One").unwrap().is_none());
}

#[test]
fn a_node_without_a_shape_or_text_drops_the_drawing_and_gets_an_empty_body() {
    let (model, drawing) = (tree(MODEL), tree(DRAWING));
    let diagram = Diagram {
        model: model.root(),
        drawing: Some(drawing.root()),
        language: "fr-FR",
    };
    let nodes = diagram_nodes(model.root()).unwrap();
    let edit = diagram.set_text(&nodes[1], "Deux").unwrap().unwrap();
    assert_eq!(edit.drawing, Drawing::Dropped("rId9".into()));
    assert_eq!(drawing_relationship(&edit.model), None);
    let text = written(&edit.model);
    assert!(!text.contains("extLst"), "{text}");
    assert!(
        text.contains(r#"<dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="fr-FR"/><a:t>Deux</a:t></a:r>"#),
        "{text}"
    );
}

#[test]
fn add_and_remove_change_the_tree_and_drop_the_drawing() {
    let model = tree(MODEL);
    let diagram = Diagram {
        model: model.root(),
        drawing: None,
        language: "en-US",
    };
    let nodes = diagram_nodes(model.root()).unwrap();
    let added = diagram.add_node(Some(&nodes[0]), "Sub").unwrap();
    assert_eq!(added.drawing, Drawing::Dropped("rId9".into()));
    let after = diagram_nodes(&added.model).unwrap();
    assert_eq!(
        after.iter().map(|n| (n.level, n.text.as_str())).collect::<Vec<_>>(),
        [(0, "One"), (1, "Sub"), (0, "")]
    );
    let removed = diagram.remove_node(&nodes[0]).unwrap();
    let text = written(&removed.model);
    // the node, its connection and its presentation point go; the sibling moves up
    assert!(
        !text.contains(r#"modelId="1""#) && !text.contains("p1") && !text.contains("c1"),
        "{text}"
    );
    assert!(
        text.contains(r#"<dgm:cxn modelId="c2" srcId="d" destId="2" srcOrd="0"/>"#),
        "{text}"
    );
    let one = Diagram {
        model: &removed.model,
        drawing: None,
        language: "en-US",
    };
    let left = diagram_nodes(&removed.model).unwrap();
    assert_eq!(one.remove_node(&left[0]), Err(DiagramError::LastNode));
}
