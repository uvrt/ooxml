- `word_find_asset` takes several searches in one call: `queries`, at most 12, each answered under its own
  query. `query` stays as it was.
- `word_find_asset` takes a `style`, such as `line` or `solid`, read from the catalogue's folder names, or from ids, file
  names and keywords. A style the catalogue does not have is said, and the search goes on without it.
- `word_find_asset` lists assets that match only some of the words after those that match all, with the words that
  matched, and counts the matches its limit left out (`more`). Words such as icon, outline or logo no longer
  have to match. An empty answer names the closest words in the catalogue.
