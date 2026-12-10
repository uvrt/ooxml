- Fixed: `edit_chart` `set_legend` on a chart whose legend is shown now moves it to the position asked, as
  PowerPoint and Word move one: its position written, its layout (a manual one too) taken away, set not to overlap
  the plot, its look kept. Before, as in pptx-agent and docx-agent 0.1, the legend stayed where it was while the
  reply said the chart changed.
- Fixed: an `edit_chart` action that finds the chart as asked already (the same legend position, title, values,
  labels, look) makes no version and says so: `changed` is empty, the summary starts "Nothing to change" and a
  warning says nothing was changed. Before, the reply named the chart as changed.
