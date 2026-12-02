use super::*;
use ooxml_opc::Package;
use std::sync::Arc;

#[test]
fn refuses_naming_the_tool_and_action_with_the_tools_served() {
    let bytes: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
    let package = Package::open(Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
    let deck = Deck::read(package).unwrap();
    let mut arguments = Map::new();
    arguments.insert("action".into(), Value::from("move"));
    let call = DeckCall {
        deck: &deck,
        doc: "d1",
        tool: "ppt_manage_slides",
        arguments: &arguments,
        baseline: &[],
        language: "en-US",
        limits: &ooxml_tools::Limits::default(),
    };
    let json = not_supported(&call).to_json();
    assert_eq!(json["code"], "refused");
    assert_eq!(json["details"]["not_supported"], "ppt_manage_slides move on a deck");
    assert_eq!(
        json["message"],
        "ppt_manage_slides move on a deck is not supported yet; valid_options lists what is supported"
    );
    assert_eq!(json["valid_options"], serde_json::json!(SERVED));
    let none = Map::new();
    let plain = DeckCall {
        tool: "describe",
        arguments: &none,
        ..call
    };
    assert_eq!(not_supported(&plain).not_supported_form(), Some("describe on a deck"));
}
