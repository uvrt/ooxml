- `ppt_manage_slides import` copies a slide of another open deck (`source_doc`) onto this deck's layout of the same
  name, in one step: pictures shared by their bytes, charts, workbooks, diagrams and the notes page copied (the notes
  master added where the deck has none), shape names and ids kept; comments, links to the source's other slides and
  slide numbers written by reference are left behind, and the reply maps each source shape to its copy (`renamed`).
  `layout: "source"` is not served yet.
