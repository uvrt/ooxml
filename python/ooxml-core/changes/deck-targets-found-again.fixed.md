- Fixed: more deck edits, prepared again after another writer changed the deck, worked on what the call had read.
  This could write to a slide, layout or chart that was gone, or fail with an `internal` error after drawing ids.
  Each now finds its target again every time it is prepared, before it draws an id. Where the target is gone, the
  call is refused as `not_found` with nothing drawn. This covers `ppt_manage_slides` `set_layout` and `import`,
  `ppt_add_slide`, `ppt_draft_slides`, `ppt_add_table` (with `continue` too), `edit_chart` (`add` and edits),
  `edit_smartart`, `ppt_set_theme` and `ppt_follow_sample`. It also covers `ppt_edit_master`'s `set_prompt`,
  `add_placeholder` and layout actions.
- Fixed: a place in the slide list (`at`, `to`) that the list no longer reaches is refused as `invalid_arguments`
  before an id is drawn. Before, it failed after the draw.
- Fixed: `ppt_edit_master` `delete_layout` checks again which slides use the layout. A slide another writer put
  on it meanwhile now moves with the others to `reassign_to`, or the delete is refused. Before, the layout was
  deleted from under that slide.
- Fixed: `ppt_set_theme` maps `bg1`, `tx1`, `bg2` and `tx2` through the master's colour map as the deck has it
  when the step is made.
- Fixed: `ppt_manage_slides` `import` now draws the new slide's id after the slide is copied, as pptx-agent 0.1
  does. A slide that cannot be copied is refused with nothing drawn.
- Fixed: speaker notes of a slide another writer deleted (`ppt_set_text`, `ppt_format_text`) and
  `delete_empty_placeholders` on such a slide are refused as `not_found`, not as an `internal` error.
