//! Owns: the addresses a deck's call sends and answers with, against those given here that
//! name another editor's since their version came in (`ooxml_slides::given`): a changing
//! call's refused with both named ([`Addressed::of`], where every address a tool declares
//! passes; [`in_flight`], for their version landing while the call runs; [`in_text`], for a
//! slide named in a text; [`named`], for an undo's scope), a reading call's read as the file has them; and a reply that names
//! one says whose it is ([`said`]).
//!
//! Must not: resolve an address on a deck, or keep one (the deck's ledger does).

use ooxml_session::each_declared;
use ooxml_slides::given::{Given, Moved, Sent};
use ooxml_tools::written::{InMarkup, Says};
use ooxml_tools::{Holding, Outcome, Refusal, Tool, ToolError, ToolResult, WayOut};
use serde_json::{Map, Value};

/// The arguments that name a layout by its address (`L12`) or its name, which no tool
/// declares as refs.
const LAYOUTS: [&str; 2] = ["layout", "reassign_to"];
/// At most this many addresses a reply is warned of.
const SAID: usize = 8;

/// A call's arguments with its addresses read.
pub(crate) struct Addressed {
    /// The arguments, each address's `!` taken off.
    pub(crate) arguments: Map<String, Value>,
    /// The addresses a changing call sent without one, each with its argument.
    pub(crate) sent: Vec<(String, String)>,
    /// What its markup's references say, the addresses among them read so too.
    pub(crate) markup: Vec<InMarkup>,
}

impl Addressed {
    /// The addresses of `tool`'s call `arguments` read against `given`; the slide an import
    /// copies against `source`, those given of the deck it is in.
    ///
    /// # Errors
    /// `ambiguous` at the argument where a changing call's address was given for something
    /// else than the file has under it, naming the address of each; `invalid_arguments` for a
    /// `!` on any other address.
    pub(crate) fn of(
        given: &Given,
        source: Option<&Given>,
        tool: &dyn Tool,
        (arguments, markup): (&Map<String, Value>, &[InMarkup]),
    ) -> Result<Addressed, ToolError> {
        let spec = tool.spec();
        let mut paths = spec.paths(Holding::Refs);
        paths.extend(LAYOUTS.map(str::to_owned));
        let mut read = Value::Object(arguments.clone());
        if arguments.get("source_doc").is_some_and(|doc| !doc.is_null()) {
            paths.retain(|path| path != "slide");
            if let (Some(source), Some(slide)) = (source, read.get_mut("slide")) {
                if let Some(address) = slide.as_str().map(|text| named(source, text, "slide")).transpose()? {
                    *slide = Value::from(address);
                }
            }
        }
        let mut sent = Vec::new();
        each_declared(&mut read, &paths, &mut |value, field| {
            let Some(text) = value.as_str() else { return Ok(()) };
            match given.sent(text) {
                Sent::Address(address) if address == text => {
                    if spec.flags.mutates {
                        sent.push((address, field.to_owned()));
                    }
                }
                Sent::Address(address) => *value = Value::from(address),
                Sent::Doubt(_) if !spec.flags.mutates => {}
                Sent::Doubt(_) => return refused(given, text, field),
                // (a layout's name, or any other text with a `!`, is no address: `Given::sent`)
                Sent::Single(address) => return Err(single(text, address, field)),
            }
            Ok(())
        })?;
        let mut markup = markup.to_vec();
        for one in &mut markup {
            if let Says::Address { address, .. } = &mut one.says {
                *address = match named(given, address, &one.field) {
                    Ok(read) => {
                        if read == *address {
                            sent.push((read.clone(), one.field.clone()));
                        }
                        read
                    }
                    Err(error) => {
                        one.says = Says::Refused(error);
                        continue;
                    }
                };
            }
        }
        Ok(Addressed {
            markup,
            arguments: match read {
                Value::Object(read) => read,
                _ => Map::new(),
            },
            sent,
        })
    }
}

/// The refusal of `text`, `address` with a `!` where it names one thing.
fn single(text: &str, address: String, field: &str) -> ToolError {
    let message = format!("{text}: {address} names one thing here: send it without !");
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(address))).at(field)
}

/// The slide `text` names at the argument `field` outside a tool's own addresses (an undo's
/// scope, the slide an import copies), its `!` taken off.
///
/// # Errors
/// As [`Addressed::of`].
pub(crate) fn named(given: &Given, text: &str, field: &str) -> Result<String, ToolError> {
    match given.sent(text) {
        Sent::Address(address) => Ok(address),
        Sent::Doubt(_) => refused(given, text, field).map(|()| text.to_owned()),
        Sent::Single(address) => Err(single(text, address, field)),
    }
}

/// Refuse `text`, an address sent at the argument `field`, where it was given for something
/// else than the file has under it.
fn refused(given: &Given, text: &str, field: &str) -> Result<(), ToolError> {
    let Sent::Doubt(doubt) = given.sent(text) else {
        return Ok(());
    };
    let message = doubt.message();
    let way_out = WayOut::names(doubt.ours.into_iter().chain([doubt.theirs.clone()]))
        .unwrap_or_else(|| WayOut::one(Value::from(doubt.theirs)));
    Err(ToolError::refusal(Refusal::Ambiguous, message, way_out).at(field))
}

/// Refuse a call that sent the addresses `sent`, each naming what it was given for at the
/// version the call read, where one names another's at the version its edit runs on (`given`).
pub(crate) fn in_flight(given: &Given, sent: &[(String, String)]) -> Result<(), ToolError> {
    if given.is_empty() {
        return Ok(());
    }
    sent.iter().try_for_each(|(text, field)| refused(given, text, field))
}

/// The slide `name` a text names (`{{slide:s:259}}`), as [`Addressed::of`] reads an address.
pub(crate) fn in_text(given: &Given, name: &str) -> Result<String, ToolError> {
    match given.sent(name) {
        Sent::Address(address) => Ok(address),
        Sent::Doubt(_) => refused(given, name, "text").map(|()| name.to_owned()),
        // (the slide's own refusal says what a slide reference is)
        Sent::Single(_) => Ok(name.to_owned()),
    }
}

/// `result` with whose it is said of each address in it that names another editor's now, and
/// each ref it defines on theirs kept as the address that reaches it.
pub(crate) fn said(given: &Given, result: &mut ToolResult) {
    if given.is_empty() || result.is_error() {
        return;
    }
    let text = ooxml_tools::compact(&Value::Object(result.to_json()));
    let named = given.named_in(&text);
    let more = named.len().saturating_sub(SAID);
    result
        .warnings
        .extend(named.iter().take(SAID).map(|(was, moved)| whose(was, moved)));
    if more > 0 {
        result.warnings.push(format!(
            "{more} more addresses here name another editor's: a change of one says so"
        ));
    }
    if let Outcome::Done(done) = &mut result.outcome {
        for (_, address) in done.refs.iter_mut().chain(&mut done.offered) {
            *address = given.theirs(address);
        }
    }
}

/// That the address `was` names another editor's, and how a change is sent there.
fn whose(was: &str, moved: &Moved) -> String {
    let by = &moved.by;
    let first = match &moved.now {
        Some(now) => format!("what it was given for is {now} now"),
        None => "what it was given for is gone".to_owned(),
    };
    let on = if was.contains('.') {
        String::new()
    } else {
        format!(", and {}!.2 for a shape on it", was.strip_prefix("s:").unwrap_or(was))
    };
    format!("{was} is {by}'s here ({first}): to change it send {was}!{on}")
}
