use super::*;
use std::sync::Arc;

#[test]
fn refuses_naming_the_tool_and_action_with_the_tools_served() {
    let bytes: &[u8] = include_bytes!("../../../ooxml-sheets/src/write/golden/chart_column.xlsx");
    let book = Arc::new(Workbook::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap());
    let mut arguments = Map::new();
    arguments.insert("action".into(), Value::from("rename"));
    let regions = ooxml_sheets::source::Regions::of(&book).unwrap();
    let sources = ooxml_sheets::source::SourceCache::default();
    let settings = ooxml_sheets::cells::ReadSettings::default();
    let call = BookCall {
        book: &book,
        regions: &regions,
        sources: &sources,
        settings: &settings,
        limits: &ooxml_tools::Limits::DEFAULT,
        noted: &crate::Noted::default(),
        doc: "d1",
        version: 0,
        name: "book.xlsx",
        policies: &[],
        tool: "xlsx_manage_sheets",
        arguments: &arguments,
        datasets: None,
        others: &[],
        editor: None,
        opened: None,
    };
    let json = not_supported(&call).to_json();
    assert_eq!(json["code"], "refused");
    assert_eq!(
        json["details"]["not_supported"],
        "xlsx_manage_sheets rename on a workbook"
    );
    assert_eq!(
        json["message"],
        "xlsx_manage_sheets rename on a workbook is not supported yet; valid_options lists what is supported"
    );
    assert_eq!(json["valid_options"], serde_json::json!(SERVED));
    let none = Map::new();
    let plain = BookCall {
        tool: "xlsx_read",
        arguments: &none,
        datasets: None,
        others: &[],
        editor: None,
        opened: None,
        ..call
    };
    assert_eq!(
        not_supported(&plain).not_supported_form(),
        Some("xlsx_read on a workbook")
    );
}
