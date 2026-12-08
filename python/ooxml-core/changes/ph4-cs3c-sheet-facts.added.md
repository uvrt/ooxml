- The Rust core serves `render` with `sheet` on a deck: tools-slides tiles the slides with `ooxml_tools::tiles`
  (one width rule per tile, the slides' least; a width given held to the slide's ceiling), and the sheet is drawn and
  kept whole through `ImageStore::sheet` (ooxml-tools-shared), which Word's sheets now use too. Each deck render
  carries the check's facts of the slides drawn.
