- Decks: `ppt_set_text` is served for a shape's text (`text`, on a slide's shape or a layout's or master's
  placeholder), as pptx-agent 0.1 answers it: the shape stamped with its id, `data.fits` for up to three
  items, and the deck's post-edit checks (`slides`, `affects`, `overflows`, `off_slide`, `collisions`,
  `near_wrap`, `within_allowance`, `empty_placeholders`, `validate`), computed in one place for every deck
  tool. `app.touched` and `app.changed_parts` name the slides, layouts and masters a call changed, with the
  slides a layout or master `affects`. Still refused as not supported (waiting): `paragraphs`, `frame`,
  notes, table cells, paragraph and run steps, `$ref` written facts, shapes with tags, and slides holding a
  table or a chart.
- A saved deck's `docProps/app.xml` is brought up to date with the slides an edit changed (titles, slide,
  notes and hidden counts, words, paragraphs), as 0.1 saves it.
