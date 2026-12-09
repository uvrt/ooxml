- **Charts on slides are drawn** (lane ph4-ch): a chart in a slide's graphic frame is laid out
  under PowerPoint's rules and drawn in its frame, as pptx2svg 0.3.10 drew it. It uses the theme's
  minor face, `tx1` text and the accents, and its colours come from the slide's colour map, or
  from the chart's own `c:clrMapOvr` over the master's map. A rich title is drawn as a plain text
  box is: Arial 18 pt where it states nothing. A chart line that states no width is 0.75 pt, as
  PowerPoint draws it (0.3.10 drew 1 pt). An Office 2016 chart and any other graphic frame are
  drawn as the empty frame 0.3.10 draws; before this, they and charts were left out of the slide.
