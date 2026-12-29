- `ppt_set_text` says what it changed. An item whose text is there already is no longer listed in `changed` nor counted: "Set the text of 2
  target(s); 6 already had what was given", with those six under `unchanged`. Where all are so, the call succeeds, says that nothing changed
  and makes no version and no undo step; the slide is checked all the same. `ppt_set_shape` and `ppt_format_text` said so before.
