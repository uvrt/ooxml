- A new slide's placeholders can be addressed in the batch that makes it: `$page/title`,
  `$page/2` or `$page/Content Placeholder 3` -- read as a type, then an idx, then a name -- and
  `$page.2` for a shape id. None or several of that word is `not_found`, listing the slide's
  placeholders. `ppt_add_slide`'s reply gives `idx` and `name` also where a type repeats.
