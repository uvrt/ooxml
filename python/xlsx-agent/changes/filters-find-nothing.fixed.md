- A filter value written with quotes round it (`"\"Access\""`) no longer finds nothing without
  a word: where no cell of its text column holds the quotes and one holds the text, it is read
  without them, and a warning and `unquoted` say so. This holds for every filter that compares
  text: `xlsx_query`, `xlsx_derive` (its `pivot_values` too), `data_query`, `data_group`, `data_distinct`, `data_join` and
  `data_search`. A dataset the data tools keep records the filter as it was applied.
- A filter that finds no rows is named in a warning, and `where_unmatched` gives a few of the
  values its column has (the least and greatest of numbers and dates).
- The filters' descriptions say that a text goes in as it is, without quotes.
