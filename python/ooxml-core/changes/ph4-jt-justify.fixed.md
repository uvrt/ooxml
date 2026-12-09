- **Justified slide text** (lane ph4-jt): paragraphs aligned `just`, `justLow`, `dist` or `thaiDist` are drawn
  justified, as PowerPoint draws them, instead of ragged from the left. A line's spaces after its last tab share the
  extra width; a line with no space that holds East Asian text spreads it between its characters; `dist` also
  stretches the last line, its spaces up to half an em and then every gap between characters. The SVG carries
  `word-spacing` and `letter-spacing`, so its text stays whole. A body anchored `just` or `dist` stands at the
  bottom, as in PowerPoint. Thai text under `dist` and `thaiDist`, and right-to-left paragraphs, are not covered yet.
