//! Owns: `xlsx_derive` of a dataset (`from: "d:by_region"`, xlsx-agent 0.1.43's `xlsx_derive`
//! over `derive(None, DatasetTable)`): its rows as the engine measures them -- a derive's
//! values before rounding, each typed as a dataset's values are (a column's label first, ISO
//! text flagged `date_as_text`) -- by position; its values' sources the cells the dataset's
//! came from, merged; its formula caches counted with those read; the result kept as a
//! dataset that inherits the source's document, version and fate. No workbook is read:
//! text that reads as a number is a number stored as text, as a table's is, under the
//! settings of the workbook it came from; where those are not known, only text no locale
//! reads as another number ([`measured`]). Only ISO text is a date stored as text.
//!
//! Must not: read a workbook, or change the dataset derived from.

use super::super::dataset::{dataset_error, Named};
use super::super::query::listed;
use super::finish::Derived;
use super::finish::Order;
use super::join::Side;
use super::pass::{Numeral, Read, Rows, LOCALE_NUMBER};
use super::plan::Arguments;
use super::plan::{Columns, Plan};
use super::rows::{filtered, to_filter, Kept, RowsTable};
use super::{
    arguments, dataset, derive, derive_staged, formats, join_table, local_reading, result, unmade, Made, Reading,
};
use crate::args::XlsxDerive;
use crate::call::{Asked, BookCall};
use crate::dataset::DatasetTable;
use ooxml_sheets::address::Kind;
use ooxml_sheets::cells::{looks_like_number, reads_by_locale, text_number, ReadSettings};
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
/// measured (a derive's before rounding), with its issue, its row its position. Its text is a
/// number stored as text by the tables' rule under the dataset's own settings, whatever
/// workbook the call names; with none known, `locale_number_text` where the locale decides.
pub(super) fn measured(table: &DatasetTable<'_>, position: usize, offset: usize) -> Read {
    let value = table.measured(position, offset);
    let mut json = value.json();
    if let Some(issue) = value.issue {
        json.insert("issue".into(), Value::from(issue));
    }
    let mut number = Numeral::Pass;
    if let ("text", Value::String(text)) = (value.t, &value.v) {
        let default = ReadSettings::default();
        let settings = table.settings();
        let by_locale = settings.is_none() && reads_by_locale(text);
        let read = settings.unwrap_or(&default);
        let x = (!by_locale).then(|| text_number(text, read)).flatten();
        number = settings.map_or(Numeral::Unknown(x), |_| Numeral::Own(x));
        if by_locale {
            json.insert("issue".into(), Value::from(LOCALE_NUMBER));
        } else if looks_like_number(text, read) {
            json.insert("issue".into(), Value::from("number_as_text"));
        }
    }
    Read {
        json,
        row: u32::try_from(position).unwrap_or(u32::MAX),
        cleaned: false,
        unmatched: false,
        number,
    }
}

/// `xlsx_derive` of the dataset `from` names (see the module's notes); `call` the workbook
/// `doc` names, if any; `right` the dataset the join's `from` names, read already.
///
/// # Errors
/// No such dataset; an address naming part of one; a join with a table and no workbook; an
/// argument its columns or types refuse; a limit passed.
pub(crate) fn derive_dataset(
    args: &XlsxDerive,
    asked: Asked<'_>,
    access: &dyn DatasetAccess,
    (call, right): (Option<&BookCall<'_>>, Option<&Named>),
) -> Result<Done, ToolError> {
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
        text: table.settings().cloned(),
        date1904: table.date1904(),
        dataset: Some(table.derived()),
        settings: Cow::Owned(ReadSettings::default()),
        local: None,
    };
    let rows = DatasetRows { table: &table, asked };
    let mut also = Vec::new();
    let (derived, made) = if super::stages::wanted(args) {
        let left = Side::Dataset { table: &table, asked };
        let (derived, formats, markdown) = dataset_staged(
            args,
            (&left, &named, right),
            (&given, &order),
            reading,
            (call, &mut also),
        )?;
        let made = dataset(&derived, formats, markdown).map_err(|e| unmade(asked, e))?;
        (derived, Arc::new(made))
    } else if super::alone(args) {
        to_filter(table.rows(), table.columns().len()).map_err(|e| e.tool_error(asked))?;
        let kept = RowsTable::of_dataset(&table);
        let derived =
            filtered(&rows, &kept, (&given, &order), &reading, Kept::Where).map_err(|e| e.tool_error(asked))?;
        // a value's own cell is a dataset's, which names no Markdown (0.1)
        let made =
            dataset(&derived, Some(kept.formats), None).map_err(|e| ToolError::internal(e.0, "tools-sheets derive"))?;
        (derived, Arc::new(made))
    } else {
        let (plan, derived) = derive(&rows, (&given, &order), &reading, |_| {
            Ok(super::sources::Sourcing::Dataset(&table))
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
        also,
    };
    let name = access.define(definition, "id")?;
    Ok(result(asked, &name, &derived, &DatasetTable::new(&args.id, &made)))
}

/// A derive of a dataset's rows (`left`, `named`) staged: joined with the dataset `right`, or else
/// with the table the join's `from` names in `call`'s workbook, read under its settings; each
/// other source read added to `also`.
///
/// # Errors
/// A join with a table and no workbook; as [`join_table`]'s and [`derive_staged`]'s.
fn dataset_staged(
    args: &XlsxDerive,
    (left, named, right): (&Side<'_, '_>, &Named, Option<&Named>),
    (given, order): (&Arguments<'_>, &Order<'_>),
    reading: Reading<'_>,
    (call, also): (Option<&BookCall<'_>>, &mut Vec<DefinedFrom>),
) -> Result<Made, ToolError> {
    let asked = match left {
        Side::Dataset { asked, .. } => *asked,
        Side::Table { call, .. } => call.asked(),
    };
    if let Some(other) = right {
        also.push(DefinedFrom::Dataset(other.entry.address()));
        let table = other.table();
        let right = Side::Dataset { table: &table, asked };
        return derive_staged(args, (left, Some(&right)), (given, order), reading, None)
            .map_err(|e| e.tool_error(asked));
    }
    let Some(join) = &args.join else {
        return derive_staged(args, (left, None), (given, order), reading, None).map_err(|e| e.tool_error(asked));
    };
    let call = call.ok_or_else(|| no_doc(asked, named))?;
    also.push(DefinedFrom::Doc(call.doc.to_owned()));
    // a joined table is read in its workbook, under its settings
    let reading = Reading {
        settings: Cow::Borrowed(call.settings),
        local: local_reading(call.settings),
        ..reading
    };
    join_table(call, &join.from_)
        .and_then(|other| {
            let right = Side::Table { cells: &other, call };
            let mut made = derive_staged(args, (left, Some(&right)), (given, order), reading, Some(call))?;
            made.0.uncalculated.add(other.uncalculated());
            Ok(made)
        })
        .map_err(|e| e.tool_error(asked))
}

/// The refusal of a join with a table and no workbook: the way out, the call with `doc` the
/// dataset's own document (an example to replace when it has none).
fn no_doc(asked: Asked<'_>, named: &Named) -> ToolError {
    let mut arguments = asked.arguments.clone();
    let doc = named.entry.doc.clone();
    arguments.insert("doc".into(), Value::from(doc.as_deref().unwrap_or("d1")));
    ToolError::refusal(
        Refusal::InvalidArguments,
        "join's from is a table (t:): give doc, the workbook it is in",
        WayOut::call(TryCall {
            tool: asked.tool.to_owned(),
            arguments,
            fill: if doc.is_some() {
                Vec::new()
            } else {
                vec!["doc".to_owned()]
            },
        }),
    )
    .at("doc")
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
