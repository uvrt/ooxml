- `{{slide:s:262}}` (or `{{slide:$intro}}`) in a deck's text writes that slide's number, as 0.1 writes it, and the
  number is kept current as slides are added, duplicated, moved and deleted, in the same undo step; the call's
  checks list what was renumbered (`slide_numbers`) and `check` lists a number whose slide is gone
  (`missing_slides`). A save of a deck holding such numbers is not supported yet.
