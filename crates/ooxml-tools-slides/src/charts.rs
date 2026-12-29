//! Owns: `edit_chart` as a deck serves it (pptx-agent 0.1's `tools/charts.py` over
//! `edit/chart.py`'s `graphic_host`): the chart tools' handlers (`ooxml_tools_chart`) over a
//! deck's hosts -- the chart a target names on a version (a slide's, layout's or master's
//! graphic frame, its chart part through the relationship of the frame's first `c:chart`),
//! refused as 0.1 refuses a shape that is not a chart; a chart edit planned and applied as one
//! deck edit, the frame's source record kept as the edit says; and the deck's words for its
//! charts ([`DECK_CHARTS`]: PowerPoint's measured look, its Edit Data, the package a "deck",
//! a chart by its `address`, 0.1's summaries). New chart text is written in the call's
//! locale's language (0.1's `language_of`).
//!
//! A new chart (`add`): its chart part and embedded workbook added as ooxml-edit's `add_chart`
//! adds them, in a graphic frame as PowerPoint inserts one, finished in the same step.
//!
//! In a batch, what the answer says that the call does not (`ooxml_tools_chart::news()`): the chart kept
//! as an edit found it and as it left it.
//!
//! Must not: plan a chart edit or word its reply (the chart tools do), or change the deck
//! but through the editor the call is handed.

use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::{slide_again, slide_at};
use crate::read::compact::kind_word;
use crate::read::outline::{related, REL};
use crate::shapes::emu;
use crate::shapes::shape_at;
use crate::text::Found as Shape;
use ooxml_base::Cancel;
use ooxml_chart::edit::create::{
    new_part_names, CHART_CONTENT_TYPE, CHART_RELATIONSHIP, POWERPOINT_LOOK, WORKBOOK_CONTENT_TYPE,
    WORKBOOK_RELATIONSHIP,
};
use ooxml_chart::edit::{GraphicEdit, PartWrite, RecordChange};
use ooxml_drawingml::shape_props::Transform;
use ooxml_numfmt::Locale;
use ooxml_opc::name::rels_for;
use ooxml_opc::write::{with_declared, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::{chart_frame, default_name, with_shape_added, NewShape};
use ooxml_slides::provenance::tags::{stored, PROVENANCE_TAG};
use ooxml_slides::reshape;
use ooxml_slides::Deck;
use ooxml_slides::{LedgerKey, ShapeIndex};
use ooxml_tools::sources::{SourceMerge, SourceRows};
use ooxml_tools::{Done, Outcome, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_chart::{
    graphic_refusal, ChartWords, Colour, EditChart, FinishGraphic, Found, Graphic, GraphicHost, GraphicWriter,
    Inserted, NewGraphic, NoChart, Placed, Placement, Seen, Summaries, Warnings, WorkbookShape, Written,
};
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex, PoisonError};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:charts";
/// What a new chart's name starts with (0.1's `authoring.CHART_NAME`).
const CHART_NAME: &str = "Chart";

/// A deck's words for its charts (0.1's `graphic_host`): PowerPoint's measured look, its Edit
/// Data, the package a "deck", a chart by its `address`, and 0.1's summaries.
pub const DECK_CHARTS: ChartWords = ChartWords {
    look: POWERPOINT_LOOK,
    application: "PowerPoint",
    document: "deck",
    key: "address",
    workbook: WorkbookShape::Values,
    placement: Placement::Boxed,
    summaries: Summaries {
        read: |id, series, categories| format!("Chart {id}: {series} series, {categories} categories"),
        changed: |action, id| format!("{action} on chart {id}"),
        added: |kind, id, _| format!("Added a {kind} chart {id}"),
    },
};

/// `edit_chart`'s `read`: what the chart holds and how it looks, changing nothing.
///
/// # Errors
/// The shape not found; a shape that is not a chart; a chart the model cannot read, refused
/// as not supported yet.
pub fn edit_chart_read(args: &EditChart, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    ooxml_tools_chart::edit_chart_read(args, &DeckCharts::of(call))
}

/// `edit_chart`'s actions that change the chart, and `add`.
#[must_use]
pub fn edit_chart(args: &EditChart, call: &DeckCall<'_>) -> ToolResult {
    let charts = DeckCharts::of(call);
    let mut result = ooxml_tools_chart::edit_chart(args, &charts);
    if let (true, Outcome::Done(done)) = (call.batch, &mut result.outcome) {
        let seen = charts.seen.into_inner().unwrap_or_else(PoisonError::into_inner);
        done.news = Some(ooxml_tools_chart::news(args, call.arguments, seen.as_ref(), done).into());
    }
    result
}

/// A deck's charts: found on the version the call reads, changed through its editor.
struct DeckCharts<'a, 'c> {
    call: &'a DeckCall<'c>,
    /// The chart it changed.
    seen: Mutex<Option<Seen>>,
}

impl<'a, 'c> DeckCharts<'a, 'c> {
    fn of(call: &'a DeckCall<'c>) -> DeckCharts<'a, 'c> {
        DeckCharts {
            call,
            seen: Mutex::new(None),
        }
    }
}

impl GraphicHost for DeckCharts<'_, '_> {
    fn find(&self, address: &str) -> Result<Found, ToolError> {
        let shape = shape_at(self.call.deck, address, "target")?;
        frame_graphic(self.call.deck.package(), &shape, address)
    }

    fn words(&self) -> ChartWords {
        DECK_CHARTS
    }
}

impl DeckCharts<'_, '_> {
    /// The language new chart text is written in: the deck's default, else the call's
    /// locale's (as a new shape's or table's text takes it).
    fn deck_language(&self) -> String {
        default_language(
            self.call.deck.package(),
            self.call.deck.presentation(),
            Some(self.call.language),
        )
    }
}

impl GraphicWriter for DeckCharts<'_, '_> {
    fn write<E: GraphicEdit<Out = Warnings>>(
        &self,
        address: &str,
        read: &TryCall,
        plan: &(dyn Fn(&Found, &str) -> Result<E, ToolError> + Sync),
    ) -> Result<Written, ToolError> {
        // (refused here where the call's deck has no such shape; each prepare finds it again)
        shape_at(self.call.deck, address, "target")?;
        let language = self.deck_language();
        let edit = ChartEditing {
            address,
            read,
            plan,
            lang: &language,
            made: Mutex::new(None),
        };
        let edited = self.call.editor()?.run(&edit)?;
        let warnings = warnings_of(&edited.out);
        let (before, after) = edit
            .made
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .ok_or_else(|| ToolError::internal("the chart edit left no chart", WHERE))?;
        if let (true, Ok(graphic)) = (edited.changed, &after) {
            let after = Arc::clone(&graphic.root);
            *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(Seen { before, after });
        }
        Ok(Written {
            warnings,
            changed: edited.changed,
            after,
        })
    }

    fn insert(
        &self,
        at: &str,
        read: &TryCall,
        graphic: &(dyn NewGraphic + Sync),
        place: Placed,
        finish: &(dyn FinishGraphic + Sync),
    ) -> Result<Inserted, ToolError> {
        let slide = slide_at(self.call.deck, at, "target")?;
        let (x, y) = place.origin.unwrap_or_default();
        let (w, h) = place.size;
        if w < 0.0 || h < 0.0 {
            let message = "a shape's width and height cannot be negative";
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                message,
                WayOut::call(read.clone()),
            ));
        }
        let insert = ChartInserting {
            slide: slide.id,
            frame: Transform {
                x: emu(x),
                y: emu(y),
                cx: emu(w),
                cy: emu(h),
                ..Transform::default()
            },
            graphic,
            finish,
            read,
            made: Mutex::new(None),
        };
        let edited = self.call.editor()?.run(&insert)?;
        let (frame, root) = insert
            .made
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .ok_or_else(|| ToolError::internal("the chart insert made no chart", WHERE))?;
        let mut done = Done::new(String::new());
        done.created.push(frame.clone());
        let mut result = ToolResult::done(done);
        result.warnings = warnings_of(&edited.out);
        Ok(Inserted {
            frame,
            block: None,
            root: Some(root),
            result,
        })
    }

    fn language(&self) -> Result<String, ToolError> {
        Ok(self.deck_language())
    }

    fn rows(&self, given: &str, retry: &TryCall) -> Result<&SourceRows, ToolError> {
        self.call.sources.resolved(given, retry)
    }

    fn words(&self) -> ChartWords {
        DECK_CHARTS
    }

    fn merge(&self) -> &(dyn SourceMerge + Sync) {
        self.call.sources.merge()
    }

    fn locale(&self) -> Locale {
        self.call.sources.locale.cloned().unwrap_or_default()
    }
}

/// A chart edit of the frame `shape`, planned on the version it runs on (and again on a
/// newer one), with the chart as the edit left it.
struct ChartEditing<'a, E> {
    /// The chart's frame, as the call names it: found again by each prepare, on the version
    /// it runs on.
    address: &'a str,
    read: &'a TryCall,
    plan: &'a (dyn Fn(&Found, &str) -> Result<E, ToolError> + Sync),
    lang: &'a str,
    /// The chart as the edit's last run found it and as it left it.
    made: Mutex<Option<(Arc<Element>, Found)>>,
}

impl<E: GraphicEdit<Out = Warnings>> DeckEdit for ChartEditing<'_, E> {
    /// The frame by shape, the sheet's relationships (to its chart part), and the chart's
    /// parts, as the chart edit reads them.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // the frame found again on the version this prepare runs on (another writer may have
        // taken it, or its slide, out since the call read the deck)
        let shape = &shape_at(working.deck(), self.address, "target")?;
        // the frame, read: the commit depends on it and its relationship to the chart
        working.reads_shape(&shape.part, &shape.local);
        working.depends_on(&rels_for(&shape.part));
        let package = working.package_now()?;
        let found = frame_graphic(&package, shape, self.address)?;
        let edit = (self.plan)(&found, self.lang)?;
        let (chart, before) = match &found {
            Ok(graphic) => (graphic.chart.clone(), Arc::clone(&graphic.root)),
            Err(why) => return Err(ToolError::internal(why.said("edit"), WHERE)),
        };
        let warnings = applied(working, &edit, &chart, (&shape.part, &shape.local), self.read)?;
        let after = frame_graphic(&working.package_now()?, shape, self.address)?;
        *self.made.lock().unwrap_or_else(PoisonError::into_inner) = Some((before, after));
        Ok(Value::from(warnings))
    }
}

/// The chart at `address`, for a scale's values: its shape and its part's root.
///
/// # Errors
/// No such shape, one that is no chart, or a chart that cannot be read.
pub(crate) fn scale_chart(deck: &Deck, address: &str) -> Result<(Shape, Arc<Element>), ToolError> {
    let shape = shape_at(deck, address, "target")?;
    let found = frame_graphic(deck.package(), &shape, address)?;
    let graphic = found.map_err(|why| ToolError::internal(why.said("read"), WHERE))?;
    Ok((shape, graphic.root))
}

/// The points of the chart at `address` given their `colours`, in the edit `working` is.
///
/// # Errors
/// The chart gone, or a colour refused.
pub(crate) fn colour_points(working: &mut Working, address: &str, colours: Vec<Colour>) -> Result<(), ToolError> {
    let shape = shape_at(working.deck(), address, "target")?;
    working.reads_shape(&shape.part, &shape.local);
    working.depends_on(&rels_for(&shape.part));
    let chart = match frame_graphic(&working.package_now()?, &shape, address)? {
        Ok(graphic) => graphic.chart,
        Err(why) => return Err(ToolError::internal(why.said("edit"), WHERE)),
    };
    let mut arguments = Map::new();
    arguments.insert("target".into(), Value::from(address));
    arguments.insert("action".into(), Value::from("read"));
    let read = TryCall {
        tool: "edit_chart".to_owned(),
        arguments,
        fill: Vec::new(),
    };
    let edit = ooxml_tools_chart::coloured(address, colours, DECK_CHARTS);
    applied(working, &edit, &chart, (&shape.part, &shape.local), &read).map(|_| ())
}

/// A new chart on the slide `slide` (0.1's `Slide.add_chart`, then `finish_add`): its chart
/// part and embedded workbook added and related as ooxml-edit's `add_chart` adds them, its
/// graphic frame last in the slide's shape tree under an id from the ledger, then each
/// finishing edit planned on the chart as the edit before left it; one step.
struct ChartInserting<'a> {
    /// The slide's id: its part found again by each prepare, on the version it runs on.
    slide: u32,
    frame: Transform,
    graphic: &'a (dyn NewGraphic + Sync),
    finish: &'a (dyn FinishGraphic + Sync),
    read: &'a TryCall,
    /// The new frame's address and its chart part's root, as the insert's last run left them.
    made: Mutex<Option<(String, Arc<Element>)>>,
}

impl DeckEdit for ChartInserting<'_> {
    /// The slide's members (the frame's id drawn, its place at the end), its relationships
    /// and the new parts' names (written), and its own new frame and chart.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let opc = |e: ooxml_opc::OpcError| ToolError::internal(e.to_string(), WHERE);
        // the slide found again on the version this prepare runs on, before anything is made
        // or drawn (a finishing step refused is refused after, as in 0.1)
        let part = &slide_again(working.deck(), self.slide, "target")?.part.clone();
        let package = working.package_now()?;
        let (chart, book) = new_part_names(&package, part);
        // the names chosen stay free only while no other edit takes them
        working.depends_on(&chart);
        working.depends_on(&book);
        // the chart part names its workbook's relationship, which is added after both parts
        // (ooxml-edit's order: the workbook, the chart part, then their relationships)
        let (_, workbook_rel) = with_relationship(&package, &chart, WORKBOOK_RELATIONSHIP, &book).map_err(opc)?;
        let (tree, bytes) = self
            .graphic
            .parts(&chart, &workbook_rel)
            .map_err(|error| graphic_refusal(error, self.read))?;
        let made = with_declared(&package.with_bytes(&book, bytes), &book, WORKBOOK_CONTENT_TYPE).map_err(opc)?;
        let made = with_override(&made.with_new_tree(&chart, tree), &chart, CHART_CONTENT_TYPE).map_err(opc)?;
        let (made, _) = with_relationship(&made, &chart, WORKBOOK_RELATIONSHIP, &book).map_err(opc)?;
        let (made, rid) = with_relationship(&made, part, CHART_RELATIONSHIP, &chart).map_err(opc)?;
        working.adopt(&made)?;
        let id = working
            .new_shape_ids(&LedgerKey::Slide(self.slide), part, 1)?
            .first()
            .copied()
            .ok_or_else(|| ToolError::internal("the ledger drew no id", WHERE))?;
        let name = default_name(CHART_NAME, id);
        let shape = NewShape {
            id,
            name: &name,
            frame: self.frame,
            language: "",
        };
        let tree = working.tree(part)?;
        let root = with_shape_added(tree.root(), chart_frame(&shape, &rid))
            .ok_or_else(|| ToolError::internal(format!("{part} has no shape tree"), WHERE))?;
        working.put(part, tree.with_root(Arc::new(root)));
        let local = id.to_string();
        let frame = format!("{}.{local}", self.slide);
        let mut warnings = Vec::new();
        let mut done = 0;
        while let Some(edit) = self.finish.next(done, &working.package_now()?, &chart, &frame) {
            let edit = edit.map_err(|error| graphic_refusal(error, self.read))?;
            warnings.extend(applied(working, &edit, &chart, (part, &local), self.read)?);
            done += 1;
        }
        let root = working.tree(&chart)?;
        *self.made.lock().unwrap_or_else(PoisonError::into_inner) = Some((frame, Arc::clone(root.root())));
        Ok(Value::from(warnings))
    }
}

/// `edit` of the chart part `chart` applied to what `working` holds: the parts it read beside
/// the chart's depended on, those it wrote written, the record of the frame `(part, local)`
/// kept as it says; its warnings.
///
/// # Errors
/// The edit's refusal, worded by the chart tools with `read` as its way out.
fn applied<E: GraphicEdit<Out = Warnings>>(
    working: &mut Working,
    edit: &E,
    chart: &str,
    (part, local): (&str, &str),
    read: &TryCall,
) -> Result<Warnings, ToolError> {
    working.tree(chart)?;
    let package = working.package_now()?;
    let made = edit
        .edit(&package, chart)
        .map_err(|error| graphic_refusal(error, read))?
        .without_unchanged(&package)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    for read in &made.read {
        working.depends_on(read);
    }
    for write in made.writes {
        match write {
            PartWrite::Tree(name, tree) => working.put(&name, tree),
            PartWrite::Bytes(name, bytes) => working.put_bytes(&name, bytes),
        }
    }
    let text = match &made.record {
        RecordChange::Kept => return Ok(made.out),
        RecordChange::Stored(text) => Some(text.as_str()),
        RecordChange::Dropped => None,
    };
    // the frame's source record (its `UVRT_PROVENANCE` tag)
    working.mutating(part, local)?;
    let now = working.package_now()?;
    let stored =
        stored(&now, part, local, PROVENANCE_TAG, text).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    working.adopt_stored(&stored)?;
    Ok(made.out)
}

/// The warnings an edit returned.
fn warnings_of(out: &Value) -> Warnings {
    out.as_array()
        .map(|w| w.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The chart the frame `shape` shows in `package` (`address` as the call names it): its part
/// through the relationship of the frame's first `c:chart`, or why it cannot be read.
///
/// # Errors
/// The shape gone (`not_found`); a shape that is not a chart, `invalid_arguments` at
/// `target` (0.1's `_chart`).
fn frame_graphic(package: &Package, shape: &Shape, address: &str) -> Result<Found, ToolError> {
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let tree = package
        .tree(&shape.part)
        .map_err(|e| internal(&e))?
        .ok_or_else(|| ToolError::internal(format!("the deck has no part {}", shape.part), WHERE))?;
    let index = ShapeIndex::of_part(tree.root());
    let element = index
        .find(&shape.local)
        .and_then(|entry| reshape::shape_at(tree.root(), &entry.path));
    let Some(element) = element else {
        let message = format!("no shape {address}");
        return Err(ToolError::refusal(Refusal::NotFound, message, WayOut::one(Value::from("describe"))).at("target"));
    };
    let Some(reference) = chart_reference(element) else {
        let message = format!("{address} is a {}, not a chart", kind_word(local(element)));
        let way_out = WayOut::names(sheet_charts(&index, tree.root(), shape))
            .unwrap_or_else(|| WayOut::one(Value::from("describe")));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("target"));
    };
    let Some(chart) = chart_part(package, &shape.part, reference) else {
        return Ok(Err(NoChart::NoPart));
    };
    let Ok(Some(chart_tree)) = package.tree(&chart) else {
        return Ok(Err(NoChart::NotXml));
    };
    Ok(Ok(Graphic {
        holder: shape.part.clone(),
        chart,
        frame: format!("{}.{}", shape.sheet, shape.local),
        package: package.clone(),
        root: Arc::clone(chart_tree.root()),
    }))
}

/// The charts on the sheet `shape` is on, by address: what a target that is not a chart is
/// offered.
fn sheet_charts(index: &ShapeIndex, root: &Element, shape: &Shape) -> Vec<String> {
    index
        .shapes()
        .iter()
        .filter(|entry| reshape::shape_at(root, &entry.path).is_some_and(|e| chart_reference(e).is_some()))
        .map(|entry| format!("{}.{}", shape.sheet, entry.local))
        .collect()
}

/// A graphic frame's first `c:chart` (0.1's `frame.chart`: none in a shape that is not a
/// graphic frame).
fn chart_reference(frame: &Element) -> Option<&Element> {
    if local(frame) != "graphicFrame" {
        return None;
    }
    let data = child(frame, "graphic").and_then(|g| child(g, "graphicData"))?;
    data.child_elements().map(AsRef::as_ref).find(|e| local(e) == "chart")
}

/// Whether the shape `element` is a chart's frame.
pub(crate) fn is_chart(element: &Element) -> bool {
    chart_reference(element).is_some()
}

/// The chart part the graphic frame `frame` shows, through the relationships of `part` (the
/// sheet holding it): the one home of a frame's chart part for the deck's tools and checks.
pub(crate) fn frame_chart_part(package: &Package, part: &str, frame: &Element) -> Option<String> {
    chart_part(package, part, chart_reference(frame)?)
}

/// The chart part a graphic frame's `c:chart` names, through the relationships of `part`
/// (the sheet holding the frame).
fn chart_part(package: &Package, part: &str, reference: &Element) -> Option<String> {
    related(package, part, reference.attribute(Some(REL), "id"))
}

#[cfg(test)]
mod tests;
