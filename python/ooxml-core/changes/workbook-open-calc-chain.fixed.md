- A workbook's open no longer reads its calculation chain for the structure baseline, which checks no sheet's
  cells; the save gate streams the chain once per workbook (again when an edit writes it) instead of building it
  as a tree. Same issues.
