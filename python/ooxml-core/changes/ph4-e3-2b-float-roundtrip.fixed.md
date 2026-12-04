- A number in a tool's arguments, or in a dataset the application keeps, reads as the number written: JSON
  text is read with `serde_json`'s `float_roundtrip`, so a float's shortest text (`0.09930555555555555`)
  is no longer read one unit in the last place off.
