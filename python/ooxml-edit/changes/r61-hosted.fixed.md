- **`session.provenance(doc)` reads a deck's records on the Rust host** (round 61, r61-hosted).
  It used to return `{}` for every deck. It now gives `{shape address: record}`, both live and
  after a save and reopen, as pptx-agent 0.1's `Document.provenance()` did. Word is unchanged,
  and a workbook keeps no records (`{}`).
- **A dataset made from a hosted document can be kept with `DatasetEntry(id, dataset, doc="d1")`**
  (round 61, r61-hosted), with no `source`. The host gives it the document's kind, name and
  version, so `describe` lists it as current, not `closed`, and it goes stale when the document
  changes. It is closed once the document closes, or when `doc` names no open document.
  `session.entry(doc)` still refuses a hosted document, and its message now names this way out.
