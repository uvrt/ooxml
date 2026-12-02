//! Owns: the names a model writes for a workbook tool that the host's reading of names (its
//! tools' names, verbs and plurals) does not settle, or settles wrongly, each with the tool it
//! means ([`TOOL_HINTS`]: xlsx-agent 0.1.43's, in its order).
//!
//! Must not: hold a definition.

/// Names a model writes, each with the tool it means.
pub const TOOL_HINTS: [(&str, &str); 19] = [
    ("xlsx_list_sheets", "describe"),
    ("xlsx_list_tables", "describe"),
    ("xlsx_open", "open_document"),
    ("xlsx_find", "find_text"),
    ("xlsx_search", "find_text"),
    ("xlsx_filter", "xlsx_query"),
    ("xlsx_find_rows", "xlsx_query"),
    ("xlsx_lookup", "xlsx_query"),
    ("xlsx_aggregate", "xlsx_derive"),
    ("xlsx_pivot", "xlsx_derive"),
    ("xlsx_group_by", "xlsx_derive"),
    ("xlsx_summarize", "xlsx_derive"),
    ("xlsx_sum", "xlsx_derive"),
    ("xlsx_count", "xlsx_derive"),
    ("xlsx_stats", "xlsx_profile"),
    ("xlsx_column_stats", "xlsx_profile"),
    ("xlsx_diff", "xlsx_compare"),
    ("xlsx_validate", "xlsx_validate_data"),
    ("xlsx_check_data", "xlsx_validate_data"),
];
