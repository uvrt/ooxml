- The Rust core serves `render` of a deck's slides: tools-slides sizes each image by its smallest drawn text
  (`ooxml_render::width`), and session-slides draws it with the host's `SlideRaster`, kept in the deck's
  `ImageStore` (ooxml-tools-shared) through the new `DeckDrawing` port on `DeckCall`.
