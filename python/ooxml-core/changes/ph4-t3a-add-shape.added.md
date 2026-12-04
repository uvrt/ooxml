- `ooxml_drawingml::shape_props`: a shape's `spPr` pieces written as pptx-agent 0.1 writes them, the one home for
  every format's shapes: the transform, the preset geometry with every adjustment once one is given, the fill and
  the outline (colour, width, dash, arrowheads), each where the schema puts it.
- `ooxml_slides::new_shapes`: a new autoshape (theme-styled as PowerPoint styles one) and a new text box, stamped
  with their durable id from the start, named as PowerPoint names them, added last in a slide's, layout's or
  master's shape tree.
