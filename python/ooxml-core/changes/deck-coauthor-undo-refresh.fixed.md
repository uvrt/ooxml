- A caller's own undo and redo among many writers no longer depend on thread timing: an own undo taken out from under
  later steps stays redoable across new steps (as ooxml-edit keeps it; only plain ones go, in commit order), and an undo
  whose step became the newest meanwhile is a plain undo. An own redo entangled with later changes is refused as
  `entangled` ("... cannot come back: <parts> changed since the undo"), and an own undo whose step was handed back or
  whose later steps changed meanwhile no longer answers `internal`.
- A deck refresh that takes the other editor's presentation part whole keeps its slides on their own relationships: a
  slide added on one side while a comment was added on the other no longer points at `authors.xml`.
