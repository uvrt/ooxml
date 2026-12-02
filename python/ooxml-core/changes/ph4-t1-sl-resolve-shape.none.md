The deck resolver (Phase 4 T1, `ooxml-slides-layout`) resolves any shape by its address on a slide, layout,
master or notes page, hidden or not, and tags each resolved run property with the layer it came from. Slides
resolve and draw as before; nothing the module exposes to Python uses the new entry yet.
