- Fixed: `edit_chart` `set_legend` on a chart whose legend is shown now moves it to the position asked
  (`c:legendPos`), keeping the rest of the legend. Before, as in pptx-agent and docx-agent 0.1, the legend stayed
  where it was while the reply said the chart changed.
- Fixed: an `edit_chart` action that finds the chart as asked already (the same legend position, title, values,
  labels, look) makes no version and says so: `changed` is empty, the summary starts "Nothing to change" and a
  warning says nothing was changed. Before, the reply named the chart as changed.
