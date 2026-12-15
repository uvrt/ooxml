//! Owns: `read_batch`, its one implementation (design phase 3, section 2; the session's own
//! removed, ph4-t2): reading calls run one after another, each through the host's own
//! pipeline as the same call alone would run (its name read, its roles, the one acceptance,
//! its refs), each answered within its own reply budget and the answers together within
//! the batch's; an op that would change a document refused, pointing at `batch`; an op that
//! fails answered with its error while the others run; every op reads a document at the
//! version the batch's first op on it read. What did not fit, and every op the deadline
//! stopped, is listed with the call that asks for it (tool rule 4). Its definition is the
//! registry's (`ooxml_session::ReadBatch`).
//!
//! Must not: run a changing call, or hold a document between the batch's ops.

use crate::catalogue::Catalogue;
use crate::pipeline::Going;
use crate::session::HostSession;
use ooxml_session::{DocId, READ_BATCH};
use ooxml_tools::roles::RoleSet;
use ooxml_tools::{compact, Done, Failure, Outcome, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;
use std::time::Duration;

/// What the reply needs besides its ops' answers, in characters.
const MARGIN: usize = 2_000;

impl HostSession {
    /// `read_batch` with `arguments` taken as meant.
    pub(crate) fn read_batch(
        &self,
        arguments: &Map<String, Value>,
        roles: RoleSet,
        caller: Option<&Map<String, Value>>,
    ) -> ToolResult<Value> {
        let ops: Vec<Value> = arguments
            .get("ops")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let (most, timeout) = (self.host.settings.max_batch_ops, self.host.settings.batch_timeout);
        // (the batch names the first document an op names, whatever came of the op)
        let first_doc = ops
            .iter()
            .find_map(|op| op.pointer("/arguments/doc").and_then(Value::as_str).map(str::to_owned));
        if ops.len() > most {
            let message = format!(
                "{} ops; at most {most} per read_batch: send the rest in another",
                ops.len()
            );
            let error = ToolError::failure(Failure::Limit, message).with_limit(most, ops.len());
            let mut result = ToolResult::failed(error.at("ops"));
            self.name_doc(&mut result, first_doc);
            return result;
        }
        let own = self.host.settings.limits.result_chars;
        let cap = self.host.settings.read_batch_chars.max(own);
        let clock = &self.session.context().clock;
        let started = clock.monotonic();
        let mut answers: Vec<(Map<String, Value>, usize, bool)> = Vec::new();
        // each answered op's images: their descriptors and bytes
        let mut shown: Vec<(usize, Vec<Value>, Vec<ooxml_tools::File>)> = Vec::new();
        let mut pictured: Vec<(usize, usize)> = Vec::new();
        let mut left: Vec<(usize, Left)> = Vec::new();
        let mut used = MARGIN;
        let mut pinned = Vec::new();
        for (index, op) in ops.iter().enumerate() {
            if passed(clock.monotonic().saturating_sub(started), timeout) {
                left.push((index, Left::Deadline));
                continue;
            }
            let (mut result, tool, paged, _docs) = self.read_op(op, roles, caller, &mut pinned);
            let one = answer(index, &tool, &result, op, own, paged);
            let images = match &result.outcome {
                Outcome::Done(done) => done.images.clone(),
                Outcome::Failed(_) => Vec::new(),
            };
            let counted = image_chars(&images);
            if counted > 0 {
                pictured.push((index, counted));
            }
            let size = compact(&Value::Object(one.clone())).chars().count() + counted;
            if used + size > cap {
                left.push((index, Left::Budget));
                // (its images never sent: given back to the session's budget)
                self.stores().images.release(images.len());
                continue;
            }
            used += size;
            answers.push((one, index, result.is_error()));
            shown.push((index, images, std::mem::take(&mut result.app.files)));
        }
        let read = |answers: &[(Map<String, Value>, usize, bool)], left: &[(usize, Left)]| {
            let mut done = combine(&ops, answers, left, cap, timeout);
            said_images(&mut done, answers, &shown, &pictured);
            done
        };
        let mut combined = read(&answers, &left);
        let total = |done: &ooxml_tools::Done<Value>| {
            compact(&Value::Object(envelope(done))).chars().count() + image_chars(&done.images)
        };
        while !answers.is_empty() && total(&combined) > cap {
            if let Some((_, index, _)) = answers.pop() {
                let images = shown.iter().find(|(k, ..)| *k == index).map_or(0, |(_, i, _)| i.len());
                self.stores().images.release(images);
                left.push((index, Left::Budget));
                left.sort_by_key(|(k, _)| *k);
            }
            combined = read(&answers, &left);
        }
        let files: Vec<ooxml_tools::File> = shown
            .into_iter()
            .filter(|(k, ..)| answers.iter().any(|(_, i, _)| i == k))
            .flat_map(|(_, _, files)| files)
            .collect();
        self.batch_result(combined, files, cap, first_doc)
    }

    /// The batch's reply: its answers' images' bytes for the application, its budget, the
    /// first document its ops name at its version now.
    fn batch_result(
        &self,
        combined: ooxml_tools::Done<Value>,
        files: Vec<ooxml_tools::File>,
        cap: usize,
        first_doc: Option<String>,
    ) -> ToolResult<Value> {
        let mut result = ToolResult::done(combined);
        result.app.files = files;
        result.app.budget = Some(cap);
        self.name_doc(&mut result, first_doc);
        result
    }

    /// `result` naming `doc` at its head, where there is one.
    fn name_doc(&self, result: &mut ToolResult<Value>, doc: Option<String>) {
        if let Some(doc) = doc {
            result.version = DocId::parse(&doc)
                .and_then(|id| self.session.snapshot(&id).ok())
                .map(|head| head.number());
            result.doc = Some(doc);
        }
    }

    /// One op: its result, its tool's name as read, whether its tool takes a cursor, and the
    /// documents it named.
    fn read_op(
        &self,
        op: &Value,
        roles: RoleSet,
        caller: Option<&Map<String, Value>>,
        pinned: &mut Vec<ooxml_session::Opened>,
    ) -> (ToolResult<Value>, String, bool, Vec<String>) {
        let catalogue = &self.host.catalogue;
        let given = op.get("tool").and_then(Value::as_str).unwrap_or("");
        let arguments = op.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let retry = Arc::new(TryCall {
            tool: given.to_owned(),
            arguments: arguments.as_object().cloned().unwrap_or_default(),
            fill: Vec::new(),
        });
        let mut going = Going::new(given);
        let name = catalogue.tool_named(given, &mut going.notes, true);
        let failed = |error: ToolError, notes: Vec<String>| {
            let mut result = ToolResult::failed(error);
            result.warnings = notes;
            result
        };
        let Some(entry) = catalogue.get(&name) else {
            let error = self
                .host
                .settings
                .own_tool_refused(given, READ_BATCH, &retry)
                .unwrap_or_else(|| catalogue.no_tool(given, roles, true, READ_BATCH, &retry));
            return (failed(error, going.notes), given.to_owned(), false, Vec::new());
        };
        let paged = entry.spec.arguments.property("cursor").is_some();
        let refused = |message: String, options: Vec<String>| {
            let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::call(TryCall::clone(&retry)));
            ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("tool")
        };
        if !entry.runs_in(READ_BATCH) {
            let error = refused(
                format!("{name} cannot run inside a read_batch; call it on its own"),
                Vec::new(),
            );
            return (failed(error, going.notes), name, paged, Vec::new());
        }
        let checked = Catalogue::check_role(entry, None, roles, Some("tool"), &retry)
            .and_then(|()| {
                entry.spec.accept(arguments).map_err(|error| {
                    let field = error
                        .field()
                        .map_or_else(|| "arguments".to_owned(), |f| format!("arguments.{f}"));
                    error.at(field)
                })
            })
            .and_then(|accepted| {
                Catalogue::check_role(entry, Some(&accepted.arguments), roles, None, &retry).map(|()| accepted)
            });
        let accepted = match checked {
            Ok(accepted) => accepted,
            Err(error) => return (failed(error, going.notes), name, paged, Vec::new()),
        };
        going.notes.extend(accepted.notes);
        if entry.changes(&accepted.arguments) {
            let message = format!(
                "{name} changes the document, and read_batch only reads: send this op in batch (with the other \
                 changes), or call it on its own"
            );
            let error = ToolError::refusal(
                Refusal::Refused,
                message,
                WayOut::names(["batch".to_owned(), name.clone()])
                    .unwrap_or_else(|| WayOut::call(TryCall::clone(&retry))),
            )
            .at("tool");
            return (failed(error, going.notes), name, paged, Vec::new());
        }
        going.pinned = Some(std::mem::take(pinned));
        let mut result = self.run_format(entry, accepted.arguments, caller, &mut going, &retry);
        *pinned = going.pinned.take().unwrap_or_default();
        if result.is_error() {
            // (an op that failed read no version of its document)
            result.doc = None;
            result.version = None;
        }
        let mut warnings = std::mem::take(&mut going.notes);
        warnings.append(&mut result.warnings);
        result.warnings = warnings;
        result.app.tool.clone_from(&name);
        (result, name, paged, going.docs)
    }
}

/// Characters an image counts for in a `read_batch`'s reply, per token it costs (the rate
/// `Limits.max_read_batch_chars` is set at: 96,000 characters, about 24,000 tokens).
const CHARS_PER_IMAGE_TOKEN: usize = 4;

/// What images (their descriptors) count toward a `read_batch`'s budget (round 35, R20):
/// each its tokens -- the larger of Claude's and OpenAI's count -- times
/// [`CHARS_PER_IMAGE_TOKEN`].
fn image_chars(images: &[Value]) -> usize {
    images
        .iter()
        .map(|image| {
            let tokens = |who: &str| {
                image
                    .pointer(&format!("/tokens/{who}"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            let most = tokens("anthropic").max(tokens("openai"));
            CHARS_PER_IMAGE_TOKEN * usize::try_from(most).unwrap_or(usize::MAX)
        })
        .sum()
}

/// The batch's reply with the images of its answers, in op order, its summary saying they
/// follow, and each op left out over the budget saying what its images count.
fn said_images(
    done: &mut ooxml_tools::Done<Value>,
    answers: &[(Map<String, Value>, usize, bool)],
    shown: &[(usize, Vec<Value>, Vec<ooxml_tools::File>)],
    pictured: &[(usize, usize)],
) {
    for (_, index, _) in answers {
        if let Some((_, images, _)) = shown.iter().find(|(k, ..)| k == index) {
            done.images.extend(images.iter().cloned());
        }
    }
    if let Some(Value::Object(data)) = &mut done.data {
        if let Some(Value::Array(left)) = data.get_mut("not_returned") {
            for entry in left.iter_mut() {
                let op = entry
                    .get("op")
                    .and_then(Value::as_u64)
                    .and_then(|k| usize::try_from(k).ok());
                let counted = op.and_then(|k| pictured.iter().find(|(i, _)| *i == k)).map(|(_, n)| *n);
                let budget = entry
                    .get("why")
                    .and_then(Value::as_str)
                    .is_some_and(|w| w.starts_with("over the reply"));
                if let (Some(counted), true, Some(why)) = (counted, budget, entry.get("why").and_then(Value::as_str)) {
                    let why = format!("{why} (its images count {})", thousands(counted));
                    entry["why"] = Value::from(why);
                }
            }
        }
    }
    if !done.images.is_empty() {
        done.summary.push_str(&format!(
            ". {} image(s) follow, in op order, each after its op's caption",
            done.images.len()
        ));
    }
}

/// An op's answer: its result as the model reads a lone call's -- within `own`, the host's
/// limit on one reply -- without the empty fields a reading call never fills, led by its
/// index and tool; `next`, the call for its next page, where it has one and its tool takes
/// a cursor.
fn answer(
    index: usize,
    tool: &str,
    result: &ToolResult<Value>,
    op: &Value,
    own: usize,
    paged: bool,
) -> Map<String, Value> {
    let envelope: Value = serde_json::from_str(&result.to_text(Some(own))).unwrap_or(Value::Null);
    let mut out = Map::new();
    out.insert("op".into(), Value::from(index));
    out.insert("tool".into(), Value::from(tool));
    if let Value::Object(envelope) = envelope {
        for (key, value) in envelope {
            let empty = match &value {
                Value::Null => true,
                Value::Array(a) => a.is_empty(),
                Value::Object(o) => o.is_empty(),
                Value::String(s) => s.is_empty(),
                _ => false,
            };
            if key != "ok" && !empty {
                out.insert(key, value);
            }
        }
    }
    let cursor = match &result.outcome {
        Outcome::Done(done) => done.next_cursor.clone(),
        Outcome::Failed(_) => None,
    };
    if let (Some(cursor), true, Some(Value::Object(arguments))) = (cursor, paged, op.get("arguments")) {
        let mut arguments = arguments.clone();
        arguments.insert("cursor".into(), Value::from(cursor));
        out.insert("next".into(), json!({"tool": tool, "arguments": arguments}));
    }
    out
}

/// Why an op was left out: over the budget, or past the deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    /// It did not fit the reply's budget.
    Budget,
    /// The batch's deadline passed before it ran.
    Deadline,
}

/// What the envelope of `done` holds, for its size.
fn envelope(done: &Done<Value>) -> Map<String, Value> {
    ToolResult::done(done.clone()).to_json()
}

/// The batch's result: the answers in op order, then what was left out.
fn combine(
    ops: &[Value],
    answers: &[(Map<String, Value>, usize, bool)],
    left: &[(usize, Left)],
    cap: usize,
    timeout: Duration,
) -> Done<Value> {
    let failed: Vec<&Map<String, Value>> = answers.iter().filter(|(_, _, f)| *f).map(|(a, _, _)| a).collect();
    let mut said = vec![format!("Read {} of {} op(s)", answers.len() - failed.len(), ops.len())];
    if !failed.is_empty() {
        let shown: Vec<String> = failed
            .iter()
            .take(3)
            .map(|a| {
                let tool = a
                    .get("tool")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                    .unwrap_or("?");
                let message = a
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                format!(
                    "ops[{}] ({tool}): {message}",
                    a.get("op").cloned().unwrap_or(Value::Null)
                )
            })
            .collect();
        let more = if failed.len() > 3 {
            format!("; and {} more", failed.len() - 3)
        } else {
            String::new()
        };
        said.push(format!("{} failed: {}{more}", failed.len(), shown.join("; ")));
    }
    let mut data = Map::new();
    data.insert(
        "ops".into(),
        Value::Array(answers.iter().map(|(a, _, _)| Value::Object(a.clone())).collect()),
    );
    if !left.is_empty() {
        let thousands = thousands(cap);
        let timeout = seconds(timeout);
        let why = |w: Left| match w {
            Left::Budget => format!("over the reply's {thousands}-character budget"),
            Left::Deadline => format!("not run: past the {timeout} s deadline"),
        };
        data.insert(
            "not_returned".into(),
            Value::Array(left.iter().map(|(k, w)| json!({"op": k, "why": why(*w)})).collect()),
        );
        let resend: Vec<Value> = left.iter().filter_map(|(k, _)| ops.get(*k).cloned()).collect();
        data.insert(
            "resend".into(),
            json!({"tool": READ_BATCH, "arguments": {"ops": resend}}),
        );
        let budget = left.iter().filter(|(_, w)| *w == Left::Budget).count();
        let late = left.len() - budget;
        let mut parts = Vec::new();
        if budget > 0 {
            parts.push(format!("{budget} did not fit the {thousands}-character reply"));
        }
        if late > 0 {
            parts.push(format!("{late} not run before the {timeout} s deadline"));
        }
        said.push(format!(
            "Not returned: {}; send data.resend for them",
            parts.join(" and ")
        ));
    }
    let mut done = Done::new(said.join(". "));
    done.data = Some(Value::Object(data));
    done
}

/// A deadline in seconds as Python's `{:g}` writes it (`120`, `0.5`).
pub(crate) fn seconds(timeout: Duration) -> String {
    let secs = timeout.as_secs_f64();
    if secs.fract() == 0.0 {
        format!("{}", timeout.as_secs())
    } else {
        format!("{secs}")
    }
}

/// Whether a batch that has run for `elapsed` is past its deadline `timeout` (a deadline of
/// 0 s has passed as soon as the batch begins).
pub(crate) fn passed(elapsed: Duration, timeout: Duration) -> bool {
    elapsed > timeout || timeout.is_zero()
}

/// `n` with thousands separated by commas (Python's `{n:,}`).
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
