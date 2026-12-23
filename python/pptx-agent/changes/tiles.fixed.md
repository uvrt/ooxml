- `style_by_value` and `check` with a target such as `{{d:x/*/score}}` read a value that is only
  part of its shape's text (a name, then its score) as that value; the whole text was read, and
  no step matched. A shape holding two values the targets name is skipped with the reason, and
  so is one under `"show": "label"`, whose label would replace the whole text.
