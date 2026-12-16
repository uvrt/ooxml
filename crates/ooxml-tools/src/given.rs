//! A call as given, the way out of the refusals its steps may make ([`GivenCall`]): a
//! [`TryCall`] itself, or a host's [`Given`], which keeps the arguments as their JSON text and
//! reads them back only when a refusal names them (phase 5, A3: a call's rows are not copied
//! for a way out it almost never takes).
//!
//! Owns: the trait, and [`Given`]'s text and its one reading.
//!
//! Must not: change what a way out says: [`GivenCall::call`] is the call exactly as given.

use crate::error::{TryCall, WayOut};
use serde_json::{Map, Value};
use std::sync::OnceLock;

/// A call as given, for a refusal's way out.
pub trait GivenCall: Send + Sync + std::fmt::Debug {
    /// The tool, as the host read its name.
    fn tool(&self) -> &str;

    /// The call as given.
    fn call(&self) -> TryCall;

    /// The way out that is the call as given.
    fn way_out(&self) -> WayOut {
        WayOut::call(self.call())
    }
}

impl GivenCall for TryCall {
    fn tool(&self) -> &str {
        &self.tool
    }

    fn call(&self) -> TryCall {
        self.clone()
    }
}

impl<T: GivenCall + ?Sized> GivenCall for &T {
    fn tool(&self) -> &str {
        (**self).tool()
    }

    fn call(&self) -> TryCall {
        (**self).call()
    }
}

impl<T: GivenCall + ?Sized> GivenCall for std::sync::Arc<T> {
    fn tool(&self) -> &str {
        (**self).tool()
    }

    fn call(&self) -> TryCall {
        (**self).call()
    }
}

/// A call as given, its arguments kept as their JSON text: written once (a fraction of a
/// copy's cost on a call of many rows, one allocation to free), read back into the
/// [`TryCall`] the first time a refusal names it. The text reads back as the value it was
/// written from: the order of its members kept, every float as itself, a whole number apart
/// from a float.
#[derive(Debug)]
pub struct Given {
    tool: String,
    /// The arguments as JSON text; `None`: none (arguments that were no JSON object).
    text: Option<String>,
    call: OnceLock<TryCall>,
}

impl Given {
    /// A call of `tool` with `arguments` as given (no arguments, where they are no JSON
    /// object).
    #[must_use]
    pub fn new(tool: &str, arguments: &Value) -> Given {
        match arguments {
            Value::Object(map) => Given::of_map(tool, map),
            _ => Given {
                tool: tool.to_owned(),
                text: None,
                call: OnceLock::new(),
            },
        }
    }

    /// A call of `tool` with the arguments `map`.
    #[must_use]
    pub fn of_map(tool: &str, map: &Map<String, Value>) -> Given {
        Given {
            tool: tool.to_owned(),
            text: serde_json::to_string(map).ok(),
            call: OnceLock::new(),
        }
    }

    /// A call of `tool` with its arguments' JSON `text` as the client gave it, kept as it
    /// is: it reads back as the value a reader of the text reads (phase 5, A3e).
    #[must_use]
    pub fn of_text(tool: &str, text: String) -> Given {
        Given {
            tool: tool.to_owned(),
            text: Some(text),
            call: OnceLock::new(),
        }
    }

    /// The arguments' JSON text, where kept.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The same call, its tool's name as the host read it.
    #[must_use]
    pub fn named(self, tool: String) -> Given {
        Given {
            tool,
            text: self.text,
            call: OnceLock::new(),
        }
    }

    /// The arguments as given.
    #[must_use]
    pub fn arguments(&self) -> &Map<String, Value> {
        &self.made().arguments
    }

    /// The call as given, read from the text the first time.
    fn made(&self) -> &TryCall {
        self.call.get_or_init(|| TryCall {
            tool: self.tool.clone(),
            // (the text was written from a map: it reads back)
            arguments: self
                .text
                .as_deref()
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or_default(),
            fill: Vec::new(),
        })
    }
}

impl GivenCall for Given {
    fn tool(&self) -> &str {
        &self.tool
    }

    fn call(&self) -> TryCall {
        self.made().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{Given, GivenCall};
    use serde_json::{json, Value};

    /// The call read back from its text is the call as given: member order, floats (ties,
    /// tiny, huge, -0.0), whole numbers apart from floats, escapes and non-ASCII text.
    #[test]
    fn the_call_reads_back_as_given() {
        let arguments = json!({
            "z": 1, "a": 1.0, "m": -0.0, "f": [0.1, 1e-300, f64::MAX, 860_439_047_531_113.2, 5e-324],
            "i": [-3, 18_446_744_073_709_551_615_u64, -9_223_372_036_854_775_808_i64],
            "t": "Kunde \"1\" — ü\n\u{1}\u{2028}", "o": {"b": null, "a": [true, false, {}]}
        });
        let given = Given::new("xlsx_write_table", &arguments);
        let call = given.call();
        assert_eq!(call.tool, "xlsx_write_table");
        assert_eq!(Value::Object(call.arguments.clone()), arguments);
        assert_eq!(
            serde_json::to_string(&call.arguments).unwrap_or_default(),
            arguments.to_string()
        );
        let m = &call.arguments["m"];
        assert!(m.as_f64().is_some_and(|m| m.is_sign_negative() && m == 0.0));
        assert!(call.arguments["a"].is_f64() && call.arguments["z"].is_u64());
        // arguments that are no object: none
        let text = Given::new("x", &json!("not json")).named("y".into());
        assert_eq!((text.tool(), text.arguments().len()), ("y", 0));
    }
}
