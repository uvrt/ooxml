- A character a slide's face does not have, such as an arrow (`→`) in Open Sans, no longer changes
  the face of the whole line in rendered pictures. Only that character comes from another face,
  upright and in the line's weight (slanted in an italic line), and the letters around it keep
  their own. This holds for several such characters in one line and for text from right to left,
  and does not depend on the order fonts are found on disk.
- Such a character is now drawn in the face it is measured in, at the place the measured widths
  give it. In Open Sans, in fonts of your own folders and in embedded fonts it used to be measured
  at the font's average letter width; an arrow is now one em wide, so a line that holds one can
  break or fit differently, in `check` too. Arrows, squares, triangles, circles and box lines are
  taken from Times New Roman, as PowerPoint for the Mac does; PowerPoint for Windows is not measured
  for them.
