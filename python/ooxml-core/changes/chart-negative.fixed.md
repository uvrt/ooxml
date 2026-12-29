- A chart's negative values are drawn as Office draws them. A bar under the axis is white with a thin black line where the file does not say
  `c:invertIfNegative`, or says yes, for the series and for each point of its own (a file by Office 2007 or older means no by saying nothing);
  its gradient runs the other way, its pattern swaps its colours, and a colour named for it is used. The names stand beside the axis line on
  the side of the lower values, at the right of lying bars too, and take room only where they stand outside the plot. A value's label follows
  the way its bar runs.
- An axis crossed at a stated value (`c:crossesAt`) is drawn at that value, and bars and areas start from it, in charts of positive values too.
  Before, it was drawn at zero. Scatter charts still do not read the value.
- Bars in three dimensions start where their axis crosses, and the names under a plot crossed at its minimum are no longer cut off.
- A bar's label is moved in where it would pass the chart's edge, and one by the end or in the middle of a bar shorter than it starts at the
  bar's foot. This also moves labels of positive values.
- In Word documents the first and the last number under a chart of lying bars stand half outside the plot, as Word draws them. The plot of
  such a chart, of positive values too, moves by up to half a number's width.
- Turning a line back into columns (`edit_chart`, `set_series_type`) no longer leaves out `c:invertIfNegative` on the points that were
  formatted one by one. A negative one of those columns was white in Office, whatever colour it had been given.
