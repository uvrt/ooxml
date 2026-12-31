- **A new shape follows the template's own look for new shapes.** Where the deck's theme defines how a new shape, text box or line looks
  (PowerPoint's "Set as Default Shape", "Text Box" or "Line"), `ppt_add_shape`, `ppt_add_connector`, `ppt_tiles` without `like` and the text
  boxes of `ppt_draft_slides` start from it: fill, outline, effects, insets, anchor and text format, as PowerPoint for Windows does. What a
  call states goes over it, piece by piece, and the box keeps the size the call gives. Before, only the text's size and font were followed.
  Decks whose theme defines nothing get the shapes they got, but for the next.
- **A new connector or line in a deck whose theme defines no line look is the theme's thin line without an effect**, as PowerPoint for Windows
  draws it (it was the theme's second line, with its first effect). An arc, brace or bracket with a fill keeps the line's look.
