- `edit_chart` (`text`, `labels`, a rename's `text`) and `set_properties` (`title`, `subject`)
  fill in a reference to a value (`{{d:x/#1/y}}`), as the text tools do. Until now the code
  itself was written. A reference that names no value is refused; `\{{` writes the braces as text.
