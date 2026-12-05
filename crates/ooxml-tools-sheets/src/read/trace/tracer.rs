//! Owns: a table or dataset row traced to the rows it rests on (xlsx-agent 0.1.43's
//! `trace.Tracer` and `trace._Links`): a dataset row's source rows (`source`), the rows its
//! text names by key, `depth` steps deep (`names`), and the rows whose text names its key
//! (`lists`), each once, at most [`MAX_LINKS`] listed and the rest counted, the search stopped
//! past [`MAX_VISITS`] rows; and every row's values by address.
//!
//! Must not: read the workbook (the index has read it, and [`super::dataset`] a dataset row's
//! sources), or page a reply.

use super::index::{IndexRow, TraceIndex};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// The most links one traced row lists; the rest are counted.
const MAX_LINKS: usize = 200;
/// The most rows one trace visits while following names, past which it stops.
const MAX_VISITS: usize = 5000;

/// The keys a row's text names, each with its column, and the row they come through
/// (`None`: the traced row).
type Named = (Option<String>, Vec<(String, String)>);

/// One row a traced row rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Link {
    pub(super) row: String,
    why: &'static str,
    /// The row it comes through (`None`: the traced row).
    by: Option<String>,
    /// The column whose text holds the key.
    column: Option<String>,
    /// The traced row's columns whose values came from it (`source`).
    columns: Vec<String>,
    /// Its steps from the traced row (`names`).
    depth: usize,
}

impl Link {
    /// 0.1's `Link.as_dict`.
    pub(super) fn as_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("row".into(), Value::from(self.row.as_str()));
        out.insert("why".into(), Value::from(self.why));
        if let Some(by) = &self.by {
            out.insert("by".into(), Value::from(by.as_str()));
        }
        if let Some(column) = &self.column {
            out.insert("column".into(), Value::from(column.as_str()));
        }
        if !self.columns.is_empty() {
            out.insert(
                "columns".into(),
                self.columns.iter().map(|c| Value::from(c.as_str())).collect(),
            );
        }
        if self.why == "names" {
            out.insert("depth".into(), Value::from(self.depth));
        }
        Value::Object(out)
    }
}

/// One traced row: its address, its links in order (names by depth, then lists), and the
/// links past [`MAX_LINKS`].
#[derive(Debug, Clone)]
pub(super) struct Trace {
    pub(super) row: String,
    pub(super) links: Vec<Link>,
    pub(super) more: usize,
}

/// A trace's links as they are found.
struct Links {
    trace: Trace,
    /// The rows names reached, and the traced row.
    visited: HashSet<String>,
    seen: HashSet<(String, &'static str, Option<String>, Option<String>)>,
    found: usize,
}

impl Links {
    /// The links of the row at `address`, none found yet.
    fn of(address: &str) -> Links {
        Links {
            trace: Trace {
                row: address.to_owned(),
                links: Vec::new(),
                more: 0,
            },
            visited: HashSet::from([address.to_owned()]),
            seen: HashSet::new(),
            found: 0,
        }
    }

    /// Add `link` (once); `false` once the trace has visited [`MAX_VISITS`] rows, to stop.
    fn add(&mut self, link: Link) -> bool {
        let key = (link.row.clone(), link.why, link.by.clone(), link.column.clone());
        if !self.seen.insert(key) {
            return true;
        }
        self.found += 1;
        if self.trace.links.len() < MAX_LINKS {
            self.trace.links.push(link);
        } else {
            self.trace.more += 1;
        }
        self.found < MAX_VISITS
    }
}

/// Traces the rows of one workbook version.
pub(super) struct Tracer {
    pub(super) depth: usize,
    pub(super) index: Arc<TraceIndex>,
    /// Every row's values the traces name, by address.
    pub(super) values: Map<String, Value>,
}

impl Tracer {
    /// A table row's trace (an address the index holds).
    pub(super) fn trace_row(&mut self, address: &str) -> Trace {
        let Some(row) = self.index.row(address) else {
            return Trace {
                row: address.to_owned(),
                links: Vec::new(),
                more: 0,
            };
        };
        let (names, key) = (row.names.clone(), row.key.clone());
        self.keep(address);
        let mut links = Links::of(address);
        self.names(&mut links, vec![(None, names)]);
        self.lists(&mut links, &[(None, key)]);
        links.trace
    }

    /// A dataset row's trace (0.1's `trace_dataset_row`): `values` its values (blanks left
    /// out), `own` its key, `sources` the rows (or cells) its values came from, each with the
    /// columns whose values came from it, in the order first met. Then the names and lists
    /// of its text and of its source rows.
    pub(super) fn trace_dataset_row(
        &mut self,
        address: &str,
        values: Map<String, Value>,
        own: Option<String>,
        sources: Vec<(String, Vec<String>)>,
    ) -> Trace {
        // a dataset's list names nothing itself (0.1 held it as a tuple, which `names_in`
        // passed by): its items are named by the source rows they came from
        let texts: Map<String, Value> = values
            .iter()
            .filter(|(_, v)| !v.is_array())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let names = self.index.names_in(&texts, own.as_deref());
        if !self.values.contains_key(address) {
            self.values.insert(address.to_owned(), Value::Object(values));
        }
        let mut links = Links::of(address);
        for (found, columns) in &sources {
            links.add(Link {
                row: found.clone(),
                why: "source",
                by: None,
                column: None,
                columns: columns.clone(),
                depth: 0,
            });
            links.visited.insert(found.clone());
            self.keep(found);
        }
        let index = Arc::clone(&self.index);
        let rows: Vec<&IndexRow> = sources.iter().filter_map(|(found, _)| index.row(found)).collect();
        let mut starts: Vec<Named> = vec![(None, names)];
        starts.extend(rows.iter().map(|r| (Some(r.address.clone()), r.names.clone())));
        self.names(&mut links, starts);
        let mut owners = vec![(None, own)];
        owners.extend(rows.iter().map(|r| (Some(r.address.clone()), r.key.clone())));
        self.lists(&mut links, &owners);
        links.trace
    }

    /// The values of a source outside every table kept by its address, once.
    pub(super) fn keep_cells(&mut self, address: &str, values: impl FnOnce() -> Map<String, Value>) {
        if !self.values.contains_key(address) {
            self.values.insert(address.to_owned(), Value::Object(values()));
        }
    }

    /// The values of the row at `address` kept, once.
    fn keep(&mut self, address: &str) {
        if self.values.contains_key(address) {
            return;
        }
        if let Some(row) = self.index.row(address) {
            self.values
                .insert(address.to_owned(), Value::Object(row.values.clone()));
        }
    }

    /// The rows the starts' text names, and those they name, `depth` steps deep.
    fn names(&mut self, links: &mut Links, starts: Vec<Named>) {
        let mut frontier = starts;
        for depth in 1..=self.depth {
            let mut reached = Vec::new();
            for (by, names) in &frontier {
                for (column, key) in names {
                    let holders: Vec<String> = self.index.holding(key).map(|r| r.address.clone()).collect();
                    for address in holders {
                        if links.visited.contains(&address) {
                            continue;
                        }
                        let link = Link {
                            row: address.clone(),
                            why: "names",
                            by: by.clone(),
                            column: Some(column.clone()),
                            columns: Vec::new(),
                            depth,
                        };
                        if !links.add(link) {
                            return;
                        }
                        links.visited.insert(address.clone());
                        self.keep(&address);
                        let named = self.index.row(&address).map(|r| r.names.clone()).unwrap_or_default();
                        reached.push((Some(address), named));
                    }
                }
            }
            frontier = reached;
            if frontier.is_empty() {
                return;
            }
        }
    }

    /// The rows whose text names an owner's key.
    fn lists(&mut self, links: &mut Links, owners: &[(Option<String>, Option<String>)]) {
        let own = links.trace.row.clone();
        for (by, key) in owners {
            let Some(key) = key else { continue };
            let listing: Vec<(String, String)> = self
                .index
                .listing(key)
                .map(|(r, column)| (r.address.clone(), column.to_owned()))
                .collect();
            for (address, column) in listing {
                if address == own || Some(&address) == by.as_ref() {
                    continue;
                }
                let link = Link {
                    row: address.clone(),
                    why: "lists",
                    by: by.clone(),
                    column: Some(column),
                    columns: Vec::new(),
                    depth: 0,
                };
                if links.add(link) {
                    self.keep(&address);
                }
            }
        }
    }
}
