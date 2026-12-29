//! Owns: the registered decisions (`decisions.toml`: [`DECISIONS_FILE`], read by [`decisions`]),
//! which every comparison's known differences name.
//!
//! Must not: know what a comparison compares.

use serde_json::Value;

/// The decisions file: the user and main decisions an entry may give instead of a rule, each
/// with its reason (`python/host_goldens.py` reads the same file).
pub const DECISIONS_FILE: &str = include_str!("../decisions.toml");

/// A registered decision (one `[[decision]]` block of [`DECISIONS_FILE`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    /// Its id, the `decision` a known difference gives.
    pub id: String,
    /// Why, in one line.
    pub reason: String,
    /// Whether its entries wait for a later lane (an id that must go once nothing uses it).
    pub temporary: bool,
}

/// The decisions in `text` (the TOML subset the file uses: `[[decision]]` tables of `id`,
/// `reason` and an optional `temporary = true`).
///
/// # Errors
/// A line it cannot read, a block without an id or reason, or ids not sorted and unique.
pub fn decisions(text: &str) -> Result<Vec<Decision>, String> {
    let mut out: Vec<Decision> = Vec::new();
    for (number, line) in text.lines().enumerate().map(|(n, l)| (n + 1, l.trim())) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[decision]]" {
            out.push(Decision::default());
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {number}: not key = value"))?;
        let entry = out
            .last_mut()
            .ok_or_else(|| format!("line {number}: outside [[decision]]"))?;
        let value: Value = serde_json::from_str(value.trim()).map_err(|e| format!("line {number}: {e}"))?;
        let text = || {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("line {number}: not a string"))
        };
        match key.trim() {
            "id" => entry.id = text()?,
            "reason" => entry.reason = text()?,
            "temporary" => {
                entry.temporary = value.as_bool().ok_or_else(|| format!("line {number}: not a boolean"))?;
            }
            other => return Err(format!("line {number}: no key {other}")),
        }
    }
    if let Some(entry) = out.iter().find(|e| e.id.is_empty() || e.reason.is_empty()) {
        return Err(format!("a decision without an id or reason: {entry:?}"));
    }
    if let Some(pair) = out
        .windows(2)
        .find(|w| w.first().map(|a| &a.id) >= w.get(1).map(|b| &b.id))
    {
        return Err(format!("decisions not sorted by id, or an id twice: {pair:?}"));
    }
    Ok(out)
}
