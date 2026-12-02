- Taking in another editor's version (a co-authoring refresh) no longer fails with `Entangled` when what it changes
  grows while it is prepared (a part it then takes whole). The second round of take-backs now counts the first
  round's as its own, so a step whose undo cannot be moved past them is taken back exactly. Before, that step's
  take-back was refused and the refresh failed.
