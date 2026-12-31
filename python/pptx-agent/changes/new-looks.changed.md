- **A new shape follows the template's own look for new shapes.** Where the deck's theme defines how a new shape, text box or line looks
  (PowerPoint's "Set as Default Shape", "Text Box" or "Line"), `ppt_add_shape`, `ppt_add_connector`, `ppt_tiles` without `like` and the text
  boxes of `ppt_draft_slides` start from it: fill, outline, effects, insets, anchor and text format, as PowerPoint for Windows does. What a
  call states goes over it, piece by piece, and the box keeps the size the call gives. Before, only the text's size and font were followed.
  Decks whose theme defines nothing get the shapes they got, but for the next.
- **New lines and connectors are thinner in a deck whose theme defines no look for them**: the theme's first line and no effect, as in
  PowerPoint for Windows, where they had its second line and first effect. For a heavier line, give its width in the call
  (`line: {"width": 1.5}`). An arc, brace or bracket with a fill keeps the line's look.
- `ppt_add_connector` and `ppt_add_shape` warn when the template's default line is one that is not drawn and the call gives no colour.
