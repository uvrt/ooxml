- An undo writes what its changes write on every path (`undo_step` with the head still the step's version, and a
  co-authoring take-back, wrote only the step's keys). Word keys a deleted block put back with the blocks beside it,
  as it keys an insertion, so a transaction prepared before the undo that read which block follows another is prepared
  again rather than committed by rebase on what it read.
