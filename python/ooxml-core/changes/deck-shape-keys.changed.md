- Writers of different shapes on one slide no longer wait for each other. A deck's slide, layout and master parts
  are now keyed by shape: a change is stored as patches of the shapes it touched. A plain `ppt_set_text` and an
  `ppt_edit_table` `set_cells` depend only on the shapes they edit, and on the layout, master and theme their fit
  inherits from. Such a commit is moved past one on another shape, where before it was prepared again. Undo takes
  a writer's step on one shape from under another writer's step on another shape of the slide. Before, that undo
  was refused as entangled. A part a step patched and its undo took back is put back as it was, so a part as
  opened still saves its own bytes.
- Fixed: `ppt_manage_slides` `duplicate` now depends on the slide it copies, its relationships and its notes. A
  change of that slide committed meanwhile is no longer lost from the copy. The text fit of `ppt_set_text` and
  `ppt_edit_table` now depends on the slide's layout, master and theme.
- Fixed: a `ppt_manage_slides` `duplicate` or `move`, an `ppt_edit_table` call or an `ppt_add_shape` call,
  prepared again after another writer took its slide, table or host out (or moved the table), found it as it was
  when the call read the deck. It now finds it again each time it is prepared, before it draws an id. Where it is
  gone the call is refused as `not_found` with nothing drawn, where before it was an `internal` error that kept the
  slide or shape id it had drawn.
