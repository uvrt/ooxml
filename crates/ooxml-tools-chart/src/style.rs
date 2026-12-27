//! Owns: `edit_chart`'s style actions (docx-agent's `_style_chart` through ooxml-edit's
//! `apply_style_action`, `charts/actions.py`): `set_axis_scale` (the axis a scale given
//! without one is for, `scale_axis`; its keys as keywords, `scale_arguments`),
//! `set_gridlines`, `format_series`, `format_point`, `set_series_type`, `set_text_style` and
//! `set_point_labels` (Value From Cells: the labels written into the workbook too,
//! `block`) -- their arguments checked in ooxml-edit's order and the chart part
//! changed (`ooxml_chart::edit`), one [`GraphicEdit`] the host applies.
//!
//! New text is in the language the host's writer gives (Word's: the document's default
//! language, else the call's locale's).
//!
//! Must not: resolve a series or category by name but through `names`, or write but
//! through the host.

use crate::block::{all_sources, Block};
use crate::keeper::{not_supported, refused, Keeper};
use crate::names::{category_names, choices, position, series_names, several, Stop};
use crate::scale::{painted, Colour};
use crate::{ChartAction, ChartAxis, ChartType, EditChart, Gridlines, ScaleArg, ScaleKey, StyleArg};
use crate::{ChartWords, Warnings};
use ooxml_chart::data::{axis_names, series_shows, ChartData, Point, Shows};
use ooxml_chart::edit::{
    chart_colour, text_size, ChartTree, DataError, PointLabels, ScaleChange, SeriesFormat, TextHost, TextLook, TextStop,
};
use ooxml_chart::edit::{GraphicEdit, GraphicError, GraphicParts, PartWrite, RecordChange};
use ooxml_tools::{ArgEnum, PyNumber, Refusal, ToolError, TryCall, WayOut};
use ooxml_xml::view::{child, children};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::sync::Arc;

/// `format_series`' and `format_point`'s style keys (`_SERIES_STYLE`), and
/// `set_text_style`'s (`_TEXT_STYLE`).
const SERIES_STYLE: &str = "fill, line, line_width, dash, marker, marker_size, marker_fill";
const TEXT_STYLE: &str = "font, size, bold, color";
/// What a scale may hold (`_expected(chart, "scale")`).
const SCALE_KEYS: &str = "min, max, major_unit, minor_unit, number_format, reverse or auto";

/// A style action, its series and point resolved to positions.
#[derive(Debug, Clone)]
pub(crate) enum StyleAction {
    /// An axis' scale; `values_format` is the values' number format.
    Scale {
        /// The axis, as the chart's data names it.
        axis: &'static str,
        /// What changes in its scale.
        change: ScaleChange,
        /// The values' number format.
        values_format: Option<String>,
    },
    /// An axis' gridlines shown or taken away.
    Gridlines {
        /// The axis.
        axis: &'static str,
        /// Whether its major gridlines show.
        major: bool,
        /// Whether its minor gridlines show.
        minor: bool,
    },
    /// Points coloured where their series shows them.
    Colours(Vec<Colour>),
    /// A series' look, or its points'.
    Format {
        /// The series' position.
        series: usize,
        /// The points' positions, for their own looks.
        points: Option<Vec<usize>>,
        /// The look.
        look: SeriesFormat,
    },
    /// The line to a dot chart's dots: that of a series, where each dot has its own.
    Connector {
        /// The series' position.
        series: usize,
        /// Its line, width and dash.
        look: SeriesFormat,
    },
    /// A series drawn as a line (on the secondary axes) or a column; `values_format` is
    /// the values' number format.
    SeriesType {
        /// The series' position.
        series: usize,
        /// Drawn as a line (else a column).
        line: bool,
        /// On the secondary axes.
        secondary: bool,
        /// The values' number format.
        values_format: Option<String>,
    },
    /// A series' own point labels (`None`: taken away) at a position (by name), in the
    /// workbook too with `cells`; their text in `lang`.
    PointLabels {
        /// The series' position.
        series: usize,
        /// The labels, one per point (`None`: taken away).
        labels: Option<Vec<String>>,
        /// Their position, by name.
        position: Option<&'static str>,
        /// Written into the workbook too (Value From Cells).
        cells: bool,
        /// The language of their text.
        lang: String,
    },
    /// The text's look, of one part or all; new text properties in `lang`.
    Text {
        /// The text part (a [`crate::TextPart`] by name), or all (`None`).
        part: Option<&'static str>,
        /// The look.
        look: TextLook,
        /// The language of new text properties.
        lang: String,
    },
}

/// A style action on the chart `address` (the target, as ooxml-edit's messages name it).
#[derive(Debug, Clone)]
pub struct ChartStyleEdit {
    /// The chart's address.
    pub(crate) address: String,
    /// The action.
    pub(crate) action: StyleAction,
    /// The format's words (its look's text sizes, what the package is called).
    pub(crate) words: ChartWords,
    /// What is said of how the call was read.
    pub(crate) notes: Warnings,
}

impl GraphicEdit for ChartStyleEdit {
    type Out = Warnings;

    fn edit(&self, package: &ooxml_opc::Package, part: &str) -> Result<GraphicParts<Warnings>, GraphicError> {
        crate::dots::through(package, part, (&self.address, self.words.document), &|seen| {
            self.edit_seen(seen, part)
        })
    }
}

impl ChartStyleEdit {
    /// The edit of the chart as a reader sees it ([`crate::dots`]).
    fn edit_seen(&self, package: &ooxml_opc::Package, part: &str) -> Result<GraphicParts<Warnings>, GraphicError> {
        let tree = package.tree(part)?.ok_or_else(|| GraphicError::no_part(part))?;
        let mut chart = ChartTree::new(Arc::clone(tree.root()));
        let address = self.address.as_str();
        let refusal = |error: DataError| refused(&error.0);
        let mut keeper = None;
        let mut changed = true;
        match &self.action {
            StyleAction::Scale {
                axis,
                change,
                values_format,
            } => chart
                .set_axis_scale(address, axis, change, values_format.as_deref())
                .map_err(refusal)?,
            StyleAction::Gridlines { axis, major, minor } => chart
                .set_gridlines(address, axis, Some(*major), Some(*minor))
                .map_err(refusal)?,
            StyleAction::Format { series, points, look } => {
                chart
                    .format_series(address, *series, points.as_deref(), look)
                    .map_err(refusal)?;
            }
            StyleAction::Connector { series, look } => chart.style_connector(*series, look).map_err(refusal)?,
            StyleAction::Colours(colours) => {
                self.colour_points(&mut chart, colours)?;
            }
            StyleAction::SeriesType {
                series,
                line,
                secondary,
                values_format,
            } => {
                let hash = &ooxml_base::sha256::sha256;
                changed = chart
                    .set_series_type(address, *series, *line, *secondary, values_format.as_deref(), hash)
                    .map_err(refusal)?;
            }
            StyleAction::PointLabels { .. } => keeper = self.point_labels(&mut chart, package, part)?,
            StyleAction::Text { part, look, lang } => {
                let host = TextHost {
                    labels: Some(self.words.look.labels),
                    data_labels: Some(self.words.look.data_labels),
                    lang: Some(lang.as_str()),
                };
                chart
                    .set_text_style(address, *part, look, &host)
                    .map_err(|stop| match stop {
                        TextStop::Refused(error) => refusal(error),
                        // (unreachable: the text is given its language, `chart_language`)
                        TextStop::NeedsLanguage(_) => not_supported("set_text_style without a language"),
                    })?;
            }
        }
        let mut writes = Vec::new();
        if changed {
            writes.push(PartWrite::Tree(
                part.to_owned(),
                tree.with_root(Arc::clone(chart.root())),
            ));
        }
        let mut read = Vec::new();
        if let Some(keeper) = keeper {
            // a workbook kept in step has no reason to change the cache only
            keeper.finish(&mut writes, &mut read)?;
        }
        Ok(GraphicParts {
            read,
            writes,
            record: RecordChange::Kept,
            out: self.notes.clone(),
        })
    }
}

impl ChartStyleEdit {
    /// Each of `colours` given to its points where their series shows them.
    fn colour_points(&self, chart: &mut ChartTree, colours: &[Colour]) -> Result<(), GraphicError> {
        let address = self.address.as_str();
        let shows = series_shows(chart.root());
        for one in colours {
            let shows = shows.get(one.series).copied().unwrap_or(Shows::Area);
            let given = colour_given(Some(&one.colour)).flatten();
            let Some(look) = painted(shows, given) else {
                // (chosen where a point shows a colour; another edit drew the series anew)
                return Err(refused(&format!(
                    "{address}: series {} shows no points now",
                    one.series
                )));
            };
            chart
                .format_series(address, one.series, Some(&one.points), &look)
                .map_err(|error| refused(&error.0))?;
        }
        Ok(())
    }

    /// `set_point_labels`: checked, the labels written into the workbook too for Value From
    /// Cells (the workbook kept in step returned), then into the chart part.
    fn point_labels<'p>(
        &self,
        chart: &mut ChartTree,
        package: &'p ooxml_opc::Package,
        part: &'p str,
    ) -> Result<Option<Keeper<'p>>, GraphicError> {
        let StyleAction::PointLabels {
            series,
            labels,
            position,
            cells,
            lang,
        } = &self.action
        else {
            return Ok(None);
        };
        let address = self.address.as_str();
        let code = chart
            .check_point_labels(address, *series, labels.as_deref(), *position)
            .map_err(|error| refused(&error.0))?;
        let mut keeper = None;
        let formula = match labels {
            Some(labels) if *cells => {
                let mut workbook = Keeper::new(package, part, self.words.document);
                let formula = label_cells(chart, &mut workbook, address, *series, labels)?;
                keeper = Some(workbook);
                Some(formula)
            }
            _ => None,
        };
        let look = PointLabels {
            labels: labels.as_deref(),
            position: code,
            cells: formula.as_deref(),
            size: Some(self.words.look.data_labels),
            lang: Some(lang.as_str()),
            part,
        };
        chart.set_point_labels(*series, &look, &ooxml_base::sha256::sha256);
        Ok(keeper)
    }
}

/// The style action planned (`_style_chart`, then `apply_style_action`, in their order:
/// the series and category, then what the action needs).
pub(super) fn planned(
    args: &EditChart,
    data: &ChartData,
    root: &Element,
    read: &TryCall,
    lang: String,
) -> Result<(StyleAction, Warnings), Stop> {
    let action = args.action.as_str();
    let plan = Plan { args, data, root, read };
    let hint = if data.category_dates.is_some() {
        "; its categories are dates, named as YYYY-MM-DD"
    } else {
        ""
    };
    let series = match args.series_named() {
        Some(which) => Some(position(
            &series_names(data),
            Some(&which),
            ("series", action, ""),
            read,
        )?),
        None => None,
    };
    let named: Vec<String> = args
        .category_named()
        .into_iter()
        .chain(
            args.categories_named()
                .filter(|_| args.action == ChartAction::FormatPoint)
                .unwrap_or_default(),
        )
        .collect();
    let (points, mut notes) = if series.is_some() && !named.is_empty() {
        several(&category_names(data), &named, ("category", action, hint), read)?
    } else {
        (Vec::new(), Vec::new())
    };
    let points: Vec<usize> = points.into_iter().map(|(at, _)| at).collect();
    let planned = match args.action {
        ChartAction::SetAxisScale => plan.scale(),
        ChartAction::SetGridlines => plan.gridlines(),
        ChartAction::FormatSeries | ChartAction::FormatPoint => plan.format(series, points, &mut notes),
        ChartAction::SetSeriesType if ooxml_chart::dots::lies(root) => Err(plan.refuse(format!(
            "{}: a horizontal dot chart's series are dots, all of them; for bars add a chart_type bar chart of its data",
            args.target
        ))),
        ChartAction::SetSeriesType => {
            let line = match args.chart_type {
                Some(ChartType::Line) => true,
                Some(ChartType::Column) => false,
                _ => return Err(plan.refuse("set_series_type needs chart_type line or column".to_owned())),
            };
            Ok(StyleAction::SeriesType {
                series: series.ok_or_else(|| plan.need_series())?,
                line,
                secondary: args.secondary.unwrap_or(false),
                values_format: data.format.clone(),
            })
        }
        ChartAction::SetPointLabels => {
            let series = series.ok_or_else(|| plan.need_series())?;
            Ok(StyleAction::PointLabels {
                series,
                labels: args.labels.clone(),
                position: args.position.map(ArgEnum::as_str),
                cells: args.cells.unwrap_or(false),
                lang,
            })
        }
        ChartAction::SetTextStyle => Ok(StyleAction::Text {
            part: args.part.map(ArgEnum::as_str),
            look: text_look(args.style.as_ref()).map_err(|e| plan.refuse(e.0))?,
            lang,
        }),
        _ => Err(Stop::NotSupported("edit_chart: this style action")),
    }?;
    Ok((planned, notes))
}

/// What a style action is planned from.
struct Plan<'a> {
    args: &'a EditChart,
    data: &'a ChartData,
    root: &'a Element,
    read: &'a TryCall,
}

impl Plan<'_> {
    /// A `ChartDataError`, as docx-agent words it: `invalid_arguments`, the message
    /// stripped of quotes at its ends.
    fn refuse(&self, message: String) -> Stop {
        let message = message.trim_matches(['\'', '"']).to_owned();
        Stop::Refused(ToolError::refusal(
            Refusal::InvalidArguments,
            message,
            WayOut::call(self.read.clone()),
        ))
    }

    /// `need("series", ...)`: the action needs a series, one of the chart's.
    fn need_series(&self) -> Stop {
        let names: Vec<String> = self
            .data
            .series
            .iter()
            .map(|s| s.name.as_ref().map_or_else(|| "None".to_owned(), Point::text))
            .collect();
        self.refuse(format!(
            "{} needs series: {}",
            self.args.action.as_str(),
            choices(&names)
        ))
    }

    fn chart_type(&self) -> &str {
        self.data.types.first().map_or("None", String::as_str)
    }

    /// `set_axis_scale`: the scale, the axis it is for, its keywords.
    fn scale(&self) -> Result<StyleAction, Stop> {
        let Some(scale) = &self.args.scale else {
            return Err(self.refuse(format!("set_axis_scale needs scale: {SCALE_KEYS}")));
        };
        let axis = match self.args.axis {
            Some(axis) => axis_name(axis),
            None => {
                let axes = axis_names(self.root);
                scale_axis(
                    &self.args.target,
                    self.root,
                    &axes,
                    (self.chart_type(), "set_axis_scale"),
                    scale,
                )
                .map_err(|e| self.refuse(e.0))?
            }
        };
        Ok(StyleAction::Scale {
            axis,
            change: scale_arguments(scale).map_err(|e| self.refuse(e.0))?,
            values_format: self.data.format.clone(),
        })
    }

    /// `set_gridlines`: the axis, then which gridlines.
    fn gridlines(&self) -> Result<StyleAction, Stop> {
        let Some(axis) = self.args.axis else {
            let axes = axis_names(self.root);
            let expected = if axes.is_empty() {
                format!("a {} chart has no axes", self.chart_type())
            } else {
                either(&axes)
            };
            return Err(self.refuse(format!("set_gridlines needs axis: {expected}")));
        };
        let Some(gridlines) = self.args.gridlines else {
            return Err(self.refuse("set_gridlines needs gridlines: none, major, minor or both".to_owned()));
        };
        let (major, minor) = match gridlines {
            Gridlines::None => (false, false),
            Gridlines::Major => (true, false),
            Gridlines::Minor => (false, true),
            Gridlines::Both => (true, true),
        };
        Ok(StyleAction::Gridlines {
            axis: axis_name(axis),
            major,
            minor,
        })
    }

    /// `format_series`, `format_point`: the style, then the series and the point.
    fn format(&self, series: Option<usize>, points: Vec<usize>, notes: &mut Warnings) -> Result<StyleAction, Stop> {
        let action = self.args.action.as_str();
        let mut look = series_format(self.args.style.as_ref(), action).map_err(|e| self.refuse(e.0))?;
        let need = |name: &str, names: &[String]| self.refuse(format!("{action} needs {name}: {}", choices(names)));
        let Some(series) = series else {
            return Err(self.need_series());
        };
        let points = match self.args.action {
            ChartAction::FormatPoint if points.is_empty() => return Err(need("category", &category_names(self.data))),
            ChartAction::FormatPoint => Some(points),
            _ => None,
        };
        self.fill_where_shown(series, &mut look, notes)?;
        let lined = look.line.is_some() || look.line_width.is_some() || look.dash.is_some();
        let lies = ooxml_chart::dots::lies(self.root);
        let connector = ooxml_chart::dots::connector(self.root).filter(|_| ooxml_chart::data::is_dot(self.root));
        if lined && (lies || connector.is_some()) {
            // (a line of the dots' own would join them across the categories)
            let marked = look.marker.is_some() || look.marker_size.is_some() || look.marker_fill.is_some();
            return match connector {
                Some(_) if points.is_none() && !marked => Ok(StyleAction::Connector { series, look }),
                Some(_) => Err(self.refuse(format!(
                    "{}: line, line_width and dash are the line to the dots here: give them alone, to format_series",
                    self.args.target
                ))),
                None => Err(self.refuse(format!(
                    "{}: its dots have no line; colour them with marker_fill, or add the chart with connector axis or range",
                    self.args.target
                ))),
            };
        }
        Ok(StyleAction::Format { series, points, look })
    }

    /// `fill` given a series that is not filled: its markers' where only they show, said;
    /// where a line is drawn, refused with the call that colours it.
    fn fill_where_shown(&self, series: usize, look: &mut SeriesFormat, notes: &mut Warnings) -> Result<(), Stop> {
        let shows = series_shows(self.root).get(series).copied();
        let (Some(fill), Some(shows)) = (look.fill.clone(), shows) else {
            return Ok(());
        };
        match shows {
            Shows::Filled | Shows::Area => {}
            Shows::Markers => {
                if look.marker_fill.as_ref().is_some_and(|own| *own != fill) {
                    return Err(self.refuse(
                        "style: fill and marker_fill are both the markers' here, and differ; give marker_fill alone"
                            .to_owned(),
                    ));
                }
                look.fill = None;
                look.marker_fill = Some(fill);
                notes.push("fill read as marker_fill: the series shows markers and no line".to_owned());
            }
            Shows::MarkedLine | Shows::Line => {
                let kind = self.chart_type_of(series);
                let message = format!(
                    "{}: a {kind} series is a line; colour it with line, or its markers with marker_fill",
                    self.args.target
                );
                // a colour that is none would be refused in the call offered too
                let given = [&look.fill, &look.line, &look.marker_fill];
                let readable = |colour: &String| chart_colour(colour).is_ok();
                if !given.into_iter().flatten().flatten().all(readable) {
                    return Err(self.refuse(message));
                }
                // what the call states of the line or markers itself stays
                let key = if look.line.is_none() {
                    Some("line")
                } else if shows == Shows::MarkedLine && look.marker_fill.is_none() {
                    Some("marker_fill")
                } else {
                    None
                };
                let error =
                    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(self.with_fill_as(key)));
                return Err(Stop::Refused(error.at("style")));
            }
        }
        Ok(())
    }

    /// The kind of plot the series is drawn in.
    fn chart_type_of(&self, series: usize) -> String {
        let types = ooxml_chart::data::series_plots(self.root);
        types
            .get(series)
            .map_or_else(|| self.chart_type().to_owned(), |t| (*t).to_owned())
    }

    /// This call with its `fill` given as `key`, or left out.
    fn with_fill_as(&self, key: Option<&str>) -> TryCall {
        let mut call = self.read.clone();
        let mut put = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                call.arguments.insert(name.to_owned(), value);
            }
        };
        put("action", Some(Value::from(self.args.action.as_str())));
        put("series", self.args.series_named().map(Value::from));
        put("category", self.args.category_named().map(Value::from));
        put("categories", self.args.categories_named().map(Value::from));
        let mut style = Map::new();
        if let Some(given) = &self.args.style {
            let number = |n: &PyNumber| match n {
                PyNumber::Int(n) => serde_json::from_str(&n.to_string()).unwrap_or(Value::Null),
                PyNumber::Float(n) => Value::from(*n),
            };
            for (name, value) in [
                ("line", given.line.clone().map(Value::from)),
                ("line_width", given.line_width.as_ref().map(number)),
                ("dash", given.dash.map(|d| Value::from(d.as_str()))),
                ("marker", given.marker.map(|m| Value::from(m.as_str()))),
                ("marker_size", given.marker_size.map(Value::from)),
                ("marker_fill", given.marker_fill.clone().map(Value::from)),
                (key.unwrap_or_default(), key.and(given.fill.clone()).map(Value::from)),
            ] {
                if let Some(value) = value {
                    style.insert(name.to_owned(), value);
                }
            }
        }
        put("style", Some(Value::Object(style)));
        call
    }
}

/// `finish_add`'s scale on the chart `add` made (`address`): the axis given, else the one
/// it is for (`scale_axis(..., action="add with scale")`), then its keywords.
///
/// # Errors
/// As `set_axis_scale` refuses the scale.
pub(crate) fn add_scale(
    address: &str,
    root: &Element,
    data: &ChartData,
    scale: &ScaleArg,
    axis: Option<ChartAxis>,
) -> Result<StyleAction, DataError> {
    let axis = match axis {
        Some(axis) => axis_name(axis),
        None => {
            let kind = data.types.first().map_or("None", String::as_str);
            scale_axis(address, root, &axis_names(root), (kind, "add with scale"), scale)?
        }
    };
    Ok(StyleAction::Scale {
        axis,
        change: scale_arguments(scale)?,
        values_format: data.format.clone(),
    })
}

/// An axis' name as the chart part's edit takes it.
fn axis_name(axis: ChartAxis) -> &'static str {
    axis.as_str()
}

/// `_either`: `a`, `a or b`, `a, b or c`.
fn either(names: &[&str]) -> String {
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        Some((last, _)) => (*last).to_owned(),
        None => String::new(),
    }
}

/// The scale keys given (Python's `scale` dict keys), in the tool's order.
fn given_keys(scale: &ScaleArg) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (key, given) in [
        ("min", scale.min.is_some()),
        ("max", scale.max.is_some()),
        ("major_unit", scale.major_unit.is_some()),
        ("minor_unit", scale.minor_unit.is_some()),
        ("number_format", scale.number_format.is_some()),
        ("reverse", scale.reverse.is_some()),
    ] {
        if given {
            out.push(key);
        }
    }
    out
}

/// `scale_axis`: the axis a scale given without `axis` is for -- the value axis, where it
/// is the one axis that takes the scale's bounds or units.
fn scale_axis(
    address: &str,
    root: &Element,
    names: &[&str],
    (chart_type, action): (&str, &str),
    scale: &ScaleArg,
) -> Result<&'static str, DataError> {
    const NUMERIC: [&str; 4] = ["min", "max", "major_unit", "minor_unit"];
    if names.is_empty() {
        return Err(DataError(format!(
            "{address}: a {chart_type} chart has no axes to scale"
        )));
    }
    let auto = scale.auto.as_deref().unwrap_or_default();
    let numeric =
        given_keys(scale).iter().any(|k| NUMERIC.contains(k)) || auto.iter().any(|k| NUMERIC.contains(&k.as_str()));
    if !numeric {
        return Err(DataError(format!(
            "{action} needs axis: {}; reverse and number_format suit either",
            either(names)
        )));
    }
    let area = child(root, "chart").and_then(|c| child(c, "plotArea"));
    let values = area.map_or(0, |a| children(a, "valAx").count());
    let dates = area.is_some_and(|a| children(a, "dateAx").next().is_some());
    if names == ["category", "value"] && values == 1 && !dates {
        return Ok("value");
    }
    if dates {
        return Err(DataError(format!(
            "{action} needs axis: category (its dates take bounds and units too) or value"
        )));
    }
    if names == ["category", "value"] {
        return Err(DataError(format!(
            "{action} needs axis: {address} has a secondary value axis too, which edit_chart does not scale; give value for the primary one"
        )));
    }
    Err(DataError(format!(
        "{action} needs axis: {}; both take bounds and units",
        either(names)
    )))
}

/// `scale_arguments`: a scale as the chart's keywords, `auto` making bounds automatic again.
fn scale_arguments(scale: &ScaleArg) -> Result<ScaleChange, DataError> {
    let given = given_keys(scale);
    let mut out = ScaleChange {
        minimum: scale.min.map(Some),
        maximum: scale.max.map(Some),
        major_unit: scale.major_unit.map(Some),
        minor_unit: scale.minor_unit.map(Some),
        number_format: scale.number_format.clone().map(Some),
        reverse: scale.reverse,
    };
    for key in scale.auto.as_deref().unwrap_or_default() {
        let name = key.as_str();
        if given.contains(&name) {
            return Err(DataError(format!("scale: {name} is given and listed in auto")));
        }
        match key {
            ScaleKey::Min => out.minimum = Some(None),
            ScaleKey::Max => out.maximum = Some(None),
            ScaleKey::MajorUnit => out.major_unit = Some(None),
            ScaleKey::MinorUnit => out.minor_unit = Some(None),
            ScaleKey::NumberFormat => out.number_format = Some(None),
        }
    }
    if out == ScaleChange::default() {
        return Err(DataError(format!("scale is empty: give {SCALE_KEYS}")));
    }
    Ok(out)
}

/// The style keys given, sorted (Python's `sorted(style)`), with whether each is a
/// series' (else the text's).
fn style_keys(style: &StyleArg) -> Vec<(&'static str, bool)> {
    let mut out = Vec::new();
    for (key, given, series) in [
        ("bold", style.bold.is_some(), false),
        ("color", style.color.is_some(), false),
        ("dash", style.dash.is_some(), true),
        ("fill", style.fill.is_some(), true),
        ("font", style.font.is_some(), false),
        ("line", style.line.is_some(), true),
        ("line_width", style.line_width.is_some(), true),
        ("marker", style.marker.is_some(), true),
        ("marker_fill", style.marker_fill.is_some(), true),
        ("marker_size", style.marker_size.is_some(), true),
        ("size", style.size.is_some(), false),
    ] {
        if given {
            out.push((key, series));
        }
    }
    out
}

/// `"none"` is no colour (`_colour`).
pub(crate) fn colour_given(value: Option<&String>) -> Option<Option<String>> {
    value.map(|v| (v.trim().to_lowercase() != "none").then(|| v.clone()))
}

/// `format_series`' and `format_point`'s style, checked as `apply_style_action` checks it.
fn series_format(style: Option<&StyleArg>, action: &str) -> Result<SeriesFormat, DataError> {
    let keys = style.map(style_keys).unwrap_or_default();
    if let Some((key, _)) = keys.iter().find(|(_, series)| !series) {
        return Err(DataError(format!(
            "style: '{key}' is not for {action}; give {SERIES_STYLE}"
        )));
    }
    let Some(style) = style.filter(|_| !keys.is_empty()) else {
        return Err(DataError(format!("{action} needs style: {SERIES_STYLE}")));
    };
    Ok(SeriesFormat {
        fill: colour_given(style.fill.as_ref()),
        line: colour_given(style.line.as_ref()),
        line_width: style.line_width,
        dash: style.dash.map(|d| dash_value(d.as_str()).to_owned()),
        marker: style.marker.map(|m| m.as_str().to_owned()),
        marker_size: style.marker_size,
        marker_fill: colour_given(style.marker_fill.as_ref()),
    })
}

/// A dash by its name (`DASHES`) as the schema names it.
fn dash_value(dash: &str) -> &str {
    match dash {
        "dot" => "sysDot",
        "dash_dot" => "dashDot",
        "long_dash" => "lgDash",
        other => other,
    }
}

/// `set_text_style`'s style, checked as `apply_style_action` and `set_text_style` check it
/// before anything changes (the size, then the colour).
pub(crate) fn text_look(style: Option<&StyleArg>) -> Result<TextLook, DataError> {
    let keys = style.map(style_keys).unwrap_or_default();
    if let Some((key, _)) = keys.iter().find(|(_, series)| *series) {
        return Err(DataError(format!(
            "style: '{key}' is not for set_text_style; give {TEXT_STYLE}"
        )));
    }
    let Some(style) = style.filter(|_| !keys.is_empty()) else {
        return Err(DataError(format!("set_text_style needs style: {TEXT_STYLE}")));
    };
    Ok(TextLook {
        font: style.font.clone(),
        size: style.size.map(text_size).transpose()?,
        bold: style.bold,
        colour: style.color.as_deref().map(chart_colour).transpose()?,
    })
}

/// `_label_cells`: the series' labels written into the workbook line after the chart's data
/// (its old range unlinked first); the formula of their range.
fn label_cells(
    chart: &mut ChartTree,
    keeper: &mut Keeper<'_>,
    address: &str,
    series: usize,
    labels: &[String],
) -> Result<String, GraphicError> {
    chart.drop_label_range(series);
    let sources = all_sources(chart)?;
    let Some(block) = Block::find(address, &sources, keeper, chart.point_count())? else {
        let why = keeper.cache_only().unwrap_or("it has none");
        return Err(refused(&format!(
            "{address}: Value From Cells needs the chart's embedded workbook, and {why}; label the points without cells=True"
        )));
    };
    block.label_cells(address, keeper, &sources, series, labels)
}
