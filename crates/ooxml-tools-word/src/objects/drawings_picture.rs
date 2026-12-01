//! Owns: `word_drawings insert_picture` (docx-agent's `word_drawings` and `_insert_picture`):
//! the picture's bytes from the session's blob or the application's catalogue
//! ([`super::picture_source`]), checked as docx-agent checks the call (an image blob or an
//! asset, alt text, a float only with wrap, a width alone, an SVG read safely), a paragraph
//! of its own for `after:`/`before:` a block (aligned when the picture stays in the line),
//! the picture inserted in the line -- an SVG with its PNG fallback -- and floated when
//! `wrap` is given, `ref` naming it, and the reply (its id and size, the paragraph made). A
//! tint (`color` on an SVG) is not supported yet; a call when the host hands over no blobs
//! is left to the host.
//!
//! Must not: change the document but through one transaction of its commands, or change it
//! at all before every check the call can fail on has passed.

use super::drawings_args::{WordDrawings, Wrap};
use super::picture_source::{source, Source};
use crate::planned::run_planned;
use crate::review::{edit_refusal, needed, Editing};
use crate::structure::common::{outcome, policy, refused, Outcome};
use ooxml_base::pyfmt::round2;
use ooxml_store::{Command, Txn};
use ooxml_tools::{ArgEnum, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_word_edit::units::emu;
use ooxml_word_edit::{
    fitted, picture_size, written_size, DrawingValues, EditError, FloatDrawing, FormatEdit, FormatPlan,
    InsertParagraph, InsertPicture, Property, RevisionPolicy, Setting, SvgOriginal, Value as SettingValue, WordDoc,
};
use serde_json::{json, Value};

fn not_supported(what: &str, retry: &TryCall) -> ToolError {
    edit_refusal(EditError::Unsupported(what.to_owned()), "", retry.clone())
}

fn invalid(message: &str, field: &str, way_out: WayOut) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message.to_owned(), way_out).at(field)
}

/// A paragraph of the picture's own beside a block (`after:`/`before:` with no `find`).
fn own_paragraph(args: &WordDrawings) -> Option<(bool, String)> {
    let at = args.at.as_deref().filter(|_| args.find.is_none())?;
    let (side, block) = at.split_once(':')?;
    matches!(side, "after" | "before").then(|| (side == "after", block.to_owned()))
}

/// What a float takes (docx-agent's `_floating` for a picture): `None` without `wrap`,
/// refused when a place is given without it.
fn floating(args: &WordDrawings, align_taken: bool, list: &TryCall) -> Result<Option<DrawingValues>, ToolError> {
    let align = args.align.filter(|_| !align_taken);
    let Some(wrap) = args.wrap else {
        if args.x.is_some() || args.y.is_some() || align.is_some() || args.against.is_some() {
            let wraps = [Wrap::Square, Wrap::Tight, Wrap::TopAndBottom, Wrap::Front, Wrap::Behind];
            let options = WayOut::names(wraps.iter().map(|w| w.as_str())).unwrap_or_else(|| WayOut::call(list.clone()));
            return Err(invalid(
                "a picture floats with wrap: give wrap to place it",
                "wrap",
                options,
            ));
        }
        return Ok(None);
    };
    Ok(Some(DrawingValues {
        wrap: Some(wrap.as_str().to_owned()),
        horizontal_from: Some(args.against.map_or("column", |a| a.as_str()).to_owned()),
        x_align: align.map(|a| a.as_str().to_owned()),
        x: if align.is_some() { None } else { args.x.map(emu) },
        y: args.y.map(emu),
        ..DrawingValues::default()
    }))
}

/// A call checked as docx-agent checks it: what it makes.
struct Plan {
    /// The paragraph of the picture's own.
    paragraph: Option<InsertParagraph>,
    /// Whether that paragraph takes `align` (the picture stays in the line).
    align_taken: bool,
    /// The position, without a paragraph of its own.
    at: Option<String>,
    data: std::sync::Arc<[u8]>,
    /// The SVG the picture is, where it is one (`data` its fallback).
    svg: Option<SvgOriginal>,
    alt_text: String,
    float: Option<DrawingValues>,
    size: (f64, f64),
}

/// The call checked in docx-agent's order on the version the edit's transaction `tx` is
/// applied to (a plan made there, [`crate::planned`]): what it makes, or the refusal ending
/// the call before anything is changed.
fn checked(
    args: &WordDrawings,
    editing: &Editing<'_>,
    list: &TryCall,
    source: &Result<Option<Source>, ToolError>,
    tx: &mut Txn<'_, WordDoc>,
) -> Result<Plan, ToolError> {
    let not_supported_blobs = || not_supported("word_drawings insert_picture without the session's blobs", list);
    let own = own_paragraph(args);
    let paragraph = own.as_ref().map(|(after, block)| InsertParagraph {
        anchor: block.clone(),
        after: *after,
        text: String::new(),
        style: None,
        policy: policy(editing),
    });
    // docx-agent makes the paragraph first: its refusal comes before the others
    if let Some(command) = &paragraph {
        if let Err(error) = command.validate(tx.doc()) {
            return Err(edit_refusal(error, "", list.clone()));
        }
    }
    let align_taken = own.is_some() && args.wrap.is_none() && args.align.is_some();
    let Some(source) = source.clone()? else {
        return Err(not_supported_blobs());
    };
    let alt_text = args
        .alt_text
        .clone()
        .filter(|a| !a.is_empty() || source.alt_text.is_none())
        .or(source.alt_text)
        .ok_or_else(|| needed("alt_text", " for a picture", list.clone()))?;
    let float = floating(args, align_taken, list)?;
    if args.height.is_some() {
        let message = "a picture keeps its aspect ratio: give width";
        return Err(invalid(message, "height", WayOut::call(list.clone())));
    }
    let at = match &paragraph {
        Some(_) => None,
        None => Some(super::drawings::position(args, tx, list)?),
    };
    if args.color.is_some() && !source.is_svg {
        let message = "only an SVG picture can be tinted: this one is a bitmap; leave color out, or give an SVG";
        return Err(invalid(message, "color", WayOut::call(list.clone())));
    }
    if args.color.is_some() {
        return Err(untinted(editing, list));
    }
    let svg = source.svg.transpose()?;
    let data = source.data;
    let size = match &svg {
        Some(svg) => fitted(svg.size, args.width),
        None => picture_size(&data, args.width).map_err(|error| edit_refusal(error, "", list.clone()))?,
    };
    Ok(Plan {
        paragraph,
        align_taken,
        at,
        data,
        svg,
        alt_text,
        float,
        size,
    })
}

/// A tinted SVG, not supported yet: the same call without `color` is the way out (the call
/// as the host took it; listing the drawings where the host hands over no arguments).
fn untinted(editing: &Editing<'_>, list: &TryCall) -> ToolError {
    let mut call = list.clone();
    if let Some(arguments) = editing.arguments {
        call.arguments = arguments.clone();
        call.arguments.remove("color");
    }
    ToolError::not_supported("word_drawings insert_picture color (a tinted SVG)", WayOut::call(call)).at("color")
}

/// `insert_picture`: the picture's bytes read first, then every check, then the paragraph
/// of its own (aligned), the picture, its float -- one transaction, so one step, and
/// nothing changed where a later part refuses.
pub(super) fn insert_picture(
    args: &WordDrawings,
    editing: &Editing<'_>,
    list: &TryCall,
) -> Result<ToolResult<Value>, ToolError> {
    let source = source(args, editing, list);
    Ok(
        match run_planned(editing, picture_plan(args, editing, list, &source))? {
            Ok(done) => {
                let ((edits, data), ()) = done.out;
                let id = data.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
                let mut result = outcome(&edits, format!("Inserted picture {id}"), Some(data));
                super::drawings::name_drawing(&mut result, args, &id);
                result
            }
            Err(error) => refused(error, list.clone()),
        },
    )
}

/// `insert_picture`'s plan, made in the edit's transaction ([`crate::planned`]): the call
/// checked there, and its commands.
fn picture_plan<'a>(
    args: &'a WordDrawings,
    editing: &'a Editing<'a>,
    list: &'a TryCall,
    source: &'a Result<Option<Source>, ToolError>,
) -> impl Fn(&mut Txn<'_, WordDoc>) -> Result<(Picture<'a>, ()), ToolError> + 'a {
    move |tx| {
        let plan = checked(args, editing, list, source, tx)?;
        let command = Picture {
            args,
            plan,
            policy: policy(editing),
        };
        Ok((command, ()))
    }
}

/// A checked call's commands, applied in order in one transaction: their outcomes and the
/// reply's data.
pub(crate) struct Picture<'a> {
    args: &'a WordDrawings,
    plan: Plan,
    policy: RevisionPolicy,
}

impl Command<WordDoc> for Picture<'_> {
    type Out = (Vec<Outcome>, Value);
    type Error = EditError;

    fn validate(&self, _doc: &WordDoc) -> Result<(), EditError> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<Self::Out, EditError> {
        let plan = &self.plan;
        let mut edits: Vec<Outcome> = Vec::new();
        let mut own = None;
        if let Some(command) = &plan.paragraph {
            let done = step(tx, command)?;
            let id = done.id.clone();
            edits.push(Outcome {
                id: Some(id.to_string()),
                changed: true,
                created: vec![id.to_string()],
                removed: Vec::new(),
                renamed: Vec::new(),
                warnings: Vec::new(),
            });
            if plan.align_taken {
                self.align(tx, &id, &mut edits)?;
            }
            own = Some(id);
        }
        let command = InsertPicture {
            at: ooxml_word_model::address::Address::from(
                own.as_ref()
                    .map_or_else(|| plan.at.clone().unwrap_or_default(), |p| format!("{p}@0")),
            ),
            image: std::sync::Arc::clone(&plan.data),
            width: self.args.width,
            alt_text: Some(plan.alt_text.clone()),
            policy: self.policy.clone(),
            svg: plan.svg.clone(),
        };
        let inserted = step(tx, &command)?;
        let id = inserted.id.clone();
        edits.push(inserted.into());
        if let Some(values) = &plan.float {
            let command = FloatDrawing {
                drawing: id.clone(),
                values: values.clone(),
                policy: self.policy.clone(),
            };
            edits.push(step(tx, &command)?.into());
        }
        let (width, height) = written_size(plan.size);
        let mut data = serde_json::Map::new();
        data.insert("id".into(), json!(id));
        data.insert("size".into(), json!([round2(width), round2(height)]));
        if let Some(paragraph) = own {
            data.insert("paragraph".into(), json!(paragraph.as_str()));
        }
        Ok((edits, Value::Object(data)))
    }
}

impl Picture<'_> {
    /// The paragraph of the picture's own aligned (docx-agent's `format_paragraph`).
    fn align(&self, tx: &mut Txn<'_, WordDoc>, id: &str, edits: &mut Vec<Outcome>) -> Result<(), EditError> {
        let value = self.args.align.map_or("left", |a| a.as_str());
        let command = FormatEdit {
            targets: vec![ooxml_word_model::address::Address::parse(id)],
            plan: FormatPlan {
                paragraph: vec![Setting {
                    property: Property::Alignment,
                    value: Some(SettingValue::Text(value.to_owned())),
                }],
                ..FormatPlan::default()
            },
            cleared: false,
            policy: self.policy.clone(),
        };
        for done in step(tx, &command)?.steps {
            edits.push(Outcome {
                id: Some(done.id.to_string()),
                changed: done.changed,
                created: Vec::new(),
                removed: done.removed,
                renamed: Vec::new(),
                warnings: done.warnings,
            });
        }
        Ok(())
    }
}

/// `command` checked and made in `tx`, one part of the call's transaction.
fn step<C: Command<WordDoc, Error = EditError>>(tx: &mut Txn<'_, WordDoc>, command: &C) -> Result<C::Out, EditError> {
    command.validate(tx.doc())?;
    command.prepare(tx)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use ooxml_base::Limits;
    use ooxml_derive::CacheBudget;
    use ooxml_opc::Package;
    use ooxml_store::{Caller, Clock, StoreConfig};
    use ooxml_tools::ToolArgs;
    use ooxml_word_edit::Editor;
    use std::sync::Arc;
    use std::time::Duration;

    const FIXTURE: &[u8] =
        include_bytes!("../../../../crates/ooxml-oracle/fixtures/generated/charts/chart-places.docx");

    struct Still;

    impl Clock for Still {
        fn monotonic(&self) -> Duration {
            Duration::ZERO
        }
    }

    struct Unlimited;

    impl CacheBudget for Unlimited {
        fn reserve(&self, _bytes: usize) -> bool {
            true
        }
        fn release(&self, _bytes: usize) {}
        fn used(&self) -> usize {
            0
        }
    }

    /// A part refusing after an earlier one was made (the picture after its own paragraph):
    /// the call's one transaction changes nothing; where all apply, one step undo takes
    /// back whole.
    #[test]
    fn a_later_part_refusing_leaves_nothing_and_a_call_is_one_step() {
        let package = Package::open(Arc::from(FIXTURE), &Limits::default()).unwrap();
        let editor = Editor::open(package, StoreConfig::default(), Arc::new(Still), Arc::new(Unlimited)).unwrap();
        let before = editor.store().snapshot();
        // the body's first paragraph, by the id it has from the first read
        let first = before
            .doc()
            .docx()
            .unwrap()
            .body()
            .unwrap()
            .ids
            .paragraphs()
            .iter()
            .next()
            .unwrap()
            .id;
        let (args, _) = WordDrawings::accept(
            json!({"doc": "d1", "action": "insert_picture", "image": "b1", "at": format!("after:{first}"),
                   "alt_text": "x", "wrap": "square"}),
            Some("docx"),
        )
        .unwrap();
        let plan = |data: &[u8]| Plan {
            paragraph: Some(InsertParagraph {
                anchor: first.clone(),
                after: true,
                text: String::new(),
                style: None,
                policy: RevisionPolicy::Untracked,
            }),
            align_taken: false,
            at: None,
            data: Arc::from(data),
            svg: None,
            alt_text: "x".to_owned(),
            float: Some(DrawingValues {
                wrap: Some("square".to_owned()),
                ..DrawingValues::default()
            }),
            size: (72.0, 36.0),
        };
        let caller = Caller::anonymous();
        let refused = Picture {
            args: &args,
            plan: plan(b"words"),
            policy: RevisionPolicy::Untracked,
        };
        assert!(editor.run(&caller, &refused).is_err());
        assert_eq!(editor.store().snapshot().seq(), before.seq(), "nothing committed");
        assert!(editor.store().steps().is_empty());
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&96u32.to_be_bytes());
        png.extend_from_slice(&48u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        let made = Picture {
            args: &args,
            plan: plan(&png),
            policy: RevisionPolicy::Untracked,
        };
        let done = editor.run(&caller, &made).unwrap();
        assert_eq!(done.out.0.len(), 3, "the paragraph, the picture, its float");
        assert_eq!(editor.store().steps().len(), 1, "one step");
        assert_eq!(done.version.number(), 1, "one state number");
        editor.store().undo().unwrap();
        let back = editor.store().snapshot();
        let main = |v: &ooxml_store::Snapshot<WordDoc>| v.doc().package().read("word/document.xml").unwrap();
        assert_eq!(main(&back), main(&before));
    }
}
