- `check` on a document takes `contrast` (a ratio; 4.5 is WCAG's), which a deck's check already took.
  - It lists text below that ratio with what is behind it under `layout`: one entry per paragraph, at its worst,
    lowest first, capped at 20 (`contrast_left_out`), with `contrast_note`.
  - Each entry gives the paragraph, its first words, the colour as drawn (`source`: automatic or run), what is
    behind it (`over`: highlight, run shading, paragraph shading, cell shading, text box or page) and the ratio.
    Large text (18 pt, 14 pt bold) is held to two thirds of the ratio. Text over a drawing behind the text is
    listed last, behind `unknown`.
  - Before, `contrast` was refused as a deck's argument.
- Page renders draw automatic text as Word does: white on a dark run or paragraph shading too, and on a highlight
  over a dark shading; a text box's fill and a cell's shading turn it white by Word's measured rule.
