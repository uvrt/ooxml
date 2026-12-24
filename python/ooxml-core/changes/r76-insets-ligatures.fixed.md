- Text on a slide has its letters apart, as PowerPoint draws them: `ti`, `fi` and `ffl` were drawn
  as one glyph in fonts that have one (Calibri's `ti` and `tti`). Each `<text>` of a slide's SVG
  says so (`style="font-variant-ligatures:none"`), so a browser shows the same. Arabic, Indic, Thai
  and other scripts whose letters join keep their forms.
- Text centred in a shape or a table cell is centred between its insets, as in PowerPoint; it stood
  in the middle of the whole shape. Insets that cross leave the text at their middle, also in what
  `check` says of it.
- A PNG obeys `font-variant-ligatures` where an SVG's style states it, as browsers do: in a picture
  of a deck or a document, or an SVG the application gives.
