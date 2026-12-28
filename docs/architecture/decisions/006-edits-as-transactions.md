# ADR-006: edits are optimistic transactions

**Decided.** An edit is prepared on a snapshot, records what it read, and is committed when nothing it read has changed.
Otherwise it is prepared again, and after a few conflicts it runs alone ([section 5](../README.md#5-edits-as-transactions)).

**Why.**
- With one lock per document, the slowest of 24 writers waits for 24 edits.
- A whole draft copy per writer was tried in the Python packages, and was worse under the interpreter lock.
- The part that must run alone was measured at 3 to 5 µs with 24 writers (November 2026).

**Rules out.**
- Holding a document's lock while an edit is prepared.
- An edit with effects outside its transaction: it may run more than once.
- Reading something an outcome depends on without recording it. The result would be wrong only under load.
