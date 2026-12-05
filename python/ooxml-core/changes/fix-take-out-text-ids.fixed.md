- `Store::undo_step` under later steps: the later states it rewrites draw from the document's ledger as it stands, so a
  later take-out restoring one never repeats an id the document holds (a Word textId, say).
