- `HostedSession.refresh` returns `renumbered`: each address of a deck this session gave that no longer
  names what it was given for (`was`), with that one's address now (`now`, `None` where it is gone). Tell
  your callers; a change sent to `was` is refused, naming both. Refs follow by themselves.
- A deck may have a `state` after a refresh (`SavedDocument.state`, `Output.state`), as a Word document has.
  Pass it to `open` with the bytes, so that the addresses stay refused in the next session.
