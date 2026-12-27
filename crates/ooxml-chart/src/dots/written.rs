//! Owns: the plain dot chart of a [`super::view`] written as the lying one it stands for
//! ([`written`], the parts nobody sees kept as the chart had them; [`fresh`], a new chart's),
//! and the columns those parts draw from, beside the chart's table in its workbook
//! ([`helper_columns`]): formulas with their values, so that a value changed in the
//! application moves its dot and its line.
//!
//! Must not: write the workbook.

use super::cells::Cells;
use super::view::{crossing, renamed, renumbered, turned};
use super::{numbers, parts, places, plot_area, spans, val, LINE_FROM, LINE_LENGTH, PLACE};
use crate::data::Source;
use crate::edit::create::parts::{letters, no_labels, no_line, none_sp, num_ref, sp, str_ref, unique_id};
use crate::edit::make::Make;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, children, elements, local, text};
use ooxml_xml::Element;

/// The first index the unseen series are given: past any series of dots.
const UNSEEN: usize = 100;

/// A cell of a helper column.
#[derive(Debug, Clone, PartialEq)]
pub struct HelperCell {
    /// Its row, from 1.
    pub row: u32,
    /// Its formula, without `=`; `None` where the chart's values are in no cell.
    pub formula: Option<String>,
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
    cells: Vec<Option<Cells>>,
    ranged: bool,
}

fn table(view: &Element) -> Option<Table> {
    let plot = child(plot_area(view)?, "lineChart")?;
    let first = child(plot, "ser")?;
    Some(Table {
        names: super::cells_of(first, "cat")?,
        count: Source::of(child(first, "cat")).count().ok()?,
        values: children(plot, "ser").map(|s| numbers(s, "val")).collect(),
        cells: children(plot, "ser").map(|s| super::cells_of(s, "val")).collect(),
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
    let column = |at: u32, header, values: Vec<f64>, formula: &dyn Fn(u32) -> Option<String>| HelperColumn {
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
        Some(format!("(ROW()-ROW({first})+0.5)/ROWS({names})"))
    })];
    if table.ranged {
        let (from, length) = spans(&table.values, table.count);
        // (a series in no cells is in no formula: the values then stand as they are)
        let held: Option<Vec<&Cells>> = table.cells.iter().map(Option::as_ref).collect();
        let row_of = |row: u32| held.as_ref().map(|held| listed(held, Some(row)));
        let all = held.as_ref().map(|held| listed(held, None)).unwrap_or_default();
        out.push(column(1, LINE_FROM, from, &|row| {
            row_of(row).map(|own| format!("IF(COUNT({own})=0,MIN({all}),MIN({own}))"))
        }));
        out.push(column(2, LINE_LENGTH, length, &|row| {
            row_of(row).map(|own| format!("MAX({own})-MIN({own})"))
        }));
    }
    Some(out)
}

/// The series' cells in one row (or all of them), side by side as one range, else listed.
fn listed(held: &[&Cells], row: Option<u32>) -> String {
    let one = |cells: &Cells| match row {
        Some(row) => format!("{}{row}", letters(cells.column)),
        None => cells.area(),
    };
    let adjoin = held.windows(2).all(|w| matches!(w, [a, b] if b.column == a.column + 1));
    let (Some(first), Some(last)) = (held.first(), held.last()) else {
        return String::new();
    };
    match row {
        _ if !adjoin || held.len() == 1 => held.iter().map(|c| one(c)).collect::<Vec<_>>().join(","),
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

/// The parts nobody sees.
struct Unseen {
    /// The bar plot with the series that carries the categories.
    bars: Owned,
    /// The scatter plot without its series.
    scatter: Owned,
    line: Owned,
    /// The bars' value axis and that of the dots' places.
    axes: [Element; 2],
    /// Where the two axes seen cross, for categories that run as `orientation` says.
    crosses: Option<(String, [String; 2])>,
}

/// The view `view` of the lying dot chart `before`, as edited, written as one: the helper
/// columns from `start`. `None` where `before` is none, or `view` no longer has its data in
/// one column a series.
#[must_use]
pub fn written(view: &Element, before: &Element, start: u32) -> Option<Element> {
    let own = parts(before)?.ok()?;
    let make = Make::of(before);
    let mut scatter = Owned::open(own.scatter);
    for at in scatter.places("ser").into_iter().rev() {
        scatter.remove(at);
    }
    let [names, bars_own, values, places] = own.axes;
    let crosses = |axis: &Element| val(axis, "crosses").map(str::to_owned);
    let line = own.line.map_or_else(|| new_line(&make, ""), Owned::open);
    build(
        view,
        &make,
        start,
        Unseen {
            bars: Owned::open(own.bars),
            scatter,
            line,
            axes: [bars_own.clone(), places.clone()],
            crosses: orientation(names).zip(crosses(names).zip(crosses(values)).map(|(a, b)| [a, b])),
        },
    )
}

fn orientation(axis: &Element) -> Option<String> {
    child(axis, "scaling")
        .and_then(|s| val(s, "orientation"))
        .map(str::to_owned)
}

/// The new chart `view` written as a lying one, its unseen parts made; `tail` ends its
/// series' unique ids.
pub(crate) fn fresh(view: &Element, make: &Make, tail: &str) -> Option<Element> {
    let start = helper_start(view, None)?;
    let set = |name: &str, value: &str| make.c(name).with_attr("val", value);
    let taken = |name| child(plot_area(view)?, name).and_then(|a| val(a, "axId")?.parse::<u64>().ok());
    let free = taken("catAx")?.max(taken("valAx")?) + 1;
    let axis = |id: u64, side: &str, limits: bool, crosses: &str, between: &str| {
        let mut scaling = make.c("scaling").with(set("orientation", "minMax"));
        if limits {
            scaling.push(set("max", "1"));
            scaling.push(set("min", "0"));
        }
        make.c("valAx")
            .with(set("axId", &id.to_string()))
            .with(scaling)
            .with(set("delete", "0"))
            .with(set("axPos", side))
            .with(
                make.c("numFmt")
                    .with_attr("formatCode", "General")
                    .with_attr("sourceLinked", "0"),
            )
            .with(set("majorTickMark", "none"))
            .with(set("minorTickMark", "none"))
            .with(set("tickLblPos", "none"))
            .with(none_sp(make))
            .with(set("crossAx", "0"))
            .with(set("crosses", crosses))
            .with(set("crossBetween", between))
            .close()
    };
    let carrier = make
        .c("ser")
        .with(set("idx", "0"))
        .with(set("order", "0"))
        .with(none_sp(make))
        .with(set("invertIfNegative", "0"))
        .with(unique_id(make, UNSEEN, tail));
    let bars = make
        .c("barChart")
        .with(set("barDir", "bar"))
        .with(set("grouping", "clustered"))
        .with(set("varyColors", "0"))
        .with(carrier)
        .with(no_labels(make, false))
        .with(set("gapWidth", "100"))
        .with(set("axId", "0"))
        .with(set("axId", "0"));
    let scatter = make
        .c("scatterChart")
        .with(set("scatterStyle", "lineMarker"))
        .with(set("varyColors", "0"))
        .with(set("axId", "0"))
        .with(set("axId", "0"));
    build(
        view,
        make,
        start,
        Unseen {
            bars,
            scatter,
            line: new_line(make, tail),
            axes: [
                axis(free, "t", false, "autoZero", "between"),
                axis(free + 1, "r", true, "max", "midCat"),
            ],
            crosses: None,
        },
    )
}

/// The range line's series, without its data.
fn new_line(make: &Make, tail: &str) -> Owned {
    let set = |name: &str, value: &str| make.c(name).with_attr("val", value);
    let mut out = make
        .c("ser")
        .with(set("idx", "0"))
        .with(set("order", "1"))
        .with(sp(make, vec![no_line(make)]))
        .with(make.c("marker").with(set("symbol", "none")))
        .with(set("smooth", "0"));
    if !tail.is_empty() {
        out.push(unique_id(make, UNSEEN + 1, tail));
    }
    out
}

/// The unseen parts' data: the places, and the range line's.
struct Beside {
    names: Element,
    places: (Cells, Vec<f64>),
    line: Option<[(Cells, Vec<f64>); 2]>,
}

/// `numRef` of `cells` holding `values`.
fn held(make: &Make, (cells, values): &(Cells, Vec<f64>)) -> Owned {
    let values: Vec<Option<f64>> = values.iter().copied().map(Some).collect();
    num_ref(make, &cells.formula(), &values, "General")
}

/// `ser` given its name from the header over `cells`, its index and its order.
fn titled(ser: &mut Owned, make: &Make, (cells, header): (&Cells, &str), (idx, order): (usize, usize)) {
    for (name, value) in [("idx", idx.to_string()), ("order", order.to_string())] {
        ser.child_or_insert(name, Some(schema::SER), || make.c(name))
            .set_attr("val", &value);
    }
    put(
        ser,
        make.c("tx").with(str_ref(make, &cells.header(), &[header.to_owned()])),
    );
}

/// `child` put in the place of `owner`'s one of its name.
fn put(owner: &mut Owned, child: Owned) {
    let name = child.local().to_owned();
    match owner.place(&name) {
        Some(at) => {
            owner.remove(at);
            owner.insert(at, child);
        }
        None => {
            owner.insert_ordered(Some(schema::SER), child);
        }
    }
}

fn build(view: &Element, make: &Make, start: u32, mut unseen: Unseen) -> Option<Element> {
    let table = table(view)?;
    let plot = child(plot_area(view)?, "lineChart")?;
    let (from, length) = spans(&table.values, table.count);
    let beside = Beside {
        names: child(child(plot, "ser")?, "cat")?.clone(),
        places: (table.names.at(start), places(table.count)),
        line: table
            .ranged
            .then(|| [(table.names.at(start + 1), from), (table.names.at(start + 2), length)]),
    };
    let helpers = 1 + usize::from(table.ranged);
    let mut out = Owned::open(view);
    let chart = out.child("chart")?;
    if let Some(legend) = chart.child("legend") {
        renumbered(legend, |at| Some(at + helpers));
        for at in (0..helpers).rev() {
            let gone = make.c("legendEntry").with(set(make, "idx", &at.to_string()));
            let place = legend.place("legendPos").map_or(0, |p| p + 1);
            legend.insert(place, gone.with(set(make, "delete", "1")));
        }
    }
    let area = chart.child("plotArea")?;
    let (names, values) = (child(plot_area(view)?, "catAx")?, child(plot_area(view)?, "valAx")?);
    let [bars_own, places] = unseen.axes.clone();
    bar_plot(&mut unseen, make, &beside, unused(plot), [names, &bars_own]);
    scatter_plot(&mut unseen, make, &beside, plot, [values, &places]);
    let mut shown = Owned::like(area.name(), "plotArea");
    for element in elements(plot_area(view)?) {
        match local(element) {
            "lineChart" => {
                shown.push(unseen.bars.clone());
                shown.push(unseen.scatter.clone());
            }
            "catAx" | "valAx" => axes(&mut shown, element, (names, values), &unseen, make),
            _ => shown.push(Owned::open(element)),
        }
    }
    *area = shown;
    Some(out.close())
}

fn set(make: &Make, name: &str, value: &str) -> Owned {
    make.c(name).with_attr("val", value)
}

/// An index for the first unseen series that no series of `plot` has.
fn unused(plot: &Element) -> usize {
    let taken = children(plot, "ser").filter_map(|s| val(s, "idx")?.parse::<usize>().ok());
    taken.max().unwrap_or(0).saturating_add(1).max(UNSEEN)
}

/// The axis ids of a plot.
fn on_axes(plot: &mut Owned, axes: [&Element; 2]) {
    for (at, axis) in plot.places("axId").into_iter().zip(axes) {
        if let Some(own) = plot.at(at) {
            own.set_attr("val", val(axis, "axId").unwrap_or_default());
        }
    }
}

/// The bar plot: the carrier's name, categories and places.
fn bar_plot(unseen: &mut Unseen, make: &Make, beside: &Beside, idx: usize, axes: [&Element; 2]) {
    on_axes(&mut unseen.bars, axes);
    let Some(carrier) = unseen.bars.child("ser") else {
        return;
    };
    titled(carrier, make, (&beside.places.0, PLACE), (idx, 0));
    put(carrier, Owned::open(&beside.names));
    put(carrier, make.c("val").with(held(make, &beside.places)));
}

/// The scatter plot: the range line's series, then each series of dots.
fn scatter_plot(unseen: &mut Unseen, make: &Make, beside: &Beside, plot: &Element, axes: [&Element; 2]) {
    on_axes(&mut unseen.scatter, axes);
    let scatter = &mut unseen.scatter;
    if let Some(at) = scatter.place("dLbls") {
        scatter.remove(at);
    }
    let at = scatter.place("varyColors").map_or(1, |p| p + 1);
    let mut made = Vec::new();
    if let Some([from, length]) = &beside.line {
        let line = &mut unseen.line;
        titled(line, make, (&from.0, LINE_FROM), (unused(plot) + 1, 1));
        let mut bars = make
            .c("errBars")
            .with(set(make, "errDir", "x"))
            .with(set(make, "errBarType", "plus"))
            .with(set(make, "errValType", "cust"))
            .with(set(make, "noEndCap", "1"))
            .with(make.c("plus").with(held(make, length)));
        if let Some(shape) = child(plot, "hiLowLines").and_then(|l| child(l, "spPr")) {
            bars.push(Owned::open(shape));
        }
        put(line, bars);
        put(line, make.c("xVal").with(held(make, from)));
        put(line, make.c("yVal").with(held(make, &beside.places)));
        made.push(line.clone());
    }
    let first = made.len() + 1;
    for (order, ser) in children(plot, "ser").enumerate() {
        made.push(dots(ser, make, beside, first + order));
    }
    if let Some(labels) = child(plot, "dLbls") {
        let mut labels = Owned::open(labels);
        turned(&mut labels, None, make);
        made.push(labels);
    }
    for (offset, element) in made.into_iter().enumerate() {
        scatter.insert(at + offset, element);
    }
}

/// The line plot's series `ser` as a scatter's.
fn dots(ser: &Element, make: &Make, beside: &Beside, order: usize) -> Owned {
    let mut out = Owned::open(ser);
    out.child_or_insert("order", Some(schema::SER), || make.c("order"))
        .set_attr("val", &order.to_string());
    if let Some(at) = out.place("cat") {
        out.remove(at);
    }
    if let Some(bars) = out.child("errBars") {
        bars.insert(0, set(make, "errDir", "x"));
    }
    let cache = Source::of(child(ser, "val")).cache();
    let code = cache.and_then(|c| child(c, "formatCode")).map(text);
    if let Some(labels) = out.child("dLbls") {
        turned(labels, Some(code.as_deref().unwrap_or("General")), make);
    }
    renamed(&mut out, "val", "xVal");
    put(&mut out, make.c("yVal").with(held(make, &beside.places)));
    out
}

/// The axis `axis` of the view, and after it the unseen one of its plot.
fn axes(shown: &mut Owned, axis: &Element, (names, values): (&Element, &Element), unseen: &Unseen, make: &Make) {
    let [bars_own, places] = &unseen.axes;
    let runs = orientation(names);
    let kept = unseen.crosses.as_ref().filter(|(was, _)| Some(was) == runs.as_ref());
    let far = runs.as_deref() == Some("maxMin");
    let crosses = |at: usize, new: &'static str| {
        kept.and_then(|(_, own)| own.get(at))
            .map_or(new, String::as_str)
            .to_owned()
    };
    if local(axis) == "catAx" {
        // at the left whatever the values: the bars' own scale is not the one seen
        shown.push(crossing(axis, bars_own, &crosses(0, "min"), make));
        let own = val(bars_own, "crosses").unwrap_or("autoZero");
        shown.push(crossing(bars_own, names, own, make));
        return;
    }
    let mut own = crossing(axis, places, &crosses(1, if far { "max" } else { "autoZero" }), make);
    own.child_or_insert("crossBetween", Some(schema::VAL_AX), || make.c("crossBetween"))
        .set_attr("val", "midCat");
    shown.push(own);
    let mut side = crossing(places, values, val(places, "crosses").unwrap_or("max"), make);
    if let Some(scaling) = side.child("scaling") {
        let runs = runs.as_deref().unwrap_or("minMax");
        scaling
            .child_or_insert("orientation", Some(schema::SCALING), || make.c("orientation"))
            .set_attr("val", runs);
    }
    shown.push(side);
}
