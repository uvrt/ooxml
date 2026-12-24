- **Security: a picture an SVG links to is never opened as a file.** Drawing an SVG opened an image
  file of the machine that the SVG linked to, and drew it into the result. It could happen with an
  SVG from outside: placed as a picture, where its PNG copy is stored (`ppt_add_picture`,
  `ppt_set_shape`, `word_drawings`, pictures in Markdown), prepared for a model, drawn by
  docx2svg's `svg_to_png` and `outline_svg`, or held in a presentation or document whose slides or
  pages are drawn. Now no link is followed: only pictures held in the SVG are drawn, as before.
  A picture prepared from such an SVG has a note that a linked picture is not drawn.
- An SVG picture in a presentation or document is always drawn as a picture of its own. One that
  carried the mark of this library's own metafile drawings was drawn as part of the page. The
  picture in the file is not changed.
