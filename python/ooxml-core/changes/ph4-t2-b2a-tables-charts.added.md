- A table's rows' text heights from the one table layout (`ooxml_drawingml::layout::table::row_text_heights`,
  the rows laid out at height 0), measured in a slide's checks with its other facts
  (`ooxml_slides_layout::checks::row_slack`); a cell's text body and frame writers
  (`ooxml_drawingml::text_format::cell_body`, `format_cell_frame`); an axis title's own text properties in
  the chart model; PowerPoint's new-chart look (`ooxml_chart::edit::create::POWERPOINT_LOOK`). The deck
  tools write and format table cells, and their checks list row slack, chart title fonts and small
  text in tables and charts.
