- `style_by_value` and `check` read a `$ref` of the batch in the scale's `targets`; it was skipped as a malformed
  shape id.
- `edit_chart format_series` and `format_point` give `fill` to the markers of a series that shows only markers, and
  where a line is drawn the refusal carries the call that colours it; it carried a read.
- `edit_chart format_point` writes a marker's fill and outline together and keeps the symbol and size its series
  shows, for a point that had a look of its own before too.
- `edit_chart` says so when a number given as `category` is one category's label and another's position.
