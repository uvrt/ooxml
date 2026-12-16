- A step taken back from under later ones (`undo_step`) leaves the later steps' states with the ids those steps first
  drew: a Word paragraph is no longer renamed, nor its textId repeated, by a later undo or redo that publishes one of
  those states.
