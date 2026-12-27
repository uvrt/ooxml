- A data point's own marker in a line, scatter or radar chart is drawn: its colour, line, size and
  symbol (or no marker), and the line that runs to the point in its own colour and width. Until now every
  point was drawn like its series. What a point leaves out is drawn as PowerPoint and Word draw it.
- A line, scatter or radar chart with one series and no `c:varyColors`, or with it on, is drawn with a
  theme accent for each point, as PowerPoint and Word do, where the series states no colour of its own.
  With bars beside it, it has one colour. Charts these tools create state `c:varyColors` off and look
  as before.
- A marker without a colour of its own has the theme's accent, not the colour of the series' line. A
  series' line with a colour and no width is 1.5 pt, a marker's outline 0.5 pt (both were 0.75 pt).
- The data labels of a line chart stand where their position says: above, below, left, right or on the
  marker, clear of a larger marker. Until now they were all drawn at the right of the point.
