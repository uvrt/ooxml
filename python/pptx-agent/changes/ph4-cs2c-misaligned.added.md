- `check` on a deck now reports shapes that nearly line up with a sibling (`misaligned`).
  - What counts: an edge or centre that is off its siblings' shared line by more than 0.05 pt and at most 8 pt.
  - Siblings are neighbours under one parent and one container: side by side in a row, or stacked in a column.
    A container is never compared with what it holds.
    Two placeholders that both stand where their layout puts them are skipped (the template's geometry).
  - Each shape is reported once per axis.
  - It is advisory: it adds the summary clause "N shape(s) nearly aligned" and is not counted as a problem.
  - Why: without it, a check said "no issues" for a card shifted a few points, so the agent ignored the
    misalignment it could see in the render.
