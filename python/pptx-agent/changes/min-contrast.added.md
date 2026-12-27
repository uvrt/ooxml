- `deck_format(min_contrast=4.5)`: every changing call now reports text it left hard to read as `contrast` in its
  checks, as it reports overflow: text it wrote and text whose background it changed, in shapes and table cells,
  once. `min_contrast_large` is what large text is held to (18 pt, or 14 pt bold); left out, two thirds of
  `min_contrast`: 3 for 4.5. `check` without `contrast`, `render`'s facts and `save_document` report against it
  too. Without the setting nothing changes.
