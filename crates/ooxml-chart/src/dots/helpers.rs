//! Owns: the columns a lying dot chart's unseen parts draw from, beside the chart's table in
//! its workbook ([`helper_columns`], from [`helper_start`]): each dot's place and, for a range
//! line, where it starts and how far it runs -- formulas with their values, so that a value
//! changed in the application moves its dot and its line.
//!
//! Must not: write the workbook (the caller does), or touch the chart ([`super::written`]).

use super::cells::Cells;
use super::{numbers, places, plot_area, spans, LINE_FROM, LINE_LENGTH, PLACE};
use crate::data::Source;
use crate::edit::create::parts::letters;
use ooxml_xml::view::{child, children, elements, local, text};
use ooxml_xml::Element;

/// A cell of a helper column.
#[derive(Debug, Clone, PartialEq)]
pub struct HelperCell {
    /// Its row, from 1.
    pub row: u32,
    /// Its formula, without `=`.
    pub formula: String,
    /// Its value.
    pub value: f64,
}

/// A column beside the chart's table, which its unseen parts draw from.
#[derive(Debug, Clone, PartialEq)]
pub struct HelperColumn {
    /// The column, from 1.
    pub column: u32,
    /// The row of its header, and the header.
    pub header: (u32, &'static str),
    /// Its cells.
    pub cells: Vec<HelperCell>,
}

/// What a view's data is: its categories' cells, its series' values and their cells.
struct Table {
    names: Cells,
    count: usize,
    values: Vec<Vec<Option<f64>>>,
    /// (A series in no cells has none: the chart then has no workbook to keep.)
    cells: Vec<Cells>,
    ranged: bool,
}

fn table(view: &Element) -> Option<Table> {
    let plot = child(plot_area(view)?, "lineChart")?;
    let first = child(plot, "ser")?;
    Some(Table {
        names: super::cells_of(first, "cat")?,
        count: Source::of(child(first, "cat")).count().ok()?,
        values: children(plot, "ser").map(|s| numbers(s, "val")).collect(),
        cells: children(plot, "ser")
            .filter_map(|s| super::cells_of(s, "val"))
            .collect(),
        ranged: child(plot, "hiLowLines").is_some(),
    })
}

/// The first helper column of the chart `view`: `now` where the chart's own data leaves it
/// free, else the one after an empty column beside the data.
#[must_use]
pub fn helper_start(view: &Element, now: Option<u32>) -> Option<u32> {
    fn furthest(element: &Element) -> u32 {
        let own = Some(element)
            .filter(|e| local(e) == "f")
            .and_then(|e| Cells::parse(&text(e)));
        let below = elements(element).map(furthest).max().unwrap_or(0);
        own.map_or(0, |c| c.column).max(below)
    }
    let least = furthest(child(plot_area(view)?, "lineChart")?) + 2;
    Some(now.filter(|n| *n >= least).unwrap_or(least))
}

/// The helper columns of the chart `view` from column `start`; `None` where its categories
/// are in no cells of one column.
#[must_use]
pub fn helper_columns(view: &Element, start: u32) -> Option<Vec<HelperColumn>> {
    let table = table(view)?;
    let rows = || table.names.first..=table.names.last;
    let names = table.names.area();
    let first = names.split(':').next().unwrap_or_default().to_owned();
    let column = |at: u32, header, values: Vec<f64>, formula: &dyn Fn(u32) -> String| HelperColumn {
        column: start + at,
        header: (table.names.first.saturating_sub(1), header),
        cells: rows()
            .zip(values)
            .map(|(row, value)| HelperCell {
                row,
                formula: formula(row),
                value,
            })
            .collect(),
    };
    let mut out = vec![column(0, PLACE, places(table.count), &|_| {
        format!("(ROW()-ROW({first})+0.5)/ROWS({names})")
    })];
    if table.ranged {
        let (from, length) = spans(&table.values, table.count);
        let all = listed(&table.cells, None);
        out.push(column(1, LINE_FROM, from, &|row| {
            let own = listed(&table.cells, Some(row));
            format!("IF(COUNT({own})=0,MIN({all}),MIN({own}))")
        }));
        out.push(column(2, LINE_LENGTH, length, &|row| {
            let own = listed(&table.cells, Some(row));
            format!("MAX({own})-MIN({own})")
        }));
    }
    Some(out)
}

/// The series' cells in one row (or all of them), side by side as one range, else listed.
fn listed(held: &[Cells], row: Option<u32>) -> String {
    let one = |cells: &Cells| match row {
        Some(row) => format!("{}{row}", letters(cells.column)),
        None => cells.area(),
    };
    let adjoin = held.windows(2).all(|w| matches!(w, [a, b] if b.column == a.column + 1));
    let (Some(first), Some(last)) = (held.first(), held.last()) else {
        return String::new();
    };
    match row {
        _ if !adjoin || held.len() == 1 => held.iter().map(one).collect::<Vec<_>>().join(","),
        Some(_) => format!("{}:{}", one(first), one(last)),
        None => format!(
            "${}${}:${}${}",
            letters(first.column),
            first.first,
            letters(last.column),
            last.last
        ),
    }
}
