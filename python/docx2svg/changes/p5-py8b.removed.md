- `docx2svg.png.drawing_plan` and `docx2svg.png.DrawingPlan` are removed (phase 5, Python inventory PR 8). Nothing in docx2svg called them since text as outlines moved into the Rust core: `svg_to_png` and `outline_svg` plan the passes themselves.
  Instead: none needed. `svg_to_png` and `outline_svg` draw a text whose face shares its name with another one in the right pass on their own.
