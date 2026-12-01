- A scoped undo no longer takes back or refuses over an earlier tracked edit just because that edit
  declared the root's namespaces or listed its author, and a `replace_text` of every match is tied only
  to blocks where its find is met.
