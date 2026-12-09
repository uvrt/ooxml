- A file saved as another kind of its format -- a deck saved as a template or the other way round, a workbook saved as
  `.xltx` or made from a template -- writes `[Content_Types].xml` with Office's declaration
  (`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` and CR LF), as ooxml-edit's `content_types_with` wrote it,
  in place of the generic writer's single-quoted one. Word's saves wrote it so already and are unchanged.
