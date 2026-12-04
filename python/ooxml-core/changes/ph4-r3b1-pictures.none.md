The slide painter, Phase 4 R3b-1:
- pictures are drawn, with their SVG original preferred, their crop, stretch, tiling, effects, picture effects, geometry and outline;
- picture fills are drawn on shapes, groups and backgrounds;
- a metafile picture is drawn from its records, as Windows PowerPoint draws it, else from the bitmap preview it carries, else as a grey box;
- an embedded object is drawn as its preview picture;
- a stacked `wordArtVert` body is placed across its box by its anchor, as PowerPoint was measured to place it;
- a slide's PNG writes metafile pictures inline (the code Word's PNG uses, now shared) and sizes SVG pictures in pixels before drawing them.

No tool calls the painter yet.
