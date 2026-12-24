//! Owns: `xlsx_read`'s definition (xlsx-agent 0.1.43's, its paging said: round 61).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `xlsx_read`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Default)]
#[tool(
    name = "xlsx_read",
    description = include_str!("read.md"),
    aliases_first("key_column")
)]
pub struct XlsxRead {
    /// A cell or range (Stock!A1:H40, Stock!A:C, 'Q3 sales'!$K$83), table or region (t:Products: its data rows), column (t:Products[Price]), row (t:Products/#5, t:Products/SKU-0042) or value; * is every row (t:Products/*/Price); or a dataset (d:by_region), as tables. A cell or range inside one table's data rows reads those whole table rows.
    #[arg(datasets, alias = "row")]
    pub target: String,
    /// Document id; not needed for a dataset (d:).
    pub doc: Option<String>,
    /// Add format, the number format code.
    pub formats: Option<bool>,
    /// Add f, the formula text.
    pub formulas: Option<bool>,
    /// Add comment (author, text).
    pub comments: Option<bool>,
    /// Add link (url or location).
    pub hyperlinks: Option<bool>,
    /// List the merged areas over the rows.
    pub merges: Option<bool>,
    /// List data validations over the target (type, cells, list source).
    pub validations: Option<bool>,
    /// Text as Markdown (**bold**, lists). Default false.
    pub markdown: Option<bool>,
    /// d: only: add each value's source cells (8, more counted); for one value, all, paged.
    pub sources: Option<bool>,
    /// Column holding target's key (Code for t:Parts/BX-17) if several key_candidates; not one to read.
    #[arg(alias = "key_column")]
    pub key: Option<String>,
    /// Only these columns of a t: or d: target (or of the table rows a cell is in), in order.
    pub columns: Option<Vec<String>>,
    /// A cell or range inside a table: read just those cells, as stored, not its table rows. Default false.
    pub cells_only: Option<bool>,
    /// Rows per page. Default {rows_per_page}, at most 500.
    #[arg(minimum = 1, maximum = 500)]
    pub limit: Option<i64>,
    /// Characters per page. Leave it out for the largest page.
    #[arg(minimum = 1000)]
    pub max_chars: Option<i64>,
    /// Characters per text. Default 2000.
    #[arg(minimum = 1, alias = "max_text_chars", alias = "text_length")]
    pub text_chars: Option<i64>,
    /// next_cursor of the previous page, with the same target.
    pub cursor: Option<String>,
}
