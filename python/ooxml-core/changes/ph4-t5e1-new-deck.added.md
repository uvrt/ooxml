- The Rust core serves `new_document` for decks (blank, or from a template: `ooxml_slides::new_deck`, the 16:9 parts
  in `crates/ooxml-slides/data/blank`, another size laid out by `ooxml_slides::slide_size`) and `set_properties` on a
  deck (`ooxml_slides::properties`), written as 0.1 writes them. A format may word `new_document`'s reply itself
  (`FormatDoc::made`); Word and workbooks keep the host's.
