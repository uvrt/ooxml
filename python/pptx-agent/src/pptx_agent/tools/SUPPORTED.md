# What the deck tools support

The tools in `pptx_agent.tools`, as a model sees them. Their definitions are fixed: the same
names, arguments and descriptions as pptx-agent 0.1.27's, for every provider. Each deck is held
by the Rust core; a tool runs there once it is served for decks.

## Served

| Area | Tools | Notes |
|---|---|---|
| Decks | `open_document`, `close_document`, `read_blob` | a deck (`.pptx`, `.potx`, `.pptm`, `.potm`) opened from a blob, with its slides, title and size; closed; a text blob read a page at a time |
| History | `undo` | the session's steps of the deck |
| Saving | the application's `session.save(doc)` | every part as the file stored it, byte for byte |
| Shapes from data | `ppt_tiles` | a shape per row of a dataset, new in a grid or existing (`targets`: text boxes, shapes, text placeholders, in groups and on several slides too), at most 200 |
| Shapes from a path | `ppt_add_shape` `path` | SVG path data as an editable freeform; read back by `ppt_read_slides` `geometry`; its outline is changed by making it again |
| How much text fits | `ppt_read_slides` `detail: "room"` | an estimate for shapes, table cells and columns, at a size, before writing; on slides, not on layouts and masters. After writing: `room`, `cut` and `row_changes` in the changing calls |
| Texts in the form they are written in | `ppt_read_slides` `detail: "write"` | the texts of slides, layouts, masters, shapes, groups, tables, columns, cells and notes, as `styles` and `items` of `ppt_set_text`; what an item has no word for is named (`kept`); not alternative text, charts and SmartArt |
| Shapes from an SVG | `ppt_add_svg` | basic shapes, paths, text, groups, transforms, `use`, CSS, gradients, dashes (a ring's one dash an arc), arrowheads, drop shadows and blurs (soft edges) as editable shapes; text wraps at its `inline-size`; a `g` with `display:flex` or `grid` measures and places its children, tables, charts, pictures and shapes of the slide too (`use` with their `$ref` or id; not those in groups, turned ones and connectors); an `image` names an image blob or a catalogue asset and is a picture, turned, mirrored, cropped, rounded, see-through and an SVG in the `fill`'s colour; `letter-spacing` is character spacing; `title` and `desc` are alternative text; HTML, clips, masks, patterns, other filters, word spacing and every attribute or property not read are listed; at most 1 MiB, 2,000 elements and 400 shapes |
| Angles of presets | `ppt_add_shape`, `ppt_set_shape` `adjustments` | `unit` `degrees` for the angles of arcs, pies, chords, block arcs, circular arrows and the not-equal sign; read back by `ppt_read_slides` `geometry` |
| Copies of a sample | `ppt_follow_sample` | the sample revised itself, or its revision a slide of its own: a duplicate made by `ppt_manage_slides` knows the slides it came from; for one that does not (PowerPoint's Duplicate Slide, a slide built anew), `was` names the slide the copies were made from |
| Icons in a table | `ppt_add_picture` `items` | in the middle of a cell as PowerPoint draws its row, or where `anchor` says; a merged cell is one place; it moves along with its row, column and table, and goes with them; a shape behind it (`tile`), one group with it; in a table on a slide, not on a layout or master. A shape that is there already: `ppt_arrange` `align` with `to: "$t/cell2,0"`, or `$t/row2` for several |
| Texts copies still have | `ppt_compare_slides` `texts` | a text is told by its place: that of a top-level shape by placeholder, name or position, that of a group's member by its id, so members of groups are compared on copies only; a text changed by one number or word counts as changed; a first slide changed after it was copied is compared as it is now |
| Asset catalogue | `ppt_find_asset` | with `deck_format(assets=...)` (a folder and its index): ids, names and keywords for words, several searches in one call, by style |

## Refused, with nothing changed

Every other deck tool, `new_document` of a deck, and the shared tools on a deck (`describe`,
`find_text`, `replace_text`, `render`, `check`, `save_document`, `set_properties`,
`edit_chart`, `edit_smartart`, `style_by_value`) answer `refused`: the error's
`details.not_supported` names the tool and its action (`"ppt_manage_slides move on a deck"`),
and `valid_options` lists the tools a deck is served by. A Word call that names a deck (a
copy's source, a table's `from`) is refused the same way.
