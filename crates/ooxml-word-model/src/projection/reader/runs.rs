//! Owns: a `w:r` as the runs it contributes (its drawn text and marks, less what lies in a
//! field's instruction or a computed field's cached result, and the computed field an `end`
//! in it closes), `w:fldSimple`, and the run-level containers a paragraph's runs are found
//! in (`w:hyperlink`, `w:sdt`..., and the revisions the final view shows: a deletion and a
//! move's source are not drawn) -- docx2svg's `_runs`, `_simple_field` and `_inline`.
//!
//! Must not: read a paragraph's own properties (`paragraph`), or a drawing's content
//! (`drawing`).

use super::name_of;
use super::{Reader, Steps};
use crate::docx::fields::layout::{keyword, merge_format, result_drawn, Fields, Open, Part};
use crate::docx::fields::{field_mark, instruction_text, FieldMark};
use crate::model::{Anchor, Bookmark, Field, InlineObject, Run, RunProps};
use crate::value::{text, Text};
use crate::w;
use crate::xmlread::{attr_in, children_in, elements, text as element_text, Ns};
use ooxml_xml::Element;
use std::collections::HashMap;
use std::sync::Arc;

const RUN_MARKS: &[&str] = &["tab", "br", "cr", "noBreakHyphen", "softHyphen"];
pub(crate) const RUN_OBJECTS: &[&str] = &["drawing", "pict", "object", "AlternateContent"];
/// The run-level containers a paragraph's runs are read through, besides the revisions whose
/// content the final view shows ([`crate::view::View::shows`]).
const RUN_CONTAINERS: &[&str] = &["hyperlink", "smartTag", "customXml", "sdt", "dir", "bdo"];

/// The run being gathered: text and marks since the last flush.
#[derive(Default)]
struct Pending {
    text: String,
    length: usize,
    marks: Vec<(usize, Text)>,
    drawings: Vec<InlineObject>,
    anchors: Vec<Anchor>,
    started: bool,
}

struct RunContext<'e> {
    properties: Option<Arc<RunProps>>,
    path: Text,
    out: Vec<Run>,
    pending: Pending,
    rpr: Option<&'e Element>,
}

impl RunContext<'_> {
    fn flush(&mut self) {
        let p = std::mem::take(&mut self.pending);
        if p.started || !p.marks.is_empty() {
            self.out.push(Run {
                text: text(&p.text),
                properties: self.properties.clone(),
                breaks: Arc::from(p.marks),
                path: self.path.clone(),
                drawings: Arc::from(p.drawings),
                anchors: Arc::from(p.anchors),
                field: None,
                toc_link: false,
                note_number: false,
            });
        }
    }

    fn mark(&mut self, mark: String) {
        self.pending.marks.push((self.pending.length, text(&mark)));
    }
}

fn custom(node: &Element) -> &'static str {
    if matches!(
        attr_in(node, Some(Ns::W), "customMarkFollows"),
        Some("1" | "true" | "on")
    ) {
        ":custom"
    } else {
        ""
    }
}

impl Reader<'_> {
    fn computed_run(&self, open: &Open, chosen: Option<Arc<RunProps>>, path: Text, instruction: &str) -> Run {
        Run {
            text: text(&open.result),
            properties: chosen,
            path,
            field: Some(Arc::new(Field {
                instruction: text(instruction.trim()),
                keyword: text(&keyword(instruction)),
                cached: Arc::from(open.cached.clone()),
            })),
            ..Run::default()
        }
    }

    fn field_char(&self, mark: FieldMark<'_>, fields: &mut Fields, cx: &mut RunContext<'_>) {
        match mark {
            FieldMark::Begin => {
                let visible = fields.visible();
                fields.stack.push(Open {
                    visible,
                    path: cx.path.clone(),
                    instruction: String::new(),
                    part: Part::Instruction,
                    computed: false,
                    instr: None,
                    result_properties: None,
                    result: String::new(),
                    cached: Vec::new(),
                    shown: true,
                });
            }
            FieldMark::Separate => {
                let computed = fields.stack.last().is_some_and(|top| fields.computes(&top.instruction));
                if let Some(top) = fields.stack.last_mut() {
                    top.part = Part::Result;
                    top.computed = computed;
                    top.shown = computed || result_drawn(&top.instruction);
                }
            }
            FieldMark::End => {
                let Some(top) = fields.stack.pop() else { return };
                let instruction = top.instruction.clone();
                let computed = if top.part == Part::Result {
                    top.computed
                } else {
                    fields.computes(&instruction)
                };
                let drawn = top.visible && top.shown && fields.visible();
                if drawn && !computed {
                    fields.note_cached(&instruction);
                }
                if drawn && computed {
                    cx.flush();
                    let (instr_props, instr_path) = top.instr.clone().unzip();
                    let mut chosen = instr_props.flatten();
                    if merge_format(&instruction) && top.result_properties.is_some() {
                        chosen = top.result_properties.clone();
                    }
                    let path = instr_path.filter(|p| !p.is_empty()).unwrap_or_else(|| top.path.clone());
                    let run = self.computed_run(&top, chosen, path, &instruction);
                    cx.out.push(run);
                }
            }
            _ => {}
        }
    }

    /// Text inside a computed field's result, gathered for it; anything else hidden.
    fn hidden(&self, node: &Element, name: &str, fields: &mut Fields, cx: &RunContext<'_>) {
        let outer_visible = fields
            .stack
            .split_last()
            .is_some_and(|(_, rest)| rest.iter().all(|f| f.part == Part::Result && !f.computed && f.shown));
        let props = self.run_props(cx.rpr);
        let Some(top) = fields.stack.last_mut() else { return };
        if top.computed && top.part == Part::Result && outer_visible && matches!(name, "t" | "delText") {
            let piece = element_text(node);
            top.result.push_str(&piece);
            top.cached.push((text(&piece), props.clone()));
            if top.result_properties.is_none() {
                top.result_properties = Some(props.unwrap_or_default());
            }
        }
    }

    fn content(
        &self,
        node: &Element,
        name: &str,
        fields: &mut Fields,
        cx: &mut RunContext<'_>,
        seen: &mut HashMap<String, usize>,
    ) {
        match name {
            "t" | "delText" => {
                let piece = element_text(node);
                cx.pending.length += piece.chars().count();
                cx.pending.text.push_str(&piece);
                cx.pending.started = true;
            }
            _ if RUN_MARKS.contains(&name) => {
                let mark = attr_in(node, Some(Ns::W), "type")
                    .filter(|t| !t.is_empty())
                    .unwrap_or(name)
                    .to_owned();
                cx.mark(mark);
            }
            "footnoteReference" | "endnoteReference" => {
                let id = attr_in(node, Some(Ns::W), "id").map_or_else(|| "None".to_owned(), str::to_owned);
                cx.mark(format!("{name}:{id}{}", custom(node)));
            }
            "endnoteRef" | "footnoteRef" | "separator" | "continuationSeparator" => cx.mark(name.to_owned()),
            _ if RUN_OBJECTS.contains(&name) => self.object(node, name, fields, cx, seen),
            _ => {}
        }
    }

    fn object(
        &self,
        node: &Element,
        name: &str,
        fields: &mut Fields,
        cx: &mut RunContext<'_>,
        seen: &mut HashMap<String, usize>,
    ) {
        let drawn_anchors = cx.pending.anchors.iter().filter(|a| !a.vml).count();
        let anchor_path = format!("{}/wp:anchor[{}]", cx.path, drawn_anchors + 1);
        if let Some(anchor) = self.anchor_of(node, &anchor_path, fields) {
            cx.mark(format!("anchor:{}", cx.pending.anchors.len()));
            cx.pending.anchors.push(anchor);
            return;
        }
        let count = seen.entry(name.to_owned()).or_insert(0);
        *count += 1;
        if super::drawing::drawing_element(node).is_none() {
            let prefix = if name == "AlternateContent" { "mc" } else { "w" };
            let vml_path = format!("{}/{prefix}:{name}[{count}]", cx.path);
            if let Some(found) = self.vml(node, &vml_path, fields) {
                match found {
                    super::vml::Vml::Anchor(anchor) => {
                        cx.mark(format!("anchor:{}", cx.pending.anchors.len()));
                        cx.pending.anchors.push(*anchor);
                    }
                    super::vml::Vml::Inline(mark, object) => {
                        cx.mark(mark);
                        cx.pending.drawings.push(object);
                    }
                }
                return;
            }
        }
        let mark = super::drawing::object_mark(node);
        let inline = mark.starts_with("drawing:");
        cx.mark(mark);
        if inline {
            let path = format!("{}/wp:inline[{}]", cx.path, cx.pending.drawings.len() + 1);
            let object = self.inline_object(node, &path, fields);
            cx.pending.drawings.push(object);
        }
    }

    /// The runs a `w:r` contributes.
    pub(crate) fn runs(&self, element: &Element, path: Text, fields: &mut Fields) -> Vec<Run> {
        let rpr = w::R::new(element).properties().map(w::RPr::element);
        let mut cx = RunContext {
            properties: self.run_props(rpr),
            path,
            out: Vec::new(),
            pending: Pending::default(),
            rpr,
        };
        let plain = fields.visible();
        let mut seen = HashMap::new();
        for node in elements(element) {
            let name = name_of(node);
            match field_mark(node) {
                Some(FieldMark::Instruction(piece)) => {
                    let props = self.run_props(cx.rpr);
                    if let Some(top) = fields.stack.last_mut().filter(|t| t.part == Part::Instruction) {
                        top.instruction.push_str(&instruction_text(piece));
                        if top.instr.is_none() {
                            top.instr = Some((props, cx.path.clone()));
                        }
                    }
                    continue;
                }
                Some(FieldMark::Simple(_)) | None => {}
                Some(mark) => {
                    self.field_char(mark, fields, &mut cx);
                    continue;
                }
            }
            if !fields.visible() {
                self.hidden(node, name, fields, &cx);
                continue;
            }
            self.content(node, name, fields, &mut cx, &mut seen);
        }
        cx.flush();
        let fielded = elements(element).any(|n| !matches!(field_mark(n), Some(FieldMark::Simple(_)) | None));
        if cx.out.is_empty() && plain && fields.visible() && !fielded {
            cx.out.push(Run {
                properties: cx.properties.clone(),
                path: cx.path.clone(),
                ..Run::default()
            });
        }
        cx.out
    }

    fn simple_field(&self, node: &Element, instruction: &str, steps: &mut Steps, fields: &mut Fields) -> Vec<Run> {
        let here = steps.step(node);
        let mut inner_steps = Steps::new(&here);
        let inner: Vec<&Element> = children_in(node, Ns::W, "r").collect();
        // A result Word does not draw (`result_drawn`): nothing of it is read.
        if !fields.computes(instruction) && !result_drawn(instruction) {
            return Vec::new();
        }
        if fields.computes(instruction) {
            if !fields.visible() {
                return Vec::new();
            }
            let mut open = Open {
                visible: true,
                path: here.clone(),
                instruction: instruction.to_owned(),
                part: Part::Result,
                computed: true,
                instr: None,
                result_properties: None,
                result: String::new(),
                cached: Vec::new(),
                shown: true,
            };
            for run in &inner {
                let props = self.run_props(w::R::new(run).properties().map(w::RPr::element));
                for t in children_in(run, Ns::W, "t") {
                    let piece = element_text(t);
                    open.result.push_str(&piece);
                    open.cached.push((text(&piece), props.clone()));
                }
            }
            let chosen = match inner.first() {
                Some(first) if merge_format(instruction) => {
                    self.run_props(w::R::new(first).properties().map(w::RPr::element))
                }
                _ => None,
            };
            return vec![self.computed_run(&open, chosen, here, instruction)];
        }
        if fields.visible() {
            fields.note_cached(instruction);
        }
        let mut out = Vec::new();
        for run in inner {
            let path = inner_steps.step(run);
            out.extend(self.runs(run, path, fields));
        }
        out
    }

    fn bookmark(node: &Element, fields: &mut Fields, runs: usize) {
        let visible = fields.visible();
        if let Some(marks) = fields.bookmarks.as_mut().filter(|_| visible) {
            let view = w::Bookmark::new(node);
            marks.push(Bookmark {
                start: name_of(node) == "bookmarkStart",
                id: view.id().map(text),
                name: view.name().map(text),
                run: runs,
            });
        }
    }

    /// `element`'s runs into `runs`, through the run-level containers.
    pub(crate) fn inline(&self, element: &Element, steps: &mut Steps, fields: &mut Fields, runs: &mut Vec<Run>) {
        for node in elements(element) {
            if let Some(FieldMark::Simple(instruction)) = field_mark(node) {
                runs.extend(self.simple_field(node, instruction, steps, fields));
                continue;
            }
            let name = name_of(node);
            match name {
                "r" => {
                    let path = steps.step(node);
                    runs.extend(self.runs(node, path, fields));
                }
                "bookmarkStart" | "bookmarkEnd" => {
                    steps.step(node);
                    Self::bookmark(node, fields, runs.len());
                }
                _ if RUN_CONTAINERS.contains(&name) || self.view().shows(node) == Some(true) => {
                    let here = steps.step(node);
                    if name == "sdt" {
                        if let Some(content) = crate::xmlread::child_in(node, Ns::W, "sdtContent") {
                            self.inline(
                                content,
                                &mut Steps::new(&format!("{here}/w:sdtContent[1]")),
                                fields,
                                runs,
                            );
                        }
                    } else if name == "hyperlink" && fields.in_toc_result() {
                        let start = runs.len();
                        self.inline(node, &mut Steps::new(&here), fields, runs);
                        for run in runs.iter_mut().skip(start) {
                            run.toc_link = true;
                        }
                    } else {
                        self.inline(node, &mut Steps::new(&here), fields, runs);
                    }
                }
                _ => {
                    steps.step(node);
                }
            }
        }
    }
}
