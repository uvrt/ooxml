- Taking in another editor's version takes this session's steps back strictly newest first. Before, a step taken
  back exactly (to its own "before") could bring back an older step that had just been handed back. The version
  that step's hand-back made then held content it shouldn't, and that version's write stamps missed the change, so
  an edit prepared on it could commit over it without a conflict. The take-backs are now worked out first and
  published together with the other editor's version.
- An undo or redo asked for while another editor's version is being taken in now waits for it instead of running
  between its take-backs. Asked for from inside the take-in itself, it is refused (`InReceive`).
