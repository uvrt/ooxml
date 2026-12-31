- A reference to a value (`{{d:x/#1/y}}`) works in the text of a drawing (`ppt_add_svg`), in the title, body and notes of
  `ppt_add_slide`, and in alternative texts, table headers, comments, footers and a copied slide's notes. In a drawing the
  value is put in before the text is measured and stays linked to its text box; characters such as `&` and `<` in it are
  text. A reference in an attribute or a style that is read is refused, with what to do instead.
- `checks` and `check` list a reference that is still text on a slide, in a table or in the notes: `unresolved_references`,
  each with its place and its code.
- A reference in the Markdown of `ppt_draft_slides` is filled in: titles, lists, tables, notes and a picture's alternative
  text. The value is text whatever it holds, a new line in it a line break, and each shape and table cell keeps its
  source. Codes that name no value are refused in one reply, with nothing made; so is a code in the address of a link or
  a picture.
- `edit_chart` (`text`, `labels`, a rename's `text`), `edit_smartart` (`text`) and `set_properties` (`title`) take
  references.
