- New parts in a package as ooxml-edit adds them (`ooxml_opc::write`: a free part name, an `Override`,
  a relationship reused or the next `rIdN`, each indented like its siblings); a deck's new parts in one
  home (`ooxml_slides::new_parts`: a notes page, with the notes master and a theme copy where the deck
  has none, byte for byte as pptx-agent 0.1 writes them); a paragraph cut into runs
  (`ooxml_drawingml::text_edit::resegment`); a resolved paragraph's size by its level
  (`ooxml_slides_layout::text::ResolvedParagraph::default_size`). The deck text tools write and format
  speaker notes and take a text spec.
