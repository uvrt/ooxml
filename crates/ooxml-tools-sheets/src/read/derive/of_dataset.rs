//! Owns: `xlsx_derive` of a dataset (`from: "d:by_region"`, xlsx-agent 0.1.43's `xlsx_derive`
//! over `derive(None, DatasetTable)`): its rows as the engine measures them -- a derive's
//! values before rounding, each typed as a dataset's values are (a column's label first, ISO
//! text flagged `date_as_text`) -- by position; its values' sources the cells the dataset's
//! came from, merged; its formula caches counted with those read; the result kept as a
//! dataset that inherits the source's document, version and fate. No workbook is read: a
//! dataset's text is never a number stored as text, and only ISO text is a date stored as
//! text.
//!
//! Must not: read a workbook, or change the dataset derived from.

use super::super::dataset::{dataset_error, Named};
use super::super::query::listed;
use super::finish::Derived;
use super::pass::{Read, Rows};
use super::plan::{Columns, Plan};
use super::rows::{filtered, RowsTable};
use super::{arguments, dataset, derive, formats, result, unmade, Reading};
use crate::args::XlsxDerive;
use crate::call::Asked;
use crate::dataset::DatasetTable;
use ooxml_sheets::address::Kind;
use ooxml_sheets::cells::ReadSettings;
use ooxml_tools::datasets::{Dataset, DatasetAccess, DefinedFrom, Definition};
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use serde_json::Value;
use std::borrow::Cow;
use std::sync::Arc;

/// A dataset's rows, as a derive reads them.
struct DatasetRows<'t, 'd> {
    table: &'t DatasetTable<'d>,
    asked: Asked<'t>,
}

impl Columns for DatasetRows<'_, '_> {
    fn names(&self) -> &[String] {
        self.table.columns()
    }

    fn index(&self, name: &str) -> Result<usize, ToolError> {
        self.table
            .column_index(name)
            .map_err(|e| dataset_error(self.asked, self.table, e))
    }
}

impl Rows for DatasetRows<'_, '_> {
    fn count(&self) -> usize {
        self.table.rows()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Read, ToolError> {
        Ok(measured(self.table, position, offset))
    }
}

/// The value of `table` at row `position` (from 1) and column `offset` as a derive reads it:
/// measured (a derive's before rounding), with its issue, its row its position.
pub(super) fn measured(table: &DatasetTable<'_>, position: usize, offset: usize) -> Read {
    let value = table.measured(position, offset);
    let mut json = value.json();
    if let Some(issue) = value.issue {
        json.insert("issue".into(), Value::from(issue));
    }
    Read {
        json,
        row: u32::try_from(position).unwrap_or(u32::MAX),
        cleaned: false,
        unmatched: false,
    }
}

/// `xlsx_derive` of the dataset `from` names (see the module's notes).
///
/// # Errors
/// No such dataset; an address naming part of one; an argument its columns or types refuse;
/// a limit passed.
pub(crate) fn derive_dataset(
    args: &XlsxDerive,
    asked: Asked<'_>,
    access: &dyn DatasetAccess,
) -> Result<Done<Value>, ToolError> {
    let named = Named::of(access, &args.from_, "from")?;
    let table = named.table();
    let whole = format!("d:{}", table.id);
    if named.address.kind() != Kind::Dataset {
        let mut arguments = asked.arguments.clone();
        arguments.insert("from".into(), Value::from(whole.as_str()));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "from names a whole dataset (d:by_region), not a column or row of one",
            WayOut::call(TryCall {
                tool: asked.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            }),
        )
        .at("from"));
    }
    let where_ = listed(asked, "where");
    let (given, order) = arguments(args, &where_);
    let reading = Reading {
        date1904: table.date1904(),
        dataset: Some(table.derived()),
        settings: Cow::Owned(ReadSettings::default()),
        local: None,
    };
    let rows = DatasetRows { table: &table, asked };
    let (derived, made) = if super::alone(args) {
        let kept = RowsTable::of_dataset(&table).map_err(|e| e.tool_error(asked))?;
        let derived = filtered(&rows, &kept, (&given, &order), &reading).map_err(|e| e.tool_error(asked))?;
        // a value's own cell is a dataset's, which names no Markdown (0.1)
        let made =
            dataset(&derived, Some(kept.formats), None).map_err(|e| ToolError::internal(e.0, "tools-sheets derive"))?;
        (derived, Arc::new(made))
    } else {
        let (plan, derived) = derive(&rows, (&given, &order), &reading, |_| {
            super::sources::Sourcing::Dataset(&table)
        })
        .map_err(|e| e.tool_error(asked))?;
        let made = kept((&table, asked), &plan, &derived, &named.entry.dataset)?;
        (derived, made)
    };
    let definition = Definition {
        id: args.id.clone(),
        dataset: Arc::clone(&made),
        from: DefinedFrom::Dataset(whole),
        origin: None,
        also: Vec::new(),
    };
    let name = access.define(definition, "id")?;
    Ok(result(asked, &name, &derived, &DatasetTable::new(&args.id, &made)))
}

/// The result as the dataset kept: its formats the source dataset's of the columns its
/// values come straight from, its Markdown the source's of the values from one of its own;
/// `asked`: the call, for a refusal's way out.
fn kept(
    (table, asked): (&DatasetTable<'_>, Asked<'_>),
    plan: &Plan,
    derived: &Derived,
    source: &Arc<Dataset>,
) -> Result<Arc<Dataset>, ToolError> {
    let held = table.dataset.formats();
    let formats = formats(plan, derived, |offset| {
        held.and_then(|f| f.get(offset)).cloned().flatten()
    });
    dataset(derived, formats, super::fields::from_dataset(derived, source))
        .map(Arc::new)
        .map_err(|e| unmade(asked, e))
}
