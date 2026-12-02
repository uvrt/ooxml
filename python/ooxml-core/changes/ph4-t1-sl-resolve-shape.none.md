The deck resolver (Phase 4 T1, `ooxml-slides-layout`) resolves any shape by its address on a slide, layout,
master or notes page, hidden or not, and tags each resolved run property with the layer it came from. Two
inheritance rules follow PowerPoint (measured): a slide placeholder no layout placeholder matches takes its text
styles from the master placeholder of its type, and a placeholder without a `p:style` takes its layout's or
master's. Nothing the module exposes to Python uses the new entry yet.
