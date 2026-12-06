- `ppt_manage_slides delete_empty_placeholders` on a deck deletes a slide's empty placeholders in one step, keeping
  an empty title and a placeholder that draws a fill or an outline, and says what it kept; the slide is checked
  even when nothing was deleted.
- `ppt_add_table` with `continue` places a table over as many slides as it takes, as 0.1 does: each new slide
  right after the one before, on the same layout, with its title, the header row repeated on each page.
