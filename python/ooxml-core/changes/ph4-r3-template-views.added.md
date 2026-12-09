- **`render` of a layout or master on a deck** (lane ph4-r3): `slides: ["L2", 1, "M0"]` draws each
  layout or master as its template view, as 0.1 did: what a new slide on it starts as, its own
  placeholders as dashed boxes tagged with type and idx, labelled `layout L2 'Title and Content'`,
  with 0.1's summary (`Rendered slide(s) 1, L2 (layout), M0 (master)`) and `data.template_note`.
  It is as wide as its smallest text needs unless `width` is given, as a slide is, kept in the
  store by its drawing and listed by its key in `cached`; a `sheet` tiles it as `L2 Title Only`.
  Before, it was refused `not_supported`.
