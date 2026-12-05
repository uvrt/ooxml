- Blurred shadows and other blurs of a shape's alpha alone render faster: resvg (vendored, patched) blurs only the
  alpha channel where the colour is not read, so a drop shadow or a `SourceAlpha` blur does a quarter of the work.
  The output is unchanged, equal pixel for pixel over the corpus.
