#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

type Names = Vec<(String, Option<usize>)>;

/// What `item` names, its notes, and a refusal as the model reads it.
fn read(item: Value) -> Result<(Names, Vec<String>), Value> {
    let arguments = json!({"doc": "d1", "items": [item]});
    let map = arguments.as_object().unwrap();
    let of = ItemOf {
        tool: "ppt_set_shape",
        arguments: map,
        index: 0,
    };
    let given = &arguments["items"][0];
    let list: Option<Vec<String>> = given.get("targets").map(|t| {
        t.as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_owned())
            .collect()
    });
    let mut notes = Vec::new();
    named(
        of,
        given.get("target").and_then(Value::as_str),
        list.as_deref(),
        &mut notes,
    )
    .map(|names| (names.into_iter().map(|n| (n.address, n.place)).collect(), notes))
    .map_err(|e| e.to_json())
}

fn addresses(item: Value) -> (Vec<String>, usize) {
    let (names, notes) = read(item).unwrap();
    (names.into_iter().map(|(address, _)| address).collect(), notes.len())
}

#[test]
fn one_of_the_two_names_the_shapes() {
    assert_eq!(
        read(json!({"target": "256.3"})).unwrap().0,
        [("256.3".to_owned(), None)]
    );
    let both = [("256.3".to_owned(), Some(0)), ("256.9".to_owned(), Some(1))];
    // an empty one says nothing; one named twice is one
    for item in [
        json!({"targets": ["256.3", "256.9"]}),
        json!({"target": "", "targets": ["256.3", "256.9"]}),
        json!({"targets": ["256.3", "256.9", "256.3"]}),
    ] {
        assert_eq!(read(item).unwrap(), (both.to_vec(), Vec::new()));
    }
    assert_eq!(
        addresses(json!({"target": "256.3", "targets": []})),
        (vec!["256.3".into()], 0)
    );
    let (names, notes) = read(json!({"target": "256.9", "targets": ["256.3", "256.9"]})).unwrap();
    assert_eq!((names, notes.len()), (both.to_vec(), 1));
}

#[test]
fn neither_or_two_that_disagree_are_refused() {
    let refused = read(json!({"fill": "accent1"})).unwrap_err();
    assert_eq!(
        (&refused["code"], &refused["field"]),
        (&json!("invalid_arguments"), &json!("items[0].targets"))
    );
    let refused = read(json!({"targets": []})).unwrap_err();
    assert_eq!(
        (&refused["code"], &refused["field"]),
        (&json!("invalid_arguments"), &json!("items[0].targets"))
    );
    let refused = read(json!({"target": "256.2", "targets": ["256.3"], "fill": "accent1"})).unwrap_err();
    assert_eq!(refused["field"], json!("items[0].target"));
    assert_eq!(
        refused["try_call"]["arguments"]["items"],
        json!([{"targets": ["256.2", "256.3"], "fill": "accent1"}])
    );
}

#[test]
fn a_list_in_one_string_is_read_only_where_every_piece_is_an_address() {
    let two = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
    assert_eq!(addresses(json!({"target": "256.4,256.5"})), (two("256.4", "256.5"), 1));
    assert_eq!(
        addresses(json!({"target": "256.4, L2.5/p1"})),
        (two("256.4", "L2.5/p1"), 1)
    );
    assert_eq!(
        addresses(json!({"targets": ["256.4, 256.5"]})),
        (two("256.4", "256.5"), 1)
    );
    // a cell's address holds a comma; a piece that is no shape leaves the string as it is
    for one in ["256.3/cell1,2", "256.4,five", "256.4,", "256,257"] {
        assert_eq!(addresses(json!({"target": one})), (vec![one.to_owned()], 0));
    }
}

#[test]
fn a_refusal_points_at_the_target_at_fault() {
    let error = |field: &str| {
        ToolError::refusal(Refusal::NotFound, "no shape", WayOut::one(Value::from("256.2"))).at(field.to_owned())
    };
    let third = Named {
        address: "256.77".into(),
        place: Some(2),
    };
    assert_eq!(
        third.at(error("items[0].target"), "items[0]").field(),
        Some("items[0].targets[2]")
    );
    // (another field of the item is no target's)
    assert_eq!(
        third.at(error("items[0].fill"), "items[0]").field(),
        Some("items[0].fill")
    );
    let listed = Named {
        address: "256.4,256.five x".into(),
        place: None,
    };
    let said = listed.at(error("items[0].target"), "items[0]");
    assert_eq!(said.field(), Some("items[0].target"));
    assert!(
        said.message().contains("several shapes are a list in targets"),
        "{}",
        said.message()
    );
    let mut item = json!({"targets": ["256.3", "256.4", "256.77"]});
    third.put(item.as_object_mut().unwrap(), "256.7");
    assert_eq!(item["targets"], json!(["256.3", "256.4", "256.7"]));
}
