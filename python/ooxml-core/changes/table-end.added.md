- `ppt_edit_table`'s `fit_rows` takes `end`, the y on the slide where the table's last row ends:
  `{"target": "256.7", "action": "fit_rows", "end": 420}`. The header keeps its text's height, the other rows are alike where
  their texts allow it. Text that does not fit gets smaller by half points, all of it by as much and as little as it must: never
  below `deck_format(min_text_size=...)` for tables (8 pt without one), and never larger than it was. The reply gives the heights,
  the end and what became of the text, and where even the smallest is too tall by how much, and which cell to shorten. With
  `targets`, tables side by side get the same rows and one text size.
- `check` no longer names rows made alike on purpose in `row_slack`.
