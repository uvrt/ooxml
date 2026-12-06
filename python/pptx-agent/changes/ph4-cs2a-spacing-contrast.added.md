- `check` on a deck measures `spacing` and `contrast` as 0.1 did.
  - `spacing`: the tightest spacings below the threshold, nearest first. It measures the gaps between neighbours,
    the padding inside a filled or outlined shape, and the clearance to footers or past the layout's content area.
    Text is measured as drawn.
  - `contrast`: text below the WCAG 2 ratio with what is behind it. That is its own fill, the shapes beneath it, then
    those the layout and master draw, then the background.
  - Each lists up to 12 entries per slide and counts the rest.
