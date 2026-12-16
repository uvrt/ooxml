//! The Excel tools' arguments, one module each, their descriptions as Markdown beside them:
//! xlsx-agent 0.1.43's definitions, byte-equal (`tests/golden`).

mod cells_in;
mod compare;
mod derive;
mod format;
mod manage_sheets;
mod profile;
mod query;
mod read;
mod record_values;
mod rows_columns;
mod seed;
mod set_cells;
mod table_rows;
mod trace;
mod validate_data;
mod write_table;

pub use cells_in::{CellItem, CellsIn};
pub use compare::XlsxCompare;
pub use derive::{
    DeriveBins, DeriveCoerce, DeriveFill, DeriveFillCoerce, DeriveFn, DeriveJoin, DeriveMeasures, DeriveOp, DeriveSort,
    DeriveSplit, DeriveWhere, XlsxDerive,
};
pub use format::{
    FilterOp, FormatAutofilter, FormatBorder, FormatFilter, FormatHorizontal, FormatVertical, XlsxFormat,
};
pub use manage_sheets::{ManageSheetsAction, ManageSheetsAllow, XlsxManageSheets};
pub use profile::XlsxProfile;
pub use query::{QueryOp, QuerySort, QueryWhere, XlsxQuery};
pub use read::XlsxRead;
pub use record_values::{RecordValuesType, RecordValuesValues, XlsxRecordValues};
pub use rows_columns::{RowsColumnsAction, XlsxRowsColumns};
pub use set_cells::{SetCellsCells, SetCellsComment, SetCellsExpect, XlsxSetCells};
pub use table_rows::{CellIn, Field, Member, TableRows};
pub use trace::XlsxTrace;
pub use validate_data::{
    ValidateDataCase, ValidateDataColumns, ValidateDataSchema, ValidateDataTables, ValidateDataType, XlsxValidateData,
};
pub use write_table::{WriteTableRows, XlsxWriteTable};
