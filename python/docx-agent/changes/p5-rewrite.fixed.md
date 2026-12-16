- Taking back an older step (`undo_step`) under later steps no longer renames the later steps' paragraphs in the history.
  The states the history keeps for those later steps were rebuilt with their paragraph and text ids drawn anew. A
  later exact undo of the newest step then published one of them: a paragraph came back under a new id, or after an
  undo and a redo one textId stood in the document twice. Each step now keeps the ids it first drew, so a paragraph
  keeps its identity across any undo.
