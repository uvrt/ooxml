- An undo of one step under later ones (`undo` with a step) no longer gives two paragraphs the same `w14:textId`.
  The later steps' states it rewrites drew their textIds again from the ledger as it was before the step, so a later
  undo restoring one of those states could repeat a textId the document already held. They now draw from the
  document's ledger as it stands.
