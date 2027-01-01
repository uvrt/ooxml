//! Owns: the references in a call's arguments of markup (`Holding::MarkupFacts`: an SVG's text),
//! which stay as the call gave them: each found in the raw markup, qualified and resolved once,
//! and handed to the tool with what it says ([`InMarkup`]), which puts the value in where it has
//! read the markup. One refused is handed over as such: it may stand where the tool reads no text.
//! And the shapes an `href` in it names ([`named`]), each with its address.
//!
//! Must not: read markup beyond the entities in a reference (the tool does).

use crate::own_refs::OwnRefs;
use crate::values::{push, walk, written_of};
use ooxml_session::facts::{expand, fact, qualify_text, FactEnv};
use ooxml_session::sources::CallSources;
use ooxml_session::RefTable;
use ooxml_tools::references::found;
use ooxml_tools::written::{InMarkup, Says};
use ooxml_tools::{Failure, GivenCall, ToolError};
use ooxml_xml::escape::unescape;
use serde_json::{Map, Value};

/// How many different references the markup of a call may have: that of many texts.
const MOST: usize = 200;

/// A reference in markup before it is resolved.
pub(crate) struct Asked {
    field: String,
    code: String,
    /// It with its address qualified with its document, or that refused.
    qualified: Result<String, ToolError>,
}

/// The references in the markup at `paths` of `arguments`, each once, the documents they name
/// noted in `held`.
///
/// # Errors
/// `limit`: more of them than [`MOST`].
pub(crate) fn asked(
    call: &CallSources<'_>,
    arguments: &Value,
    paths: &[String],
    (known, own): (&[String], &[String]),
    held: &mut Vec<String>,
) -> Result<Vec<Asked>, ToolError> {
    let mut out: Vec<Asked> = Vec::new();
    for path in paths {
        walk(arguments, path, &mut |text, field| {
            if !text.contains("{{") {
                return Ok(text.to_owned());
            }
            let chars: Vec<char> = text.chars().collect();
            // (one with a tag in it is in no text of its own)
            for reference in found(&chars).into_iter().filter(|r| !r.inside.contains('<')) {
                let raw = chars.get(reference.start..reference.end).unwrap_or_default();
                let code = unescape(&raw.iter().collect::<String>());
                if out.iter().any(|a| a.field == field && a.code == code) {
                    continue;
                }
                if out.len() == MOST {
                    let message = format!("more than {MOST} different references in {field}");
                    let refused = ToolError::failure(Failure::Limit, message).with_detail("limit", Value::from(MOST));
                    return Err(refused.at(field));
                }
                let qualified = qualify_text(&code, known, own, |address| {
                    Ok(match call.qualify(address, field, true)? {
                        Some((document, written)) => {
                            push(held, document);
                            written
                        }
                        None => address.to_owned(),
                    })
                });
                out.push(Asked {
                    field: field.to_owned(),
                    code,
                    qualified,
                });
            }
            Ok(text.to_owned())
        })?;
    }
    Ok(out)
}

/// What each `href` in the markup at `paths` of `arguments` names that is a ref (`$gaps`, resolved with the
/// refs of `own` and `table` in the document `doc`: its address, and what is to be said of how it was read) or
/// an address (`256.7`), each once; one after the first [`MOST`] is refused where the tool reads it.
pub(crate) fn named(
    arguments: &Map<String, Value>,
    paths: &[String],
    (own, doc, table): (Option<OwnRefs<'_>>, Option<&str>, Option<&RefTable>),
    retry: &dyn GivenCall,
) -> Vec<InMarkup> {
    let mut out: Vec<InMarkup> = Vec::new();
    for path in paths {
        let Some(Value::String(text)) = arguments.get(path) else {
            continue;
        };
        for code in hrefs(text) {
            if out.iter().any(|m| m.field == *path && m.code == code) {
                continue;
            }
            let read = match own.zip(doc) {
                _ if out.len() >= MOST => {
                    let message = format!("more than {MOST} different shapes named in {path}");
                    let refused = ToolError::failure(Failure::Limit, message);
                    Err(refused.with_detail("limit", Value::from(MOST)).at(path))
                }
                Some((own, doc)) => own.refs.resolve_ref(code, doc, table, Some(path), retry),
                None => Ok((code.to_owned(), None)),
            };
            let says = match read {
                Ok((address, note)) => Says::Address { address, note },
                Err(error) => Says::Refused(error),
            };
            out.push(InMarkup {
                field: path.clone(),
                code: code.to_owned(),
                says,
            });
        }
    }
    out
}

/// The values of the `href` attributes in `text` that begin as a ref or a shape's address does.
fn hrefs(text: &str) -> impl Iterator<Item = &str> {
    let value = |after: &'_ str| -> Option<(usize, usize)> {
        let given = after.trim_start().strip_prefix('=')?.trim_start();
        let quote = given.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let inside = given.get(1..)?;
        let from = after.len() - inside.len();
        Some((from, from + inside.find(quote)?))
    };
    let named = text.split("href").skip(1);
    named.filter_map(move |piece| {
        let (from, to) = value(piece)?;
        let code = piece.get(from..to)?.trim();
        code.starts_with(|c: char| c == '$' || c.is_ascii_digit())
            .then_some(code)
    })
}

/// What each of `asked` says; ordinary braces are left out.
pub(crate) fn said(asked: Vec<Asked>, call: &CallSources<'_>, env: &FactEnv<'_>) -> Vec<InMarkup> {
    let say = |asked: Asked| {
        let Asked { field, code, qualified } = asked;
        let read = qualified.and_then(|text| {
            let (written, facts) = expand(
                &text,
                &field,
                env.known,
                Some(env.datasets),
                env.retry,
                |address, at| fact(address, at, env, call),
            )?;
            Ok(match facts.first() {
                Some(fact) => Some(Says::Value(Box::new(written_of(fact, None)))),
                None => (written != text).then_some(Says::Literal(written)),
            })
        });
        let says = read.unwrap_or_else(|error| Some(Says::Refused(error)))?;
        Some(InMarkup { field, code, says })
    };
    asked.into_iter().filter_map(say).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_href_names_a_shape_by_ref_or_address() {
        let text = "<use href='$gaps'/><use xlink:href = \"256.7\"/><use href='#own'/><use href=\"$gaps\"/><image \
                    href='pic1'/><use href='$open";
        assert_eq!(hrefs(text).collect::<Vec<_>>(), ["$gaps", "256.7", "$gaps"]);
    }
}
