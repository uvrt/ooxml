The slide painter, Phase 4 R3a-2:
- picture bullets are drawn from their image;
- a `wordArtVert` body is painted stacked upright, as PowerPoint draws it;
- an SVG can be marked for an editor and split into parts that can be cached;
- a slide's PNG is drawn with the pptx2svg-fonts bundle, and its pictures are converted to sRGB through their ICC profile;
- the rasteriser reads each font file it is handed once.

No tool calls the painter yet.
