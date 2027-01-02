- **A new table takes the deck's default text size**: after `ppt_set_theme(default_text={"size": 12})`, or in a template whose own default text box
  states a size, a table of `ppt_add_table` without `size` and one of `ppt_draft_slides` has its text at that size, empty cells too, so what is
  typed there later is as large. The reply says so. A deck without such a default is as before, and a table that is there or copied keeps its size.
