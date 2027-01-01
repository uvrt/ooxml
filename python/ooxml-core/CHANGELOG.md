# Changelog

ooxml-core is the Rust core of the ooxml packages (`crates/`), as the Python module
`ooxml_core`. Its version is the `crates/python` crate's.

## 0.13.30 -- v2027.01.01.1

### Fixed

- Fourteen arrows that showed as a gap or an empty box are drawn: ⟶ ⟵ ⟷ ↻ ↺ ⇑ ⇓ ⇕ ⟹ ⟸ ⟲ ⟳ ↩ ↪. On a slide they are as wide, as large and as high as
  PowerPoint for Windows draws them (slanted text keeps them upright). Maths signs and letters no bundled font had (≔ ⟨ ⟩ ⌈ ⌉ 𝑥 𝐀) are drawn too.
- On a slide, arrows, maths operators and maths letters the text's font lacks take the width PowerPoint for Windows gives them. Lines with them may
  break elsewhere.

- On a slide a word keeps its letter spacing where part of it has another colour, highlight, link, raised text or small
  capitals: two letters on either side of such a change are moved together as PowerPoint does. Such lines are up to a few points
  narrower and may break elsewhere.

- On a slide a hyphen beside a letter is no longer moved closer in Calibri, Cambria and other typefaces where PowerPoint for
  Windows does not do so, nor some other signs (the semicolon in Arial and Times New Roman). PT Sans, PT Serif, Bell MT and
  Century Schoolbook are kerned by the pairs their Windows fonts have. Lines with such pairs may break elsewhere.

## 0.13.29 -- v2027.01.01

### Added

- `check` on a deck takes `template` in `include`: what departs from its default table style and its looks.

- `ppt_set_theme` takes `default_shape`: the look new shapes get, also those a person draws in PowerPoint.

- A drawing places tables, charts and pictures the slide has already, and a table needs no box.

- `ppt_add_picture` takes `look` on an item: an icon in the colour and size one of the deck's named looks says, on a tile, or a photo with its
  line, corner and shadow.

- **A fill on which a look's text reads poorly is told**: `ppt_add_shape`, `ppt_set_shape` and `ppt_add_svg` warn, in one line for all shapes
  of the call, where the fill or gradient the call gives leaves the text in its look's colour below the application's `min_contrast`, else
  4.5:1 (large text 3:1). The look's color stays. Not where the call's `contrast` check names the shape already.

- **`ppt_set_shape` takes `look`**: one of the deck's named looks for shapes that are there, drawn by a person or older than the look. They get
  its fill, line, corner, shadow and text, and follow it from then on; what the call states goes over it, one bold word or coloured number
  stays, and `none` ends the following. `check` with `template` names it in `fix`, also for a corner.
- `ppt_set_shape` shows `flip` (`horizontal`, `vertical`, `both`, `none`) in the place of `flip_h` and `flip_v`, which it still takes.

- Shapes follow a changed look of `ppt_set_theme`'s `looks`, but for what they have of their own; `remove` drops a look.

- A shape with a look that comes from another deck takes the deck's look of that name, and a resized one keeps its corner in points.

- `ppt_add_svg` takes `look` on its elements and groups, `ppt_tiles` as an argument: one of the deck's named looks.

- `ppt_set_theme` takes `looks`: named looks for shapes, kept in the deck and listed by `describe`.

- An item of `ppt_add_shape` takes `look`, one of the deck's named looks.

- `ppt_set_theme` takes `table_style`: a table style of the deck's own, made, changed or made the default for new tables.

### Changed

- A deck's new shapes, text boxes, lines and connectors take the look its theme defines for them (`a:objectDefaults`), where a call states
  nothing else.

- `describe` of a deck gives each of its own table styles with its look in words.

### Fixed

- The AutoFilter of `xlsx_format` reads a value written with quotes round it as the filters of
  `xlsx_query` do (it hid every row), and names a filter that finds no rows.

- Text on a slide in PT Serif, PT Sans, PT Sans Narrow, PT Sans Caption, PT Serif Caption, Papyrus, Cordia New and CordiaUPC is measured with
  the widths of its own bold, italic or regular, as Windows has them, where neither your fonts nor the deck bring the typeface.
  Some had another style's widths: Papyrus was a third too narrow, bold PT Serif 7 % too narrow, its italic 4 % too wide. Lines in
  these typefaces may break elsewhere.

- A slide's picture draws each text in the font file it was laid out in, where an application's folders hold several cuts of one typographic
  family with the same weight (a regular and its Display cut): the first file drew them all.
- A supplied Display cut no longer replaces the font package's regular of that family.

- Symbols a slide's font lacks take the width PowerPoint for Windows gives them where it draws them in Cambria Math or MS Gothic: ①-⑳ and
  ❶-❿ (were a quarter to a third too narrow), ⇔ ⟶ ℃ ℉ ↻ ◆ ◇ ▸ △ and their like, and the box lines │ ┌ ┼ ━ (were half as wide). Pictures
  draw the commonest of them as large as PowerPoint does. Lines with them may break elsewhere.
- A narrow no-break space (U+202F, in French before ; : ! ? and between thousands) is 0.2 em wide on a slide in every font, as in
  PowerPoint for Windows. In Open Sans it took more than half an em, so lines broke too early.

- A filter value written with quotes round it (`"\"Access\""`) no longer finds nothing without
  a word: where no cell of its text column holds the quotes and one holds the text, it is read
  without them, and a warning and `unquoted` say so. This holds for every filter that compares
  text: `xlsx_query`, `xlsx_derive` (its `pivot_values` too), `data_query`, `data_group`, `data_distinct`, `data_join` and
  `data_search`. A dataset the data tools keep records the filter as it was applied.
- A filter that finds no rows is named in a warning, and `where_unmatched` gives a few of the
  values its column has (the least and greatest of numbers and dates).
- The filters' descriptions say that a text goes in as it is, without quotes.

- A part of a drawing (`ppt_add_svg`) whose transform flattens it, such as `scale(0 2)`, is left out and said, with what is in it. It was
  made with an outline 0 wide.

- A table that comes from another deck, imported with its slide or following a sample there, takes
  the deck's default table style instead of an id the deck does not know.

- Bold and italic text on a slide stands as high on its line as PowerPoint for Windows stands it, in the 37 typefaces whose bold
  or italic has heights of its own (NanumGothic, Cordia New, Century Gothic, Goudy Old Style), also where a line mixes them; a
  supplied or embedded typeface goes by each of its files. The upright's heights counted for all: bold NanumGothic of 40 pt stood
  3.2 pt off. No text gets higher or lower as a whole.
- Helvetica Neue on a slide is measured and drawn in Arial, as PowerPoint for Windows draws it, where neither your font folders
  nor the deck have it. It was Calibri, which is narrower: lines may break elsewhere.

- References to values in a drawing's text and in every text the deck tools write; `unresolved_references` in a deck's checks.
- References to values in the Markdown of `ppt_draft_slides`, and in the texts of `edit_chart`, `edit_smartart` and `set_properties`.

- A table that names no table style, or an unknown one, is drawn as PowerPoint for Windows draws it, a 1 pt black grid, instead of in the
  deck's default style or without lines.

- A part over the text of a table's cells is told in `collisions`, by the call that makes it so (a batch too), `check` and a save: a band
  on a table that grew past its box was never told. `other` is the first cell (`256.7/cell1,0`), `cells` how many there are.
  A line between two rows is no longer told; a text half on and half off a table still is, with the table as `other`.

- A filled shape or a picture that hides another shape's text is told in `collisions`, by the call that makes it so, `check` and a save:
  `detail` `text`, `area` of the letters hidden; one shape over more than three texts is one entry with `others`. A card under its text, a
  highlight, a frame and what an animation brings in or takes away are not told. A picture counts where its pixels are at least half opaque,
  over a table's cells and a layout's text too: a see-through logo's empty corner is no longer told there.

## 0.13.28 -- v2026.12.30.2

### Changed

- A line of a slide's chart that states no width is drawn as PowerPoint for Windows draws it: as many times the first line of
  the deck's theme as the chart's style says. In Office's newer theme an automatic series line is 3 pt (it was 1.5), an axis or
  gridline 1 pt (0.5). Charts made with our tools state their widths and stay as they were.
- The outline of a chart's plot area is drawn, and a series' line keeps a width it states without a colour.
- A line of 0 to 0.14 pt in a chart, or round a shape, is a hairline of 0.14 pt. A chart's was not drawn.

- A chart's title and its axes' titles stand, break and are cut as PowerPoint for Windows does it: a long title takes several
  lines, the plot starts under the last, and what does not fit ends in "…". They ran on past the chart on one line, or over the
  plot. The whole text is still read.
- A chart title set to stand over the plot, or put somewhere by hand, is drawn there.
- An automatic chart title is the series' name or "Chart Title" where Windows shows it, 1.2 times the chart's text and no longer
  rounded to a point. `edit_chart` can take away one that is only the series' name.

### Fixed

- In `ppt_add_svg` a text in a flex or grid group wraps at 10,000 points at most, the limit of every other length there. Its box was
  wider where its group gave it more: for a word of thousands of letters, or a `width` in percent of a very wide group.
  It is told in `overflow` and `off_slide` as before.

- Bullets and numbers stand where PowerPoint for Windows draws them. In centred and right-aligned text the bullet stands beside the
  text, not at the left of the box, and a number wider than its indent no longer runs into its text: the text begins after it,
  so its lines can break elsewhere. `check`, `fit_height` and measuring count with this too. Picture bullets have PowerPoint's size and
  keep their picture's proportions. Text centred across its box moves together with its bullets, and spaces at the end of a full line
  no longer add an empty one. Word documents look the same as before.

- Text stands at the height PowerPoint for Windows gives it in every face. Consolas, Candara, Corbel,
  Constantia, Gabriola, Poppins and about a hundred others stood up to 0.18 em too high or too low;
  Calibri, Arial, Open Sans, Aptos and Times New Roman do not move. The height a text needs is
  the same as before. Line spacing in Courier New, Papyrus and other faces that stand high in
  their line follows PowerPoint too. A font of your own (`font_dirs`) stands as its
  file says for Windows, and a picture bullet beside Arial stands where it should.

## 0.13.27 -- v2026.12.30.1

### Added

- `ppt_edit_table` has an action `fit_columns`: each column gets as wide as its widest text, so that a term stays on one
  line, and the column `rest` names takes what is left: `{"target": "256.7", "action": "fit_columns", "rest": 0}`. Where the
  table is too narrow a header breaks between two words first, then the widest columns give; a word is never cut. The reply
  tells the widths, and in `wraps` the columns whose text takes more than one line. `columns` fits some of them. Follow it with
  `fit_rows` in the same batch.

- A table a little too tall for its slide is told in `off_slide` with `fix`, the `ppt_edit_table` call that makes its last row
  end at the bottom of the content area: `{"tool": "ppt_edit_table", "target": "256.2", "action": "fit_rows", "end": 511.2}`.

### Changed

- **Dates on slides are written as PowerPoint for Windows writes them**, in pictures, in measured text and in the date `ppt_edit_master`
  `set_footer` puts in with `date: "auto"`. The short date has a year of four digits in English (US) and German: 12/30/2026 and
  30.12.2026, where it was 12/30/26 and 30.12.26. In Dutch it is 5-3-2026, not 05-03-2026, and in English (UK)
  the long date is 05 March 2026, not 5 March 2026. A time of the 24-hour kind has two digits for the
  hour in English (US) too; one of the 12-hour kind says AM or PM in English alone; March is `Mrz` in German where it is short. Until now
  these followed PowerPoint for the Mac.
- A date field whose language is `nl`, without a country, is written in Dutch (as `en`, `de` and `fr` are in theirs). A language that only the
  text box's list style states no longer counts, as in PowerPoint.

### Fixed

- Text with line breaks stands as PowerPoint for Windows draws it. A text box that does not wrap has one line for each line break, in the
  picture and in what `check`, `fit_height` and `ppt_set_text` say of it; before, all its lines were drawn and measured as one. The empty line
  after a line break at the end of a paragraph has the size of that break, and an empty paragraph that states no size
  has that of the paragraph before it, or the inherited one. And space before or after a paragraph in percent follows the line
  beside it, not the largest line of the paragraph. Word documents are laid out as before.

## 0.13.26 -- v2026.12.30

### Added

- `ppt_arrange` `align` takes a table's cell or row as `to`: `$t/cell2,0` puts a shape in the middle of the cell, `$t/row2` each of several
  in the middle of the row in its own column, or on the `edge` given. The shape is tied to its cell from then on, as an icon
  placed by `ppt_add_picture` is: it moves along with the row and goes with it. The reply names the `cells`, and what is
  `not_tied` (a table, a connector, a placeholder, a member of a group); a warning names shapes the call put on each other in one
  cell. `to` is a string now.
- `check`'s `fix` for an icon off its row is that call where it puts the icon right, so one call repairs it and ties it.
- `ppt_read_slides` `geometry` says of a tied icon which `cell` it is in.
- Icons stay tied when they are duplicated in one call with their table as separate targets, and `ppt_follow_sample` ties the icons it
  brings to a copy to the copy's own table and puts them in their rows there.

- The logger `ooxml_core.fonts` warns once about each font file in your folders that cannot be used, and says at level `INFO`, one line per
  family, which file and version each face comes from.

- An icon placed in a table's cell stays with it: it moves along when a text makes a row taller, when rows or columns are put in, taken
  out or sized, and when the table moves, whichever tool did it and in the same undo step, and it goes when its row, column or table
  is deleted. A reply says so in `checks.icons`: `moved_along`, `deleted_with_cell` (also in `removed`), or `let_go` for one that
  stood outside its cell. An icon moved by hand inside its cell keeps its distance from where the cell puts it. Where a
  writer changes the theme and icons move along, other writers can no longer undo earlier changes of those tables and icons alone.
- `check` tells the icons that stand wrong in a table (`icons`), each with the `fix` that ends it: off the place their cell gives
  them, as when a row grew in PowerPoint; larger than their cell; over its text; or left behind by a deleted row. Pictures placed by
  their box count only where three alike or more stand in one column. Icons in cells are no longer told as `misaligned`.

- `ppt_add_picture` places several pictures in one call, in `items`, and an icon in a table's cell: `target: "$t/cell2,0"` puts it
  in the middle of the row as PowerPoint draws it, or where `anchor` says. Without a `size` it is as large as the row's text, the
  same for all icons of a call. `fill` colours an SVG as it is placed, and `tile` puts a shape behind it; the two are one group, whose
  members `$name_icon` and `$name_tile` reach. A tiled icon on a card is one call too (`box` and `tile`). The definition shows
  `items` alone; the arguments of one picture are taken, and answered, as before.

- `check` names the characters the font of a text does not have (`missing_characters`), such as a word joiner (U+2060), a no-break hyphen or an
  arrow in Open Sans: each once for a font, with the place of the first, how many there are and what PowerPoint does instead, where that is
  known. East Asian text, emoji and other scripts are one entry each. It is a fact and is not counted as a problem. A changing call tells only a
  character that shows and should not, such as U+FEFF in Arial or Aptos, which PowerPoint draws as a dot.
- A `contrast` entry says how many more colors of the same text are too low (`other_colors`), so they can be changed in one go.

- `ppt_set_text` and `ppt_add_shape` take formats named once a call (`styles`) and a symbol or text repeated (`repeat`), and are never
  sent strict (see pptx-agent).

- `ppt_compare_slides` with `texts: true` tells which texts the copies of a slide still have from it, such as "Three findings in the
  north depot" on the slide about the south depot. It looks in shapes, groups, table cells, diagrams, charts, alternative texts and
  speaker notes. You name the copies; the tool knows which slide they were made from, or takes the `reference` you give. The reply lists
  copies nobody filled, texts left on some copies, and texts that are the same on every copy: those are labels, or texts nobody filled,
  so read that list. In a made-up run of five copies the whole reply took 276 tokens, where the outlines of those slides take 1,353.

- `ppt_add_svg` makes pictures: `<image href="asset:key" width="24" height="24" fill="var(--accent1)"/>` is an icon of your
  catalogue, `href="b1"` an image blob. It takes its place in rows, columns and grids like a text or a shape, so a card with
  an icon and a text is one call and one group. An SVG takes the `fill`'s colour; `preserveAspectRatio`, `opacity`, turned
  and mirrored groups and `border-radius` are PowerPoint's own crop, transparency, turn and corners. A name that is not there
  refuses the call with the nearest there are; a web address, a file and `data:` are told and the rest is made.
  `object-fit:cover` and HTML's `<img src>` are read as well.
- In `ppt_add_svg`'s reply `edges` judges a text over a photo by the photo's edge.

- `ppt_edit_table`'s `fit_rows` takes `end`, the y on the slide where the table's last row ends:
  `{"target": "256.7", "action": "fit_rows", "end": 420}`. The header keeps its text's height, the other rows are alike where
  their texts allow it. Text that does not fit gets smaller by half points, all of it by as much and as little as it must: never
  below `deck_format(min_text_size=...)` for tables (8 pt without one), and never larger than it was. The reply gives the heights,
  the end and what became of the text, and where even the smallest is too tall by how much, and which cell to shorten. With
  `targets`, tables side by side get the same rows and one text size.
- `check` no longer names rows made alike on purpose in `row_slack`.

- `ppt_read_slides` `geometry` says where a table's rows and columns are on the slide, as drawn: `row_y` and `column_x` in the
  entry's `table`, points, each with the end of the last.

- `check`, every changing call and a save tell a shape that covers or crosses a text its layout or master draws, such as a table
  over the copyright line: `{"detail": "text", "shape": "257.2", "other": "L7.5", "area", "other_box": {"x", "y", "w", "h"}}` in
  `collisions`. `other_box` is where that text is: move or shrink the shape so that it ends before it. The same text under more
  than three shapes, on one slide or on many, is one entry: `shape` is the first, `also` holds the next and `more` counts the rest.
  Not told, as meant: a picture or panel that hides the whole text and is about as large as the slide or takes a quarter of it or
  more from edge to edge, as a half-slide picture does, and a fill less than half opaque, through which the text can be read.

- `ppt_read_slides` has `detail: "write"`: texts with their formats in the form `ppt_set_text` takes (see pptx-agent).

### Changed

- A font in an application's own folder is used before the same font in the font package, before a table measured from Office and, for Word,
  before an installed copy; for measuring and drawing alike.
- `ooxml_core.word_font_folders` gives the application's folders first, as `"application"`; `ooxml_core.WordFonts` takes that location.

- `ppt_set_text` lists only the targets it changed, and names those that were so already (see pptx-agent).

- A deck's `batch` answers with what its calls did not say, and its checks tell only what they found; `detail: "full"` gives
  the whole reply as before (see pptx-agent). Documents and workbooks answer as they did.

- Text on slides is laid out in about a fifth less processor time: a body is broken into lines once, where its height took a second time. A full
  check of a deck gains most. Drawing a slide costs no more than in the last release, though its letters now stand where PowerPoint puts them.

### Fixed

- `check`'s `misaligned` no longer lists the edges of shapes that are centred on each other, such as an icon and the title beside it or a
  dot and its label. Following such an entry moved the title off the middle. In our test decks these were three of every ten entries,
  and they hid real ones: of three cards with an icon and a title, the third 2 pt low, only the offset between icon and title was told.
  Boxes of nearly the same size on one middle, such as 100 and 94 pt high, are still listed, and so is a text whose letters are not at
  the middle of its frame.
- Where one title of three or more is off its icon's middle, `misaligned` says so (`edge: middle`, `off: 2.0`) and gives the `fix` that
  puts it back. It named the top edge before, off by what the two heights differ as well.

- A chart's negative values are drawn as Office draws them. A bar under the axis is white with a thin black line where the file does not say
  `c:invertIfNegative`, or says yes, for the series and for each point of its own (a file by Office 2007 or older means no by saying nothing);
  its gradient runs the other way, its pattern swaps its colours, and a colour named for it is used. The names stand beside the axis line on
  the side of the lower values, at the right of lying bars too, and take room only where they stand outside the plot. A value's label follows
  the way its bar runs.
- An axis crossed at a stated value (`c:crossesAt`) is drawn at that value, and bars and areas start from it, in charts of positive values too.
  Before, it was drawn at zero. Scatter charts still do not read the value.
- Bars in three dimensions start where their axis crosses, and the names under a plot crossed at its minimum are no longer cut off.
- A bar's label is moved in where it would pass the chart's edge, and one by the end or in the middle of a bar shorter than it starts at the
  bar's foot. This also moves labels of positive values.
- In Word documents the first and the last number under a chart of lying bars stand half outside the plot, as Word draws them. The plot of
  such a chart, of positive values too, moves by up to half a number's width.
- Turning a line back into columns (`edit_chart`, `set_series_type`) no longer leaves out `c:invertIfNegative` on the points that were
  formatted one by one. A negative one of those columns was white in Office, whatever colour it had been given.

- `check` with `contrast` no longer reports a coloured square or a check mark as text that is hard to read. A run of symbols alone is a
  graphic, held to 3:1 instead of 4.5:1. Its entry names the symbol (`"symbol": "Wingdings F06E", "as": "■"`) and the words `beside` it,
  and alike ones on a slide are one entry (`more: 17`), so a page with 18 squares no longer fills the list. Where the symbol is all its
  shape or cell holds, there is no `beside`: there it is the message. Emoji have their own colours and are no longer weighed. The same
  holds for the `contrast` a changing call reports and for a render's facts.
- A `contrast` entry quotes the words that are hard to read. It quoted the first words of the shape, cell or chart label, whatever
  colour they had, so an orange word at the end of a black sentence was reported with the black words.

- A picture could be lost from a Word document that several writers edit at once: copied from another document that shows the same
  picture, while another change took away the only other place that showed it. The saved document then pointed at a file that was
  not in it. The copy is worked out again now.

- Pictures and charts in a deck edited here and in PowerPoint at once, when the version saved in PowerPoint came in: one shown there
  from a file taken away here had no file; one taken away here left a link to a missing file; and one shown there could silently show
  another, added here since under the same file name. Each keeps its own file now. A slide put on another layout here also stays on it
  when only something else of that slide's files changed there.

- Pictures and charts in a Word document edited here and in Word at once, when the version saved in Word came in: one shown there from a
  file taken away here had no file; one taken away here left a link to a missing file; and one shown there could silently show another,
  added here since under the same file name. Each keeps its own file now. A link added here also stays when the only other link to that
  address was taken away there.

- A slide's date, footer and number are drawn in the font, size and colour PowerPoint takes for them: after their placeholders on the layout and
  the master comes the presentation's default text style, and not the master's style for other text. Where nothing states a font they are in Arial.
  Before, a deck whose two styles differ had its slide number in another font than in PowerPoint. Reads and `check` name the same source.

- A slide's lines end where PowerPoint ends them more often. Each letter now takes a whole number of eighths of a point, as PowerPoint lays text
  out, and letters are moved closer together (kerned) only from the size the file gives, where before they were at every size. Open Sans at 9 pt
  is 0.3 % narrower than before, and small text in Calibri or Arial up to 2 % wider. Measuring, `fit_rows`, `check` and the picture follow the same
  rule, and in the picture every line starts and ends where it was measured, its letters within half a pixel. Word documents and charts are laid out as before.

- Characters that show nothing (word joiner, zero width space and joiner, soft hyphen, U+FEFF) take no room on a slide, as in PowerPoint. They were
  measured half an em wide in many fonts, so `check` reported broken words and overflows that PowerPoint does not have. A no-break hyphen is as wide
  as the hyphen and is drawn as one.

- A picture could be lost from a deck that several writers edit at once: placed, or used as a fill, from a file the deck already had,
  while another change took away the last other picture that used that file. The saved deck then pointed at a file that was not
  in it, and could need a repair. The change is worked out again now. The same for a picture recoloured while another change
  places it elsewhere. An image that another writer's picture shows by now can no longer be undone on its own by who
  brought it in.

- A picture or a link could stop working in a Word document that several writers edit at once: added in a place that already had the same
  picture or address, while another change took that one away. The new picture or link then pointed at nothing. The change is
  worked out again now, for pictures, links and links in Markdown. Such a change, undone past another editor's version, can no longer be
  redone once something else changed after the undo: the refusal says to make the change again instead.

- A line feed in a run's text (`ppt_set_text`, `ppt_add_shape`) starts a new paragraph of the same format. Until now it did so too,
  but every later paragraph got the format of the one before it, and nothing said so.

- `ppt_add_svg` leaves out a text that a flex or grid group places more than 10,000 points out, and names it in `not_made`, as
  it does any other text. It was made there, far off the slide.
- A line whose arrowhead marker has a number that is none (`refX="NaN"`) shows. It was made 0 long.

- A symbol of Wingdings, Webdings or Symbol on a slide is drawn about as large and as high as in PowerPoint where the machine lacks the font.
  The square of Wingdings at 20 pt was 13.2 pt wide in our picture, and is 11.6 as in PowerPoint; a tick, a cross or a star no longer hangs below
  the line, and arrows of Symbol are no longer half as long. This holds for runs and list markers, in text boxes, tables, charts and SmartArt.
  A symbol whose stand-in has another shape keeps that shape. In a browser symbols keep the size of the browser's own font.

- A symbol on a slide is drawn where it was measured. Without Wingdings on the machine, a count shown as 18 squares was drawn wider than
  it was laid out, and the text after it lay over the last squares. Now each square, tick or arrow stands on its own measured width, and one that is
  too wide for it is drawn a little smaller, so the row ends where its text begins, as in PowerPoint. This holds for symbols in runs, for list
  markers in Symbol, Wingdings and Webdings, and for symbols and emoji the text's own font lacks (⇒ ★ ①), in text boxes, tables, charts and SmartArt.
  A browser puts them in the same places. Bars and lines of characters such as ━ and ┼ are drawn without gaps and as long as they were measured.

- `ppt_edit_table`'s borders are seen along the whole edge asked for, merged cells included: a line is written on the cell that
  PowerPoint asks and on every cell on the other side of the edge, never on a cell that a merge covers. Width 0 writes no fill,
  where it left a line of width 0 that PowerPoint may still draw, and a width without a color takes the edge's color, or the text's.
- `insert_row`, `insert_column`, `delete_row`, `delete_column`, `merge` and `split` keep the lines around what they change: every
  edge has one line, stated alike by the cells on both sides. A table keeps its closing line when its last row is deleted, which
  goes further than PowerPoint.
- `check` lists `hidden_lines`: a line that PowerPoint does not draw because only a cell it does not ask states it, one covered by a
  merge, or the lower or right one of two, with the call that draws it.
- Pictures draw a line of width 0 that has a color, a table's or a shape's outline, as thin as PowerPoint for Windows does,
  0.14 pt; it was left out.

- Pictures draw a table's lines as PowerPoint does: where two cells state different lines for the edge they share, the upper or
  left one's, where both were drawn over each other; and no line that states a width but no color.

- `content_area` (`describe`, `ppt_add_slide`) ends above a text the master draws at the slide's foot, as it did above one on the
  layout. It ran over the master's.

- The lines of a slide's text stand where PowerPoint puts them. Every text moves a little, down as well as up (Open Sans at 40 pt 1.4 pt lower, Arial
  0.6 pt higher), and a line of several sizes stands on its largest text: a small word before a large one no longer lifts the line out of its box.
  Line spacing under 100 %, several typefaces on a line and the typeface of a paragraph's end count as in PowerPoint. `ppt_add_svg` places its texts by
  the same baselines, so a large number centred over a card (`dominant-baseline="middle"`) goes into the card more often instead of staying a text
  box over it. Measured on PowerPoint for Windows 2612, within 0.15 pt. Word documents and charts are drawn as before.

- New text over old keeps the right words bold. A format ends at a word's edge, and where it did in the old text: at the colon of
  "**Open points:** two keys", also when the label gets longer. Until now it went by single letters, so bold could end inside a word or run
  on over the next ones. Where the old text does not say which new words are bold, the reply does (`warnings`). A line added to a list gets
  the label's format and the space between lines too, and a spacer line no longer gives its tiny size to the text after it.
- In `paragraphs`, what a run or paragraph leaves out is no longer taken from one old letter or line: a run is not bold, linked or in the
  accent colour because a part of the old text was, and three lines are spaced alike. All of the old text's size, font and colour still
  stay. The tools README, "New text over old", has the rule.
- A line break has the size of the text it stands in. Three lines of 12 pt joined by `\v` were measured as three lines of 18 pt. An emptied
  text and a blank line keep their size, and an empty run's `size` sets a blank line's.
- `replace_text` changes the matches alone, in a SmartArt node too; every other letter keeps its format.

- A slide's text has the lines PowerPoint gives it more often. A line break at the end of a paragraph opens one more, empty line, so such a text
  needs a line more than before (its height, its lines, a table's rows). Text no longer wraps at a space beside a no-break space. A line ends at a
  soft hyphen only where the hyphen fits, and the picture shows it. And each line is as high as its own largest text: one large word no longer makes
  every line of its paragraph high in what a text needs, in `check` and in table rows, and centred or bottom-anchored text of several sizes stands
  where PowerPoint puts it. Word documents and charts are laid out as before.

- `ppt_set_text` leaves a text alone whose `paragraphs` state what is there, and keeps a link to another slide on words that stay (see
  pptx-agent).

- Greek and Cyrillic text, and symbols such as ★ and ⇒, in a font PowerPoint does not have (Inter, for example) were measured too narrow, so on
  the slide's picture they ran into the text after them. They are now measured as PowerPoint draws them, in Calibri. Lines with such text can
  break at another word than before.

## 0.13.25 -- v2026.12.28.2

### Changed

- `ppt_add_svg` tells a text that does not fit once in its reply. `overflow` names a group that is too small; the text past that
  group's own background is then not also in `edges` and `checks.collisions`, nor is a text beside the group that a larger
  group would move away. Where there is no such group, `edges` tells it and `checks.collisions` does not repeat it. A second,
  different fault stays, and a later `check` tells every collision as before.

### Fixed

Security: a host reads `max_uncompressed_bytes` and `max_compression_ratio` of its `limits` and holds every package that comes in to them; it ignored both, and the defaults (500 MB, 200 times) held whatever was given. They, `max_package_bytes` and `max_parts` now also hold for another editor's version (`refresh`) and a redline's base, and for the workbook inside a chart. `LIMIT_FIELDS` lists the fields a host reads.

- A text that runs out of a very pale card (#FAFAFA, #F8FAFC, #FFFBEB on white, or a dark card on a dark page) is told too:
  `{"detail": "edge", "shape", "other", "past"}` needed more contrast before. It is also told where the text runs across the
  gap onto the next card; a label over the panels of a matrix is not.
- A turned arrow in the empty part of a content placeholder is no longer told as lying over it.

## 0.13.24 -- v2026.12.28.1

### Added

- `ppt_add_svg` places the children of a `g` (or of the `svg`) with `display:flex` or `display:grid`: it measures their texts, so
  a heading stands under a text of two lines or of three, and cards in a row are as tall as the tallest. `gap`, `padding`,
  `flex:1`, `align-items`, `justify-content`, `margin` and `grid-template-columns` are read as CSS has them; `background`,
  `border` and `border-radius` make the panel behind them. The new `overflow` in the reply names a group with less room than
  it needs. A drawing without such a group is made as before.

### Changed

- `check` with `spacing` lists a gap that repeats once. The same gap three times or more on a slide, such as 3 pt between each dot and
  its label, is one entry with `count` and its nearest three `pairs` (`shapes` for a clearance), so it no longer fills the list before
  the one crowded gap. Gaps that occur once or twice are listed as before.
- A slide lists up to 12 gaps that do not repeat and 6 that do; a check of one slide lists up to 40 and 20.

### Fixed

- A chart's automatic value axis leaves zero where PowerPoint and Word do. Columns of 90 and 95 stand on an axis from 87 to 96, not from 0 to 100, so their
  difference shows. It is so for every chart type where the values lie within a sixth of the farthest one. State a minimum of 0 to keep
  zero. With only a maximum stated the steps are counted down from it, and values that are all 0 have an axis from 0 to 1 by 0.1.

- The names along a chart's axis and in its legend end their lines where PowerPoint and Word (measured on a Mac) draw them ending, and
  keep their spaces. Two spaces stay two. A narrow no-break space (U+202F, as in French numbers: 10 000) and a figure space hold a
  name together, where they broke it. A long name may break after a dash (2019-/2020). A name with its own line break is cut at that
  break. In a legend, a word wider than the legend is broken, where it ran on.

- A chart's value axis is drawn as PowerPoint and Word draw it where its minimum, maximum or major unit is stated. The numbers, tick marks and
  gridlines stop at the stated maximum: from 0 to 37 by 10 ends at 30, where a 40 was written outside the chart. What is not stated
  fits what is: from 3 by 10 for values up to 41 ends at 43, and with a minimum of 50 for values up to 95 the step is 5.

- A number placed from a source without a format is written as people read it: with the digits it was written with, in plain
  decimals (0.00001, not 1e-05), and a calculated one shorter (0.333333333, not 0.333333333333333; 123456789012, not
  123456789012.345). An exponent is written only from 1E+15 and under 0.000000001. This holds for table cells, chart categories
  and references; a calculated value of a percent column has at most two decimals (33.33%), and a very small one two
  significant digits (0.0033%).
- A number that is not finite is refused as a table cell, a chart category or a reference, and the message says so.
- A reference with a number format rounds as Excel does: 0.285 * 100 through `0` is 29, not 28.
- `edit_chart` finds the rows of categories that were made from logical values (TRUE) or fractions (1/3), which it refused.

- `check` and every changing call tell two texts as colliding only where their letters do, when one is turned or stands in a
  chevron or a circle: lines turned with their group, and the names in a row of chevrons, were told though they did not touch.
  A line past a turned text, and a turned shape beside a title, are no longer told either.
- A text that begins on a filled shape and runs 2 points or more out of it is told where the shape's edge was too pale to be, or
  ran between two lines: `{"detail": "edge", "shape", "other", "past"}`, `past` in points.

- A filter that compares text keeps the rows Excel keeps. `gt` "n" no longer keeps Émile, and `stra?e` finds Straße. Letters with an
  accent stand with the plain letter, ß is ss, and spaces around a cell's text do not count. `ne` 5 keeps the text "5", and a pattern
  such as `5*` is not met by a number.
- `xlsx_format` refuses a text comparison that Excel for Windows and for Mac answer differently: where a hyphen or an apostrophe
  decides (`co-op` against `coop`), two different marks, or only the accents; and where an accented letter decides in a locale other
  than English, Dutch, German, French, Italian or Portuguese (in Danish and Norwegian also `aa`). The refusal says how many rows, names up to three cells and gives the
  call with `values` that works.
- Formulas that compare text in order are calculated where they were left as not measured: with accented letters, spaces and marks
  in the text. A workbook saved from here can hold values it did not hold before, for `<`, `>`, `<=` and `>=`, `COUNTIF`, `COUNTIFS`,
  `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` with such a comparison, `MATCH`, `LOOKUP`, `VLOOKUP` and `HLOOKUP`
  that look for the nearest, and `XLOOKUP` for the next smaller or larger. Patterns and `SEARCH` also take ß.

## 0.13.23 -- v2026.12.28

### Added

- A deck's collisions tell text across the outline of any drawn form and across a filled form's edge
  (`line`, `edge`), and leave out what a filled shape between the two hides.

### Fixed

- Many edits of one deck no longer add up in memory: of a slide's earlier contents only the latest
  few stay parsed, where each edit left one or two behind until the deck was closed.

- A character a text's face does not have is drawn alone in another face, chosen by the application's
  measured fallback, the text's style and its weight, and measured in the same face; the rest of the
  line keeps its own face.

- A comma right before the decimal point of a number format divides by a thousand (`0,.0` shows 1234.5678 as 1.2), and commas
  elsewhere show, group or do nothing as in Excel; `General` writes very small numbers, and powers of ten of three digits, as Excel does.
- A column fitted to numbers with two commas between digits (`0,,0.0`) is wide enough for the number: it shows grouped
  (`1,234.6`), where its last three digits were divided away before.
- A number in a cell with a format of text shows without the format's words, as in Excel (12 in `"t:"@` is `12`), and its
  column is fitted to that.
- Charts write their numbers as PowerPoint and Word does: `General` in full in labels (1234.5678, not 1234.57) and in nine characters along an
  axis, dates in labels as dates, and an axis of shares in its own number format where it has one.

- Large slide tables are filled and read without going through the whole slide for every cell.

## 0.13.22 -- v2026.12.26.1

### Added

- The slide layout tells which words it broke by character for want of width, in shapes and table cells; the
  deck tools' checks state them as `broken_word`.

- 15 more functions are calculated as Excel does: `CHOOSE`, `IFS`, `SWITCH`, `MAXIFS`, `MINIFS`, `MEDIAN`, `N`, `PI`,
  `POWER`, `EXP`, `LN`, `LOG10`, `CEILING`, `FLOOR` and `PROPER`. A formula with one read `unknown_function` before.
- The last number or text of a column out of order is found as Excel finds it: `LOOKUP(9.99E+307,A:A)`,
  `MATCH("zzz",A:A)`, any value greater than all of its kind. It read `lookup_order` before.
- `EXP`, `LN` and `LOG10` give the double nearest to the exact result, the same on every platform. The last
  bit can differ from Excel's in about 2 of 1,000 arguments; rarely that changes the 15th digit.

- `xlsx_read` and every tool that takes a workbook's values calculate 26 more functions as Excel does, among them
  `XLOOKUP`, `SUBTOTAL` (without the rows a filter hides), `TEXT`, `LEFT`, `MID`, `TEXTJOIN`, `RANK` and `WEEKDAY`.

- `xlsx_read` and every tool that takes a workbook's values calculate 12 more functions as Excel does: `LOOKUP`,
  `DATEDIF`, `YEARFRAC`, `NETWORKDAYS`, `WORKDAY`, `WEEKNUM`, `TIME` and other functions of dates.

- A row named by a key that differs from the record's by leading zeros or a letter prefix alone is found where
  exactly one row matches, in references, sources and reads, and the reply says so; writes, joins and compares
  still match keys exactly.
- `ppt_add_shape`, `ppt_add_picture` and `ppt_add_table` take `alt_text`; `ppt_add_table` takes its size from
  `data`; `ppt_add_connector` takes a group as an end; `xlsx_query` takes `max_chars` for `text_chars`.

- A scale's targets may be a deck's chart, point by point, or one series of it; each point's number is read as the
  chart shows it (a percent format: 0.85 is 85).
- `edit_chart` takes a colour per value in `add`, several points in `format_point`, a number as `series` and
  `category`, and `renames`: categories shown by other labels, in `add` and `rename_category`.

- A deck's checks hold `chart_labels`: the axes of its charts whose names or numbers do not fit, with
  the size of the chart at which they do.

- A deck's theme takes a default size and font for new text boxes and shapes (`ppt_set_theme`'s `default_text`), and
  the deck tools' new shapes, tiles and SVG text follow it, a template's too. `describe` gives what new text gets
  where that is not 18 pt and the theme's body font.

- `edit_chart` makes dot charts that lie down (`orientation`, decks) and draws a line to a dot chart's dots
  (`connector`: from the axis, or between a category's lowest and highest dot).

- The deck host takes `deck_min_contrast` (pptx-agent's `deck_format(min_contrast=..., min_contrast_large=...)`),
  and a deck's contrast is measured in table cells too.

- `ppt_read_slides` `geometry` gives `bold` and `italic`; the checks and a render name bold text in a face that
  has no bold (`no_bold`).

### Changed

- `ppt_add_svg` makes `letter-spacing` PowerPoint's own character spacing and no longer lists it as left
  out.

- `ppt_add_table` refuses `data` with more rows or columns than `rows` and `columns` say, with the call that
  works. Until now the extra rows and columns were dropped without a word.

- The asset catalogue's search, for docx-agent and pptx-agent: several searches in one call, a style, partial
  matches after whole ones, and the closest words when nothing matches. A search of 10,000 assets is about five
  times as fast, and opening a catalogue no longer prepares its words: the first search does.

- A deck's contrast is measured in charts and in SmartArt with a stored drawing too.

- `ppt_compare_slides`, `check`'s `misaligned` and the `layout` facts of a deck's changing calls tell what several alike
  shapes share once.

- `ppt_add_svg` lists the shapes it made (`made`) in place of `wrapped`, and the texts past or close to an edge
  (`edges`).

### Fixed

- Slide text in capitals (`All Caps` or `Small Caps` in PowerPoint's Font window, often set by a layout for
  its titles and footers) is laid out and drawn in capitals, small ones at four fifths of the size. Until now
  it was measured and drawn in the letters typed, which are narrower, so lines can now break elsewhere, a
  title can take a line more, and `check` can report an overflow it missed. Tools still read, find and
  return the text as typed. Slides without such text stay as they were. Limits: charts keep the
  letters typed; a diagram that has no stored drawing gets its text size for the letters typed, so its
  capitals can be too wide; a letter whose capital is several letters (`ß`, `ﬁ`) stays as typed, as
  PowerPoint does with `ß`; measured in PowerPoint for Mac only.

- `ppt_follow_sample` follows a changed text format of the sample and keeps the ones a copy set itself.

- Character spacing is drawn and counts in the layout, as in PowerPoint: a run's own, or what its
  paragraph, list style, layout, master or the presentation's defaults state. Line breaks, shrunk text,
  centred and right-aligned lines, underlines, highlights and what is said to overflow follow it. Until
  now such text was measured and drawn without it, so slides whose template spaces its letters change.
  Text without character spacing stays as it was. Arabic and Hindi letters are drawn joined, though
  PowerPoint pulls them apart.
- In a browser, the line under or through distributed text ends at its last letter, as in the PNG and in
  PowerPoint; it ran on past it.

- A number in a formula is the double Excel reads, which is not the nearest for about one of 4,000 numbers of 15 digits;
  a whole power of 10 is the number as written (`10^23`), and a negative power of a number near 0 is `#DIV/0!`.

- Superscript and subscript are laid out and drawn as in PowerPoint: two thirds of the text's size, raised
  or lowered as far as the file says. Until now they took the room of full-size letters, so lines that hold
  them can break elsewhere; a line of nothing else is lower. Slides without them stay as they were. An
  underlined superscript beside underlined text keeps a line of its own, where PowerPoint draws one line
  under both; Firefox draws the letters small but not raised.

- A table's text no longer takes what only the presentation's default text style states (size, bold, colour,
  alignment, spacing...): PowerPoint's does not. Where nothing else states them, it is 18 pt in the theme's
  body face and text colour.

- A word whose letters are not all formatted alike (part of it bold, coloured, raised or in another size)
  stays on one line, as in PowerPoint. Until now a line could end where the formatting changes. Lines, line
  counts, autofit sizes and the "does not fit" answers of slides with such a word near a line's end can change;
  other text stays as it was.

- A word wider than its text box that follows other text goes to a line of its own and is broken there, as in
  PowerPoint. Until now it ran past the box's edge. The lines it takes count: such a text can now be found too
  tall for its box, or shrink more. Such a word no longer sets `near_wrap`; where
  a measured reply gives `lines`, they show the word cut in two.

- A number format or `TEXT` code with 64 or more digit places after a fraction's slash no longer runs without end for
  some small values, and one of 20 or more shows the fraction of 19 places, its places filled out.
- A fixed denominator of more than 19 digits (`# ?/1000...`) shows as one a cell cannot show, as any other whose
  numerator is past 32,767, and a number format code of more than 65,535 places no longer fails.
- A number format code with a very long run of commas is read in one pass; 100,000 of them took 20 seconds for each value.

- A `$ref` of the batch is read in a scale's `targets`.
- A chart point given one part of a look states the rest of its series' look, and a marker's outline of another
  colour than its fill stays; Office draws a part left out as automatic, not as the series'.

- The legend of a chart with one series lists its categories, each in its point's colour and marker, where
  a point has a look of its own or the colours vary, as in PowerPoint. Until now it named the series.
- A chart with plots on two pairs of axes is drawn whole: a scatter over bars, lines or areas too, with
  the second pair's axes where they cross the plot, and on one scale where a value axis is deleted.
- Error bars are drawn: fixed, percentage, standard deviation, standard error and their own numbers, one
  side or both, with and without caps. An automatic axis reaches their ends.
- The x in a scatter point's label is written in the label's own number format.

- The names along a chart's axis are drawn as PowerPoint and Word draw them where they do not fit: wrapped,
  turned by 45 or 90 degrees, every second or third left out, and cut at a word with an ellipsis.
  Until now they were turned by 45 degrees at most, none was left out, and one was cut inside a word.
- Long names down the side of lying bars wrap to half the chart's width; until now they took the
  plot's place.
- A rotation (`bodyPr rot`) or a label skip (`tickLblSkip`) an axis states is followed.

- Text in a table cell merged over columns of different widths wraps in their width together, as in PowerPoint. It
  was wrapped as if every column were as wide as the first.
- A table cell merged over rows whose text needs more room makes the last of those rows taller, as in PowerPoint.
  The text ran past its cell, and `check`, `fit_rows` and row heights did not count it.

- A data point's own marker in a line, scatter or radar chart is drawn: its colour, line, size and
  symbol (or no marker), and the line that runs to the point in its own colour and width. Until now every
  point was drawn like its series. What a point leaves out is drawn as PowerPoint and Word draw it.
- A line, scatter or radar chart with one series and no `c:varyColors`, or with it on, is drawn with a
  theme accent for each point, as PowerPoint and Word do, where the series states no colour of its own.
  With bars beside it, it has one colour. Charts these tools create state `c:varyColors` off and look
  as before.
- A marker without a colour of its own has the theme's accent, not the colour of the series' line. A
  series' line with a colour and no width is 1.5 pt, a marker's outline 0.5 pt (both were 0.75 pt).
- The data labels of a line chart stand where their position says: above, below, left, right or on the
  marker, clear of a larger marker. Until now they were all drawn at the right of the point.

## 0.13.21 -- v2026.12.26

### Added

- `memory_held()` has a new account, `calculated_values`: what workbooks keep of the values calculated for their formulas. `session_caches` counts them too.

- `HostSession.opening_warnings(doc)`: what the document's opening noticed and accepted, a sentence each.

### Changed

- `refresh` answers `renumbered`, a list of `{"was", "now"}`: each address of a deck given before that
  names another editor's shape, slide or layout since their version came in, with the address of what it was
  given for (`now`; null where that is gone). One of a slide or a layout stands for every address on it.
  Empty for a Word document.
- A change of a deck sent to such an address is refused (`ambiguous`), naming both; `!` after it reaches
  theirs (`256.7!`). Refs (`$card`) made before their version came in follow what they named; one made
  after stays.
- `save` gives a deck with such addresses a `state`, which `open` takes.

- The Rust crates `fancy-regex` (0.22), `num-bigint` (0.5), `miniz_oxide` (0.9), `syn` (3) and `sha2` (0.11) are at
  their newest major versions. `hybrid-array` is new, brought by `sha2` in place of `generic-array`.
- A worksheet whose compressed data has an incomplete Huffman code is refused as damaged when it is read a part at a
  time, as it already was when read whole.

- A JPEG picture on a drawn slide or page has the pixels libjpeg-turbo gives, exactly: before, most were up to
  five levels off, and a few with unusual colour samplings were wrong. A progressive one is decoded in about half the time.
- JPEGs that were left out are drawn: an 8-bit lossless one, one without Huffman tables (a video frame), one with an
  unknown Adobe colour mark, and a progressive one cut short, as far as its data goes.
- A JPEG whose header gives no height is not drawn, and the drawing's notes now say so. One of over about 44 megapixels
  whose colours come in separate scans is drawn at half its pixels, to hold no more memory than others.

- The first save after an edit of a large workbook costs less: the pass that finds a sheet's rows for its first edit keeps its cells, so the save does not read the sheet again, and a formula filled down is recognised by its text instead of read anew in every row. At a million rows edited before anything was read, edit and save together take more than a third less work; one calculated formula takes about a third less. The edit itself costs about a third more there, and the version then holds the cells of the sheet, as after a read.

- After an edit of one sheet, reading another sheet no longer reads that whole sheet again (about 1.5 s for 1 M formulas before, under 1 ms now).

- One workbook version gives one value of a formula cell in every tool, and in the rows a Word table, a deck's table or a chart takes from a workbook (see xlsx-agent). A calculation started by such a call stops when the call is cancelled.

- Comparing cells, finding a text and validation lists give a formula the value a read gives it (see xlsx-agent). A write that is cancelled while a list's values are calculated writes nothing.

- `HostSession.read_rows` and `read_cells` give calculated values (see xlsx-agent). `RowsPage` has `calculated` and `not_calculated`. `RowsStream.close()` and the end of the session stop a page being read.

- `HostSession.call`, `read_rows` and `read_cells` take `now`, the moment a workbook's `TODAY()` and `NOW()` give: `(seconds since 1970 UTC, microseconds, the time zone's seconds past UTC)`. Without it they are not calculated (reason `time_zone`).

- A version of a workbook takes the rows an edit did not write from the version before it, decoded: they are not read again.

- A save that writes calculated values writes a sheet in blocks, straight into the compressor, and keeps the compressed sheet with the version: at a million formulas the process peaks at a third of the memory, and the next save of the same version is a copy.

- After an edit, a workbook's formula that is not calculated here has no saved value any more where the edit may have outdated it (`cache: absent`, counted in `not_calculated[].outdated`); the others keep theirs. The other cells an array formula, a spill or a data table fills go by its first cell. In the presentation or document that takes such a cell from a workbook it is blank, and the warning says so. More in xlsx-agent's changelog.

- A workbook saved after an edit holds its formulas' calculated values, or none where the edit outdated the one it had and it is not calculated here. `Host.save` takes `now`, the moment `TODAY` and `NOW` give. More in xlsx-agent's changelog.

- **Python 3.11 or later and, on Linux, glibc 2.28 or later are required** (they were 3.10 and
  2.17). The wheels are `cp311-abi3-manylinux_2_28` and `cp315-cp315t-manylinux_2_28`, for
  x86_64 and aarch64.
- On Linux with an older glibc, building ooxml-core from its sdist stops with a message that says so. Before, pip
  downloaded a Rust toolchain and compiled the core there without saying so.

### Fixed

- A chart on a slide writes its dates as PowerPoint does for a Dutch or French reader: 3-4-2026
  for the code `m/d/yyyy` in nl-NL, 04-mrt-26 and 04-mars-26 for the built-in `d-mmm-yy`. Other
  regions, and charts in Word documents, are as before.

- A refresh of a deck leaves each shape id once in its slide, layout or master: a shape of ours made since,
  in a group or not, that has an id of theirs gets a new one, with the glue, animations and comments that
  name it. `renumbered` has these too.
- A slide named by an undo's scope, or copied from another open deck, is read against the addresses that
  deck gave, as a call's own are.

- `ppt_comments`: a new comment names its slide by the id PowerPoint gives the slide. In a deck
  PowerPoint had saved it named none (0). Comments written before stay found, here and in
  PowerPoint, which fills the id in when it saves.

- A palette or CCITT (fax) TIFF stored in tiles is read right where its last tiles go past the page's right edge: before,
  they came out skewed, or the picture was refused as corrupt. A CCITT tile may be wider than 65,535 pixels.

- A lossless WebP 16,384 pixels wide or high, the most the format allows, is read: before, it was refused or drawn blank.

- A table nested in a shaded cell keeps its borders when rendered: before, the cell's shading was drawn over them. Its borders and shading now stop at the edges of its cell, as on Word's screen; its text is still drawn whole.
- A cell under a border thinner than its neighbour's is shaded up to its own border, and the borders below a table's last row all start at the same height.
- A paragraph with borders or shading that wraps beside a drawing, or goes on in another text column, keeps its bottom border and has its own box in each column.

- A paragraph's borders and shading are drawn in table cells too when rendered, cut off at the cell's edges as Word cuts them: before, they were missing, and white text on a dark shaded paragraph in a cell could not be seen.
- Neighbouring paragraphs that share one box keep it over the space between them, and the border between them lies inside the side borders. Shaded neighbours without borders are shaded over that space too.
- The box of a paragraph with a hanging indent, such as a list item, starts at its first line.

- Word layout: a table that goes on in another room than it started in is laid out and drawn as Word does it. It keeps the widths it started with in a later text column and on the next page beside a drawing's room; one in percent has the narrowest column's width in every column; one too wide for the room beside a drawing goes below it.
  - Before, each column and room laid the table out again, so a row split between two of them could repeat or lose lines, and the page drew lines broken for the table's first width, over each other.
  - A `PAGE` field in such a table says the page it is drawn on, and the warnings name what the layout actually placed approximates, also on the page where a table goes on.

- `ppt_follow_sample` without `copies` finds a copy by the record it keeps of its sample, also
  where its shapes have default names and sizes of their own, or it is on another layout. A
  slide with fewer than half of those shapes left is listed under `near`, not changed.

- Where the rows of a declared or detected worksheet table end: a row holding only formulas without saved values is one of them (see xlsx-agent).

- A damaged or hostile font embedded in a document no longer takes a lot of memory: a font of under 1 MB could take more than 1 GB. What such a font states beyond its format's limits or its own size is not used: its kerning, the letter shape or its names, as for a font that cannot be read. Other fonts measure and draw as before.

- Slides are drawn with a line's corners as PowerPoint draws them: round where the line states no
  join (before: pointed), pointed on arrows, stars and the other shapes PowerPoint always points,
  and cut off only past the limit the line states.
- A line in a scaled group keeps the width it states, with its dashes, arrowheads, shadow, bevel and
  pattern; before, they grew or shrank with the group.
- A dashed line with round or square ends has dashes and gaps of the right length.

- An undo or redo that names no caller, refused because of what came after it, now replies `entangled` and says what to do next, as one with a named caller does. Before, it replied `internal` with the store's own words.
  - A named caller's undo through the session's own call (`session.view(context=...).undo(doc)`, `ooxml_core`'s `history()`) changes its error code the same way, from `internal` to `entangled`. So does its `redo`.
  - A refresh that cannot take back one of this session's steps first now raises `ViewRefused` with `entangled`, not `RuntimeError`, and says what to do with their file.
  - An undo while a batch over several documents holds the document replies `refused` with the call to send again, not `internal`.

- A small picture that claims a large size is prepared fast (`prepare_picture`, its overview and tiles). A 161-byte fax
  TIFF of 64,805 x 41,239 pixels took over a minute; now it takes half a second. Rows equal to the row above are
  counted, not converted again, in every format, so blank parts of real scans cost next to nothing too.
- A one-bit TIFF is reduced on its packed bits: an A0 page at 600 dpi (Group 4, 19,866 x 28,087 pixels) takes about 2
  seconds instead of 38. The images are the same, byte for byte.
- A picture read row by row (PNG, JPEG, TIFF) over 1,152 Mpx (about 1.2 billion pixels) is refused, with its size and
  the limit in the message. A one-bit TIFF is not: only its sides are limited (65,535 pixels), as before.

## 0.13.20 -- v2026.12.25.2

### Changed

- `line.color` of `ppt_add_shape`, `ppt_set_shape` and `ppt_add_connector` takes several colours,
  `accent1 > accent1 alpha=0%`, a gradient along the line.

- `ppt_add_svg` wraps text at its `inline-size` and says its box, writes `title` and `desc` as
  alternative text, and names every attribute and property it leaves out.

### Fixed

- Bold text in a font that has no bold of its own is drawn bold again, as PowerPoint draws it: Open
  Sans Light, Calibri Light, Segoe UI Light, Poppins Medium, Impact, MS Gothic and the like keep their
  own letters, thickened by a line of the text's colour round them (0.12 pt and 2 % of the size). Since
  0.2.14 such text looked like plain text. Widths and line breaks do not change.
- Bold on a font that is semibold or heavier (Open Sans SemiBold) looks the same as without it, as in
  PowerPoint: use the family itself with bold for a heavier heading.
- In a Word document, bold text in such a font, where the font itself is at hand (Open Sans Light,
  Raleway Light), is drawn as Word draws it: the font's own letters, thickened by a line of the
  text's colour round them. It looked like plain text. Pages do not reflow.

- `ppt_follow_sample` follows a duplicate of the slide the copies were made from, and takes that
  slide as `was`; `ooxml_slides::sample_origins`: the slides a slide was made from.

- `ppt_add_svg` makes a progress ring an arc, other dashes with their own lengths and offset, a
  gradient on an outline, a radial gradient where the SVG has it, and a blur a soft edge.
- Slides are drawn with a gradient's `a:tileRect`, and with a soft edge on a small shape as strong as
  PowerPoint's.

- `ppt_add_svg` writes the theme's body font asked for by its name as the theme's, and keeps the name
  of a font the deck has not.

## 0.13.19 -- v2026.12.25.1

### Added

- Decks are served `ppt_add_svg`: a drawing written as SVG made into a slide's own shapes.

### Fixed

- A formula `xlsx_set_cells` or `xlsx_write_table` writes with a table's own row as a person types
  it (`=[@Qty]*2`) is stored as Excel stores it, `Sales[[#This Row],[Qty]]*2`. The text was stored
  as given before, and Excel showed `#REF!`.

- A function newer than the file format that `xlsx_set_cells` or `xlsx_write_table` writes
  (`=XLOOKUP(...)`) is stored as Excel stores it, `_xlfn.XLOOKUP(...)`. The text was stored as given
  before: Excel showed `#NAME?`, or asked to repair the workbook (`SORT`, `FILTER`).

- Slides are drawn with linear gradients as PowerPoint draws them. A slanted gradient runs in its
  own angle from corner to corner of what it fills, also where it is scaled with the shape or
  held to the page while the shape is turned; before, every one ran along the box's diagonal.
  Two colours alone mix as in PowerPoint, a little lighter in the middle.
- Arrowheads grow with their line and take PowerPoint's shapes and sizes. They are drawn on open
  freeforms, arcs, brackets and callouts too, where there were none, and point along the end of a curve.
- A freeform's path that says it has no fill or no line (`fill="none"`, `stroke="0"`) is drawn so.

- `ppt_set_text`, `ppt_format_text`, `ppt_edit_master set_prompt` and `style_by_value` check their
  target again on the version they change. Where another writer took a table's row out just
  before, or another editor's version came in with a table or group under the shape's address,
  the call is refused, as it is when made after that change. Before, such a call could reply
  that it had changed the target with the text written nowhere, or written inside the other
  editor's table, where a slide may not hold it.

## 0.13.18 -- v2026.12.25

### Added

- A deck's tools read a placeholder on its slide where they take a shape's address: `s:257/title`,
  `s:257/2` (idx) or by name, and `s:257.2` for the shape; so a batch writes `$page/title` of a
  slide it makes.
- `xlsx_derive` with `sort` or `top` alone gives the rows; without them it stays a count.

- Preset adjustments in degrees, for the deck tools (`ppt_add_shape`, `ppt_set_shape`), with each
  preset's angles and ranges worked out from its guides.

### Changed

- The Rust crates ooxml-core is built from are at their newest compatible versions (33 of them:
  `zlib-rs` 0.6.10, `regex` 1.13.2, `indexmap` 2.15.0, `chrono` 0.4.46 among them). None had a
  known vulnerability. What is written and drawn is the same.

### Fixed

- A chart on a slide, a layout or a master writes its numbers and dates in the toolbox's or
  session's locale (2,3 for a Dutch reader), as PowerPoint writes them in the computer's: in
  `render`, a template's view and the live view, which keep a drawing for each locale. Text and
  category names the author typed stay; without a locale nothing changes.

- An asset catalogue's search (`ppt_find_asset`, `word_find_asset`) runs inside `read_batch` and
  `batch`; it failed with `internal`, or as a document not open.

- `ppt_follow_sample` keeps the sizes and places a copy set itself; `ooxml_slides::sample_boxes`:
  the numbers a shape is drawn by.

- Text on a slide has its letters apart, as PowerPoint draws them: `ti`, `fi` and `ffl` were drawn
  as one glyph in fonts that have one (Calibri's `ti` and `tti`). Each `<text>` of a slide's SVG
  says so (`style="font-variant-ligatures:none"`), so a browser shows the same. Arabic, Indic, Thai
  and other scripts whose letters join keep their forms.
- Text centred in a shape or a table cell is centred between its insets, as in PowerPoint; it stood
  in the middle of the whole shape. Insets that cross leave the text at their middle, also in what
  `check` says of it.
- A PNG obeys `font-variant-ligatures` where an SVG's style states it, as browsers do: in a picture
  of a deck or a document, or an SVG the application gives.

- Text in a font whose name carries its weight, such as Open Sans Light or Semibold, is laid out,
  checked and drawn in the same face.
  - Before, `check` measured it in one face and `render` drew another: a line that fitted could be
    drawn too wide, with no fact about it.
  - A weight's file in `font_dirs` is found by its own name, in either spelling (`Semibold`,
    `SemiBold`), as is a weight of a variable font. It is drawn in that weight, and in the live
    view too. Bold on a semibold with no bold of its own stays semibold, as in PowerPoint.
  - A weight that is nowhere is drawn in the family's regular. A family that is nowhere is now
    drawn in the face it is measured in (Carlito, for Calibri), not in Arial's.
  - "Open Sans Bold" given as a font name is drawn regular, unless a file in `font_dirs` carries
    that name. Use Open Sans with bold.
- `render` and `check` say in one line which fonts are not on the server and what stands in for
  each: "face 'Lato Medium' is not on this server: measured and drawn as Lato". `render` gave a
  line per font, and `check` said nothing.
- Raleway and Noto Sans JP Regular are measured at their regular weight. They were measured as Thin,
  so lines came out up to 6 % too short.
- Where `font_dirs` holds another copy of a font the font package has, the package's copy is
  drawn, as it is measured.
- `off_slide` also names a shape whose text runs past the slide's edge while its box is inside, with
  `text: true`: a title that does not wrap, or a body whose last lines fall below the slide. The
  text is what to shorten or shrink; moving the box does not help. Vertical text and text in
  columns are still judged by their box.

- Slide text named Open Sans Light, Open Sans SemiBold or Open Sans Semibold is laid out, checked and
  drawn in that weight with the font package alone, as wide as in PowerPoint. `check` and `render` no
  longer say that the font is not on the server.

- A slide pasted into another deck no longer follows the wrong sample; a slide's
  `p14:creationId` is read and written in `p:cSld`, as PowerPoint has it.

## 0.13.17 -- v2026.12.24.1

### Added

- A shape's shadow and soft edge written into its properties over its theme's effects, and gradients
  from the middle outwards (`circle`, `rect`, `shape`), for the PowerPoint tools.

- `ppt_add_shape` makes a freeform from SVG path data (`path`), and `ppt_read_slides` reads one
  back.

### Fixed

- A brace's curls are of its shorter side, as its specification and PowerPoint have them.

- A deck's custom paths -- freeforms and the lines, areas and slices of its charts -- are drawn with
  their outline at the stated width, as PowerPoint draws them; a chart's were a third too thick.
  Overlapping parts of a freeform are holes.

- A shape whose own effect list is empty (`<a:effectLst/>`) no longer shows its theme's shadow:
  PowerPoint draws none.
- PowerPoint slides' shadows are blurred as PowerPoint blurs them (measured on screen), a third of
  the radius where it was half, so they look a little tighter; one whose `rotWithShape` is off
  keeps the page's direction on a turned or flipped shape.
- An inner shadow lies on the side its direction points to; it was drawn on the opposite one.
- A soft edge fades out at the shape's outline; it was still half there.
- Neither a shadow nor a soft edge touches the text of a filled shape.
- The shadow of a group and of a picture cut to a shape is drawn; neither was.
- A level or upright line with a shadow, glow or soft edge is drawn, in Word documents too; the
  whole line was missing.
- Gradients from the middle have their own rings: `circle` a true circle through the corners,
  `rect` and `shape` rectangles; all three were one circle stretched to the box. Two colours mix
  in linear light, as PowerPoint mixes them.

- The presets PowerPoint inserts as lines (arc, brackets, braces) are made without a fill where
  none is given.

- **Security: a picture an SVG links to is never opened as a file.** Drawing an SVG opened an image
  file of the machine that the SVG linked to, and drew it into the result. It could happen with an
  SVG from outside: placed as a picture, where its PNG copy is stored (`ppt_add_picture`,
  `ppt_set_shape`, `word_drawings`, pictures in Markdown), prepared for a model, drawn by
  docx2svg's `svg_to_png` and `outline_svg`, or held in a presentation or document whose slides or
  pages are drawn. Now no link is followed: only pictures held in the SVG are drawn, as before.
  A picture prepared from such an SVG has a note that a linked picture is not drawn.
- An SVG picture in a presentation or document is always drawn as a picture of its own. One that
  carried the mark of this library's own metafile drawings was drawn as part of the page. The
  picture in the file is not changed.

- Built with serde 1.0.230 and pin-project-lite 0.2.19, in place of versions their authors have
  withdrawn, and with Rust 1.101.

## 0.13.16 -- v2026.12.24

### Added

- Decks are served one change for several shapes (`targets` in `ppt_set_shape` and
  `ppt_format_text`), `count` copies and `move` in `ppt_arrange`. A reply's `unchanged` lists
  what already had the value given; an edit that changes nothing makes no version.

- Decks are served `ppt_tiles`: a shape per row of a dataset, new in a grid or a shape
  the deck has (`targets`). A scale reads a value that is only part of its shape's text as
  that value. An edit of many shapes that keep values' sources answers in a fraction of the
  time: 200 tiles took seconds.

### Fixed

- A deck's `ppt_follow_sample` keeps the colours a copy set itself where the sample's revision
  did not change the sample's, and says where both changed. A duplicated or imported slide
  keeps the colours it was made with in a slide tag, `UVRT_SAMPLE`.

- A deck's `check` and `render` measure the contrast of text over PNG and JPEG pictures, and count text whose background cannot be told apart from text below the ratio (`contrast_unknown`).

- A dataset's numbers stored as text are read by `xlsx_derive`'s `coerce` in its workbook's number format, as its table's are; a paragraph or run that is not there is refused with those that are, counted from p0 and r0; an argument given as a value of another is named as one of its own (`contrast` in `check`'s `include`).

## 0.13.15 -- v2026.12.23.1

### Added

`PackageStream.markdown` takes `repeated_rows` (`"all"`, the default, or `"once"`, for kind
`xlsx` only): a workbook's run of identical rows written once, with a row that says which rows it
stands for. A workbook's `counters()` has `rows_repeated`.

## 0.13.14 -- v2026.12.23

### Added

Word layout: frames (`w:framePr`, not drop caps) in headers and footers are laid out and drawn where Word puts them -- by their anchors, alignment and position, as wide as their text or as stated, their borders in, with no height of their own in the header or footer; in compatibility mode 15 the header's or footer's own text goes beside or below them. A frame a paragraph takes from its style counts, one it resets whole does not. Documents whose page numbers stand in such a frame, which were refused before, are laid out and rendered. Still refused, with the paragraph and the reason named: a frame that reaches the body's text, one an inside or outside alignment gives another height on every other page, a table that would go beside a frame, and a frame with a floating drawing in it; where only the style states the frame, the document is laid out as before, with the frame as an ordinary paragraph, and the layout warnings (`layout-approximate:frame`) now name it.

### Changed

- Opening a Word report allocates much less and keeps less memory.
  - The problems a document opened with, and its paragraphs' texts, are read by the first call that needs them (`describe`, `check`, a find, an edit), not at open. That first call reads them outside the commit, so other writers do not wait for it.
  - The ids given to blocks without one at open are found and set in one walk of each part. They are the same ids as before.
  - The block index, the lookups' facts and the validation's facts hold less per paragraph.
  - A part given ids at open no longer keeps a second tree of its saved form.
  - Answers, ids, renders and saves are unchanged. Efficiency E11.

Word layout: a floating table in a header or footer, laid out where it stands in the text and not where it is positioned, is no longer silent: the layout warnings and approximations name it (`layout-approximate:table`).

### Fixed

Word layout: a paragraph's or style's frame (`w:framePr`, drop caps too) takes each attribute it does not state from the style it is based on, as Word has it, where it replaced that style's frame whole. What tools read and write of a paragraph is unchanged.

- A Word document with a floating table nested in a table's cell is laid out and drawn; before, its layout stopped there. The table goes where Word puts it, held inside the cell, the cell's text beside or below it, and the row reaches down to its foot. At the foot of a page it splits between its rows, or inside a tall one, and the text after it goes on beside its rest. Two that overlap in one cell are drawn where each is positioned, with a warning: Word moves the second beside the first.

- A part refused for a reference without its `;` in an attribute value (`x="&amp"`) is refused with the same error, at the same offset, whether it is read whole or as a stream: the `;` is looked for in the value only, not in the text after it. What is read and what is refused is unchanged.

- PowerPoint: what another editor changed on a slide no longer disappears when one of your edits or undos writes that same slide whole (formatting a shape the way it is formatted already does). Such an edit, made while their version comes in, is now made again on the slide with their change. Undoing one after their version came in is now refused; before, both put the slide back as it was without theirs, and said nothing.

Opening a streamed XML part whose declaration is very long takes time in proportion to the declaration's length, not to its square.

## 0.13.13 -- v2026.12.21

### Changed

- Opening a deck allocates much less: 2.9 times the file instead of 12 times (budgets, a made-up deck of 200 slides on Linux).
  - A part read whole is inflated by its thread's one inflater, reset for each part. Before, a new one (about 48 KB) was made per part.
  - A package's part list is built at once.
  - A deck's open reads its structure only. The problems it opened with are found by the first call that needs them (`describe`, `check`, `render`, an edit's checks).
  - `check` and `render` then validate only what changed since the version checked last. Before, they validated the whole deck on every call.
  - Office's measured width tables and PowerPoint's built-in table styles are read when first used, not all at once.
  - Answers and renders are unchanged. Efficiency E10.

- The first `xlsx_set_cells` on a workbook just opened no longer reads every cell of the sheet: where its rows are written plainly, as Excel and this library write them, it indexes them from their bytes, and takes the merged cells, protection and data-validation rules from the part around the rows and the array formulas from that one pass (about half the CPU on made-up sheets of 1 M and 5 M cells). A call refused after that pass does not read the sheet again, and the next write does not either. A sheet written otherwise is read as before. That one pass also finds what reads need of the cells (the used range, array formulas, shared strings missing from the table), so a range read right after the write does not read the sheet again either. Efficiency E3 part 2.

## 0.13.12 -- v2026.12.20.3

### Changed

- Fraction number formats show the fraction Excel shows, measured in Excel: over a denominator Excel chooses (`# ?/?`, `# ??/??`, `???/???`) the last continued-fraction step whose denominator fits the digits, not the nearest fraction (0.6045 through `# ??/??` is `26/43`, was `55/91`); a fraction without an integer part whose numerator passes 2147483647 shows `####`; denominators with zeros (`?/10`, `?/100`) are fixed (`5/10`, was `1/2`); and a numerator without an integer part pads to its placeholders (`??/??` shows ` 1/2 `, was `1/2 `).

### Fixed

- A cell format's number format code is written as a built-in id only where every locale reads that id as the code (ids 0–4, 9–13, 18, 19, 45, 46, 48 and 49); any other code, such as §18.8.30's `#,##0.00;(#,##0.00)` that Excel shows as id 39's `#,##0.00_);(#,##0.00)`, is the workbook's own and reads back as given. Round 72.

## 0.13.11 -- v2026.12.20.2

### Added

- `PackageStream.markdown(..., cell_descriptions="inline")`: `"after_table"` writes a Word table cell's description after the table as a note `[^picture-N]:` the cell points to (`DescriptionRequest.context` `"after_table"`); `"auto"` does so where the answer is more than a line or starts a block. A deck's or workbook's reading is unchanged. Round 72.

- `PackageStream.markdown(..., before_chars=None)`: with `before_chars` (at most 65,536), each `DescriptionRequest` (not a wait) also carries `record` (the record as read so far, as a dict, its offset `None`, a picture's part described but not hashed), `before` (the last `before_chars` characters of the Markdown before the marker, written without descriptions) and `plain_offset` (where the marker starts in that Markdown); `DescriptionRequest.with_record(record)` gives it with another record. A Word picture's request comes once the paragraph after its own is read, so its record has its caption. Round 72.

### Changed

- `word_read`'s `total` comes on the last page only. A page with a `next_cursor` no longer says the Markdown's length, because the page read no longer reaches the end of the document. The last page (no `next_cursor`) gives `total`, the Markdown's length in characters, as before. To learn the length, read on to the last page. Page text and `next_cursor` are unchanged. Efficiency step E6.

- Built-in number format ids without a code in the workbook show as Excel shows them in the reader's locale, measured in Excel for en-US, nl-BE and fr-BE (ids 0 to 81): in en-US id 14 is `m/d/yy` (`1/15/26`, was `01-15-26`), ids 5–8 and 41–44 are Excel's currency and accounting codes, 37–40 pad as Excel does, 47 is `mm:ss.0`, and the ids Excel saves as another id (27–36 and 50–58 as the short date or time, 59–81 as 1–22 and 45–47) read as that id. nl-BE and fr-BE have their own dates (`15/01/2026`, `15/01/26`), times (`hh:mm`) and euro codes. Other locales still read ECMA-376's table (and its zh-TW, zh-CN, ja-JP, ko-KR and th-TH tables).
- Dates written for the fr-BE locale use Excel's French (Belgium) short day names, without a dot (`lun`, not `lun.`).

- `PackageStream.prepare(...)` reads a lossless JPEG (SOF3: grey or RGB, 2 to 16 bits a sample); before, it was refused. jpeg-decoder decodes it whole, within the whole-decode budget (512 MiB): the bytes the decode takes are worked out from the frame (sides × components × 8 to 14 bytes a sample by depth and colour, measured) and checked before anything is decoded, and a picture over the budget is refused naming its size and the limit: about 64 Mpx grey or 14 Mpx RGB at 8 bits, 46 Mpx grey or 12 Mpx RGB at 16. A sample deeper or shallower than 8 bits is shown at 8 bits as round(v × 255 / (2^bits − 1)), as libjpeg-turbo's djpeg and Pillow show it, and `notes` says so. It gets an overview and tiles like any other picture. A lossless JPEG whose JFIF or Adobe marker says YCbCr, or one of four components, is refused: libjpeg-turbo does not read those either. The JPEGs still refused now name their kind: "an arithmetic-coded JPEG", "a 12-bit JPEG", "a hierarchical JPEG". Round 72, r72-r4a.

- `PackageStream.prepare(...)` reads a TIFF's first page (`format` `"tiff"`); before, it was refused. Its tags are read and checked first: sides within 65,535, the kind read, and one band (a strip, or a row of tiles, of every plane, decoded, plus a raw chunk's compressed bytes) within 512 MiB, else refused naming the limit or the kind. It is then read band by band, so a large TIFF never sits in memory whole, and a part stored out of order is reopened forward (refused past 16 reads of it). Read: uncompressed, PackBits, LZW and Deflate with or without the horizontal predictor (the `tiff` crate 0.11.3), CCITT Modified Huffman, Group 3 1-D and Group 4 in either bit order (`fax` 0.2.7), JPEG with its tables (our JPEG decoder); 1, 2, 4, 8 and 16 bits a sample, shown at 8 bits as round(v × 255 / (2^bits − 1)); grey (either polarity), RGB, palette, CMYK (as Office shows CMYK JPEGs), with straight or premultiplied alpha; an embedded RGB profile applied. Refused by name: floating-point or signed samples, CIE L*a*b*, YCbCr not JPEG-compressed, 2-D Group 3, old-style JPEG (compression 6) and other compressions, FillOrder 2 other than uncompressed or CCITT. Round 72, r72-r4b.

- `PackageStream` of kind `"xlsx"` writes a formula cell with no saved value as its formula in a code span (`` `=1+1` ``; a shared formula's other cells the group's formula moved to them; `` `=…` `` where the text is withheld) instead of leaving it empty, and `counters()` gives `formulas_unsaved`. Round 72.

### Fixed

- Word reads compare element names less and allocate less. Each name now carries a key, computed once when the part is parsed, so a reader passes over a child it does not want with one integer compare. The names the Word model reads have ids, and where it needs several children of one element it finds them in one walk. Table rows, cells and run content no longer copy a list of an element's children to find one of them. Every reply reads as before.

- `word_read` reads only the page it returns. It used to write the whole document as Markdown before cutting out the page: on a made-up report of 50,000 paragraphs the first page took 12.4 s of CPU, and now takes 0.16 s. Now it reads the story's blocks a chunk at a time until the page is full, and keeps where it stopped with the version, so the next page goes on from there. List numbers, the list marker after another list and the blank lines between blocks are carried along; footnote definitions are written by the last page, as before. `word_inspect`'s pages no longer copy the story's block index on every chunk. Page text and `next_cursor` are unchanged, byte for byte. A read with `stories: "all"`, and a range that is not the body or a span of blocks (a section, a cell or row, a bookmark or text range, a content control), is still read whole. Efficiency step E6.

## 0.13.10 -- v2026.12.20.1

### Added

- `HostSession.read_rows(doc, target, options=None, *, form="values", page_rows=10_000, roles=None, context=None)`: a `RowsStream` of `RowsPage`s, a workbook target's rows a page at a time, every page of one version, each read with the interpreter lock let go; a refusal raises `RowsRefused` (`args`: message, the refusal's JSON). `HostSession.read_cells` returns the answer as Python objects (a dict), no longer JSON text, made a page at a time. The host reads `Limits.max_read_cells`.

- `HostSession.read_rows(..., form="arrow")`: each `RowsPage`'s `rows` is one `pyarrow.RecordBatch`, of the schema the first page fixed; values a column's type cannot hold are null, counted in `cut["unfit"]`. Needs pyarrow (an `ImportError` without it).

## 0.13.9 -- v2026.12.20

### Added

- `ooxml_core.memory_held()` (internal; applications call `ooxml_edit.tools.memory_held()`) returns the bytes the process's caches hold now, by kind of cache, as a dict: `deck_pictures`, `deck_backdrops`, `deck_picture_passes`, `deck_fonts`, `deck_faces`, `session_caches` and `session_memos`. These are counts of what is alive, so memory the allocator keeps after a cache lets go is not counted. `HostSession.shutdown()` ends a session: every call in flight is stopped, every document is closed, and what the session keeps is let go at once. Round 70.

- `PackageStream.pictures()`, `embedded()` and `media()` take `hash` (on by default). They give each picture's caption, heading, SHA-256 digest, pixels, format and content type, and each embedded object's digest and heading. A part is hashed once per stream, through a 64 KiB buffer. A picture in a table written as HTML has an offset.

- `PackageStream.markdown(chunk_chars, pictures, embedded, ahead, max_held_bytes)`: asked for descriptions, the chunks give a `DescriptionRequest` (kind, ordinal, context, waiting) for each marker shown, answered in any order with `MarkdownChunks.supply(kind, ordinal, text)`. The reading reads ahead while answers are outstanding and waits on the oldest only at a bound or the end. `counters()` gains `outstanding_peak` and `held_peak`.

- `PackageStream.prepare(part, ...)`: a picture part made ready for a vision model, returned as `Prepared` (its `sha256`, `format`, `source_pixels`, `overview` `Image`, `grid` of `GridTile`s, `tile_scale`, `skipped`, `notes`); `Prepared.tiles()` gives a `PreparedTiles` iterator of `Tile`s made as the decode reaches them. Every call releases the interpreter; the same classes serve every format's reader.

- `PackageStream.prepare(part, ...)` prepares a picture part for a vision model: an overview whose long side is at most `max_side` (exact box means), and, for a picture the overview shrinks by more than `min_shrink`, tiles at source resolution (halved where `max_tiles` needs it, and the record says so) with a detail measure per tile.
  - PNG is read and written row by row from the part's reader (a made-up 100 MP PNG's overview and 49 tiles peaked at 9 MB). JPEG is read by our own decoder, in safe Rust, whose output equals libjpeg-turbo's (accurate integer IDCT, fancy upsampling) on every made-up test picture, on every platform: baseline row by row, every common sampling, restart markers, RGB, Adobe CMYK and YCCK, embedded ICC profiles, scaled decodes at 1/2, 1/4 and 1/8 (a made-up 96 MP photo's overview and 48 tiles: about 19 MB); progressive (and sequential with components in separate scans) once a pass, each pass keeping the coefficients of one band of rows (32 MiB at most), the first pass noting where each band's data lies so later passes decode only their band (the same photo progressive: about 71 MB and 10 s of CPU, against 607 MB for a whole decode). A progressive overview alone is decoded at the coarsest DCT scale that keeps its size. Arithmetic-coded, lossless and 12-bit JPEGs are refused, saying to send a baseline JPEG or a PNG. An interlaced PNG, a GIF, a WebP and a BMP are decoded whole within the rendering budgets; EMF, WMF and SVG are drawn at the overview's size; TIFF is refused, naming the formats that are prepared.
  - Output is JPEG, by our own baseline encoder in safe Rust (one MCU row held, 4:2:0 or grey, the standard tables scaled by `quality`, one pass), or PNG. A JPEG stays JPEG; alpha, a palette or a vector picture is PNG; any other, with both formats allowed, has its overview written both ways as its rows pass and keeps the smaller, its tiles following (noted). Where the format preferred is not allowed, the other is used (alpha flattened onto white, noted).

### Changed

- `HostSession.call`'s application part carries one more value before the record: the call that asks for what did not fit the budget (the tool's `Done.ask`, JSON text, or `None`), which ooxml-edit names as `try_call` where it cuts a reply. ooxml-edit of this release reads the new tuple; `word_inspect`, a reply over the budget naming its paged call, is the first tool to give one. Round 70.

- `WordStream` is now `PackageStream`, one handle for every kind it reads: `from_path(path, kind, limits=None, comments=False)` (and `from_bytes`, `from_fd`) with `kind` `"docx"` (a Word document's body) or `"pptx"` (a deck's slides, a slide at a time); another kind is a `ValueError` naming the kinds. Deck records carry `slide`; a deck's `media()` lists its slides' external pictures, each once. New `NotAPackageError` (a `ValueError`), the refusal of a file that is no package of the kind asked for; `NotAWordPackageError` is now its subclass.

- `PackageStream` reads a third kind, `"xlsx"` (a workbook's sheets, a window of rows at a time); its picture records carry `sheet` and `anchor`, its `media()` lists the external pictures its sheets' drawings link to, each once, and `counters()` gives `sheets`, `rows`, `tables_widened`, `largest_piece` and the description peaks. A legacy or binary workbook (`.xls`, `.xlsb`) or another format's package opened as `"xlsx"` is a `NotAPackageError`.

### Fixed

- Opening decks and workbooks allocates far less. Each part's parse now sizes its sharing tables to the part, instead of allocating and clearing about 2.5 MB of tables for every part however small; a deck of a few hundred small parts no longer allocates about a gigabyte to open. Parts of a megabyte or more parse as before, and every parse reads the same.

- Writing a few cells into a large sheet no longer parses the sheet into a tree. The writer reads the sheet's rows as byte ranges in one scan, parses only the rows it writes, and keeps every other row's bytes as they are. The version it makes holds the sheet as those pieces, so the next write starts from them without a scan. The pieces are held in chunks that each keep their rows' first and last numbers and columns: the next write finds its rows and the sheet's dimension from those, and rebuilds only the chunks it touches, so its cost follows the rows it writes, not the sheet's size. Saved files are byte for byte the same as before. A sheet the writer cannot hold this way is still written as a tree: rows out of order, text not in the form the writer writes, or a step that reads every row, such as a shared formula's members.

- Two shapes of the same XML on one slide (duplicate ids, as copy-paste can leave them) are always told apart: an edit, a stamp, a picture placed into a placeholder, a copy put beside a shape in a group, a co-authoring arrival that drops a repeated stamp, a notes page's body, a relationship's users, a sample's restack and the outline's title no longer sometimes act on the other one, or read it twice. A SmartArt drawing made for a diagram gives each shape its own presentation point's `modelId`, and a chart with two value axes of the same XML finds its value axis.

- `ppt_set_shape` fill or line on one of two pictures that show the same SVG no longer sometimes leaves both sharing the recoloured media, or swaps their media: the other picture is always given a copy of the original, whatever the parser shared.

- Word documents: blocks of the same XML (equal content controls, alternate-content choices, text boxes in one run, merged cells, repeated paragraphs, equal paragraphs or nested tables in different cells) are always told apart by their place, so a reading, a check or a copy no longer sometimes acts on the other one.

- A sheet's first cell write reads the sheet part once. One streamed pass hands out the sheet's facts and builds the writer's row index; before, there was a facts scan, then a scan that inflated and held the whole part. The rows' bytes are not held. A row is read again from the archive entry, from inflate marks the pass takes every 512 KiB of the part. A write reads the rows it needs ahead, together and in file order, so each stretch of the entry is inflated once. `memory_held()` reports the row index and the marks as a new account, `sheet_rows`: about 30 MB and 18 MB on a made-up 5 M-cell sheet. Round 69.

- The first xlsx read of a big sheet no longer holds the sheet's whole XML in memory. The sheet's part is now scanned while it is inflated, about 1 MiB of its text at a time, instead of being inflated and decoded whole before the first row. On a made-up sheet of 5 M cells that whole text was 292 MB. Pages give the same output as before. One thing changes for a damaged sheet part. Bytes that are not valid in the part's encoding, and a corrupt zip entry (a bad CRC-32, data that does not inflate to its size), used to refuse every read of the sheet. Now only a read that gets to the fault (within about 1 MiB of text read ahead, or the entry's end for a CRC-32) is refused. Its error names the part and says what is wrong ("... is corrupt: bad CRC-32", or the encoding error). Round 69.

- A workbook's whole-sheet facts (used range, merged areas, array blocks, rules, protection) come from one streamed scan of the sheet. It types no cell and keeps no row, so a sheet's first read page or first cell write on a large sheet no longer decodes and types the whole sheet. On a made-up 5 M-cell sheet the first page takes about 0.6× the CPU it took and holds about 120 MB less; the first write takes about 0.75× the CPU and peaks about 130 MB lower. A page far down the sheet, read after the first, now reads the sheet's store to it, which the first page used to do. The scan counts the XML node limit per 1,024 rows; the sheet's store still counts it per part. `memory_held()` reports the facts kept as `sheet_facts`. Round 69.

- Rendering decks no longer keeps memory after everything is closed. The decoded pictures, the drawn backdrops and the fonts that slides are drawn with used to sit in a cache for the whole process that nothing cleared: after a made-up 200-slide deck with pictures was rendered and closed, about 300 MB stayed in use. Now each host (one per toolbox) owns its picture cache, bounded by `Limits.picture_cache_bytes` (64 MiB by default). The fonts are shared between hosts only while a host uses them. Ownership follows references: the toolbox holds its hosts until it is closed, each session holds its host until it is shut down or dropped, and the last one to go frees the host with its fonts and pictures. Rendered output is unchanged. Round 70.

- Word: `word_inspect` resolves each table once for all its cells, not once per cell (quadratic in a table's cells). The reply is unchanged. Round 70.

- `word_inspect` writes its reply once, straight from what it reads, instead of building it as a JSON tree, copying that tree into the reply and writing the copy out. A paragraph's effective formatting is written once per call for each style and direct formatting, and a cell paragraph's place in its table is looked up once instead of three times. A reply over the size budget is no longer held whole before it is cut. The reply is unchanged, byte for byte. Round 70.

## 0.13.8 -- v2026.12.18

### Added

- `WordStream`, `MarkdownChunks` and `PartReader`, with `EncryptedDocumentError`, `NotAWordPackageError` and `PackageLimitError`: a Word package's body read as Markdown where it lies (a path, a file descriptor read by position, or bytes not copied), every call with the interpreter released; docx-agent's `docx_agent.convert` is their public face.

- `WordStream.from_path`, `from_bytes` and `from_fd` take `comments=False`: with `comments=True` the reading lists the comments after the other stories, with the text each is anchored to.

- A deck can keep a redline. Open it with `redline="hidden-slides"` (or set the host's `redline` setting), and each save writes the slides changed since its base as hidden, marked copies at the end of the deck. The deck the tools see never holds the copies. A file's copies are taken out as it opens. A refresh always takes the copies out of the other editor's file, with or without a redline. After a refresh, a slide only the other editor changed is compared with their version. The host's `save` reports `redline` (`copies`, `removed`, `kept_from_file`). `redline(doc, "list" | "accept" | "off", of=...)` lists, accepts and turns it off. A redline of a Word document or a workbook is refused, naming pptx. A removed slide's copy no longer leaves behind a layout or notes master it brought in once the copies are taken out.

- The host's co-authoring refresh accepts the version another editor's save was made from as a token or as that file's bytes. Bytes are matched to a file this session saved, or to a version it keeps compared part by part (`docProps` stamps ignored). Bytes of a version this session never had are merged three ways: their changes land, and our steps that touch the same content are handed back, weighed from the last version another editor's refresh brought in, else from the oldest version kept. The answer reports `base` (`token`, `saved`, `kept` or `foreign`) and, for `foreign`, `history_from`. Both refusals of a refresh that names no usable base say to send `base` or `base_data`. Matching bytes against 50 kept versions of a 100-slide deck takes about 55 ms in a debug build.

### Changed

- A host (`ooxml_core.Host`) needs the font bundle. It checks the installed ooxml-fonts files against the ones this build was made with: the same names, sizes and SHA-256. If they are missing or differ, the constructor raises `ValueError`, which names the file and the release to install (`ooxml-fonts==X`). Before, a host without the bundle drew decks with the system's fonts, and a different release of the files was used without notice. ooxml-core now depends on one exact ooxml-fonts release (`ooxml-fonts==X`) instead of a minimum one.

- `ooxml_core.WordFonts` now needs the font bundle, as a host already does. Word measures a drawing's text (a chart, a metafile, a text effect) with the bundle's Office tables. If the installed ooxml-fonts files are missing or differ from the ones this build was made with, the constructor raises `ValueError` and names the release to install.

- Italic and bold-italic text is laid out with the italic cut's own advances where there is one, as PowerPoint lays it out where the cut is installed: Lato and Open Sans from the font bundle, and a deck's embedded faces or an application folder's. Where a family has no italic cut, italic text is laid out with the upright advances and drawn slanted, as before; a bold italic with no cut of its own takes the bold.
- Lato and Open Sans are laid out from the font bundle's own files, every character they draw at its own advance (the compiled-in tables held a sample of characters). Upright and bold layout is unchanged for the characters those tables held. The bundle's copy now wins over a copy in an application's font folder for every bundled family.

- Italic and bold-italic text in Office faces is laid out with the italic cut's own advances, as PowerPoint lays it out: Calibri, Arial, Times New Roman and Courier New (through their metric-compatible clones' italics), Cambria, Aptos, Garamond, Georgia, Palatino Linotype, Verdana and the other faces PowerPoint has whose italic cut is installed with Office. Before, they were laid out with the upright advances. Lines of italic text can break at different places. Faces with no italic cut (and Segoe UI) are laid out with the upright advances and drawn slanted, as before.

### Fixed

- Slides in Open Sans are laid out with Open Sans's own advances and drawn in Open Sans from the font bundle. Before, they were measured as Calibri and drawn in Arimo, so their lines broke in the wrong places. PowerPoint's line breaks of made-up text in Open Sans are matched at three sizes, two widths and four styles. Italic and bold-italic text is laid out and drawn with Open Sans's own italic faces.

- PowerPoint rendering: a slide, layout or master background picture set to tile (`a:tile`) is now drawn tiled in SVG and PNG, the way a shape's tiled picture fill already was. The picture keeps its own size and dpi, with the tile's scale, offset, alignment and mirroring. Before, it was stretched over the whole slide. A tile's `a:srcRect` crop is still not applied.

- Word: formatting is resolved once per table style region, not once per table row. Before, each row of a banded table style was resolved anew and kept until the document was closed. A huge table read as Markdown from the stream (`WordStream`) grew with the table, to about 1.4 GB for 200 MB of table XML, and was slow; its memory now stays flat. The Markdown is unchanged. A whole reading of a long table also no longer keeps an entry per row.

- xlsx reads deep in big sheets no longer slow down. A page of `xlsx_read`, and so each page of `read_cells`, used to pass the sheet again from its first row, so a page 99,000 rows down cost many times the first one and a whole read grew with the square of the rows. Now a page starts at its own first row. The store checks once per version that its rows are in order, and finds the shared formula group a cell names without passing the rows before. What a page gives is unchanged.

## 0.13.7 -- v2026.12.16.1

### Changed

- `xlsx_write_table`'s rows are read from the call's JSON text straight into cells, with no JSON tree of them built, copied or checked cell by cell; the record's digest and shape are written from the cells. With 50,000 rows of 10 columns in one call, the CPU fell from about 4.5 s to about 3.5 s and peak memory from about 772 MB to about 515 MB; for the same rows in calls of 500 rows the CPU fell by about a tenth. Replies, refusals, records and saved files are unchanged (phase 5, A3).

- `xlsx_set_cells`'s cells are read from the call's JSON text straight into items, as `xlsx_write_table`'s rows are, with no JSON tree of them built, copied or checked item by item. On 20 calls of 5,000 cells each, the CPU fell by about a tenth. Replies, refusals, records and saved files are unchanged (phase 5, A3).

### Fixed

- Word co-editing: an edit prepared while another writer's undo put a deleted paragraph back, and placed beside that paragraph, is now prepared again on the document as the undo left it. Before, it could be committed on a stale view, and its step then differed from the same edits run one after the other: a later undo could be taken back where the serial run refuses it as entangled, or a tracked deletion joined differently. Every undo path (`undo_step`, a co-authoring take-back) now marks what its changes touch, so an edit that read it is prepared again.

- A step taken back from under later ones (`undo_step`) leaves the later steps' states with the ids those steps first
  drew: a Word paragraph is no longer renamed, nor its textId repeated, by a later undo or redo that publishes one of
  those states.

- Word layout: a field whose instruction is empty or absent, or begins with a digit or punctuation other than `_`, `"` and `=` (`0`, `12`, `-`, `#`), draws nothing of its cached result, as Word draws it; a paragraph mark inside that result goes with it, so the text before the field joins the text after it, laid out under the last paragraph's properties (Word uses the first paragraph's properties with the last's space after; measured: `crates/ooxml-oracle/word/observations/field-results-word.json`). A field whose instruction begins with a letter (a field name, known to Word or not), `_`, `"` or `=` is drawn as before. Rendering, page counts and layout facts change; the text that reading, outlines and search return does not (it is read from the document, not the layout). Phase 5 F1, p5-w10.

- Word layout: the text after a right, centre or decimal tab now leaves the pen where that text ends, as Word does, so a later tab goes to the next stop past it (the hanging indent's stop, for example) and the line wraps where Word wraps it; a paragraph with a right tab before its hanging indent (legal-style numbered lists) no longer runs its first line past the right margin. A custom stop at the hanging indent's position now wins over the hanging stop. In compatibility mode 15 a stop past the right margin is held at it, as Word holds it: a right, centre or decimal one aligns its text to the margin (another tab after it on the line taking the text), and a left one ends its line, the text after it starting the next line; documents in earlier modes keep stops past the margin. Measured: `crates/ooxml-oracle/word/observations/tab-stops-word.json`. Rendering, page counts and layout facts change; the text that reading, outlines and search return does not (it is read from the document, not the layout). Phase 5 F1, p5-w11.

## 0.13.6 -- v2026.12.16

### Added

- Slide backgrounds: `ppt_set_shape` with a slide (`256`), layout (`L2`) or master (`M0`) as the target sets its background from `fill` (a colour, a theme colour, `none`, `inherit`) or `gradient`, as PowerPoint's Format Background writes it: a picture or gradient there is replaced and the picture released; `inherit` follows the layout or master again; a master's `none` is solid `bg1` and its `inherit` the theme's background fill, as PowerPoint writes them (measured). `describe` gives each master's, layout's and slide's own background as written (decision slide-background-tool-2026-12-15).

- `ppt_set_shape` target `all`: Format Background's Apply to All, as PowerPoint writes it (measured): every master takes the `fill` or `gradient` (`none` as no fill; `inherit` leaves the masters), and every layout and slide gives up its own background; Hide Background Graphics is left as it is (decision slide-background-all-2026-12-15).

- Which font folders Word's layout searches on a machine is now the Rust core's (ooxml-fonts' `machine` and `slowfs` modules), reached as `ooxml_core.user_font_dirs(font_dirs=None)`, `ooxml_core.word_font_folders(font_dirs=None)`, `ooxml_core.refresh_font_dirs()` and `ooxml_core.FONT_DIRS_ENV`. The rules are the ones ooxml-common held, unchanged. On macOS: macOS's four folders, Word's bundle, then Office's cloud-font families. Elsewhere: the usual system folders with the folders under them. Then the application's own folders (`font_dirs`, else `OOXML_FONT_DIRS`) with the folders under them. Each walk is kept per process while no folder in it has changed. The first time a folder, the module or the font bundle is on a slow file system (WSL's Windows drives, a network file system), a warning goes to the `ooxml_core.fonts` logger (phase 5, Python inventory PR 7).

- **Text as outlines in Rust** (phase 5, Python inventory PR 8): `LaidPages.outlined(pages, raster, *, width, height, selectable, glyphs)` and `PageRaster.outline(svg, *, selectable, glyphs)` write an SVG's text as the outlines of the glyphs resvg draws it with. The faces, passes, shaping and positions are those of the PNG. `ooxml_core.glyph_sheet(glyphs)` and `ooxml_core.embed_glyphs(svg, glyphs)` handle a glyph set shared by a document's pages (crate `ooxml-raster`, module `outlines`).

- `check` (include `facts`) lists text in faces the slide types off the theme per slide (`non_theme_fonts`: where, the face, its source, the face it replaces, and the fix), and a changing call lists those of the shapes it touched; `ppt_format_text` `font: "theme"` takes typed faces out so the text inherits again, and an empty `font` is ignored with a note instead of writing an empty face (decision typed-face-fact-2026-12-15).

- `check` lists runs set in a symbol font (Symbol, Wingdings 1-3, Webdings) as their latin font without a symbol font (`latin_symbols`: where, the face, the characters and the Unicode they stand for, and the fix); a changing call lists those of the shapes it touched. PowerPoint draws them as symbols, so they are listed but not counted as problems. The fix is `ppt_format_text` `symbol_font`, new, which writes them as PowerPoint's Insert Symbol does (their codes under the symbol font), so they read as symbols and survive a font change (decision latin-symbols-2026-12-16).

- `check` and `ppt_render` say when PowerPoint would draw an empty box for a private-use character (U+F0xx, a symbol font's code): `missing_glyphs` lists each shape or table cell, the character and the font that lacks it (the run's symbol font, else its latin font), and `ppt_render` warns about the same characters, so a wrong symbol no longer goes unnoticed (round 66, T2).

- `ppt_set_text` and `ppt_add_shape` runs take `symbol: "Wingdings 2 F098"` (a symbol font and its hex code; its run's text `""`), and `ppt_edit_table` `set_cells` takes a cell `symbol` written before its text: the character is stored as PowerPoint's Insert Symbol stores it, so it shows as that symbol in PowerPoint and as its Unicode equivalent where the viewer lacks the font. `ppt_read_slides` geometry lists each shape's symbols as `{font, char, as}`, `as` the Unicode it stands for (round 66, T2).

### Changed

- Every tool call costs less CPU around its handler. The host no longer makes deep copies of a call's arguments for its log record, its checks, its refs, its datasets access or a panic's reply. It keeps one copy, the way out of a refusal. The record's digest is hashed as it is written. On 50,000 rows written through `xlsx_write_table` in 101 calls, the host's share of the call fell from about 39% to about 19%, and the calls took about 25% less CPU. Replies, refusals and log records are unchanged (phase 5, A1).

- Rows appended to an Excel table (`xlsx_write_table` at `t:<table>`) cost the same on every call, however large the table has grown. Before, moving a totals row made each append read the whole sheet again and parse every formula of the workbook. On 100 appends of 500 rows to a table with a totals row and a calculated column, the CPU fell from about 52 s to about 4 s, and peak memory from about 720 MB to about 230 MB. Writing a block of cells also costs less, because each new cell is made once and a date's cell format is derived once per call. Replies, refusals and saved files are unchanged (phase 5, A2).

- Writing a block of cells to rows a sheet does not have yet (`xlsx_write_table`, `xlsx_set_cells`) builds each new row once with all its cells in it, instead of rebuilding the row cell by cell. With 50,000 rows of 10 columns, the CPU for one call fell by about a fifth, and for the same rows in 101 calls by about a seventh. Replies, refusals and saved files are unchanged (phase 5, A3).

- A block of cells (`xlsx_write_table`, rows appended to a table) is now checked once per sheet and row, not once per cell. A cell's address is written only where a reply or a refusal names it. A row the sheet does not have yet is read once, and a sheet with no protection, no free capacity rows and no write policy is checked once. With 50,000 rows of 10 columns, the CPU for one call fell by about a sixth, and for the same rows in 101 calls by about a fifth. Replies, refusals and saved files are unchanged (phase 5, A3).

- A call's arguments are taken without being copied: what passes as given moves into the accepted arguments, and the call as given is kept as its JSON text, read back only when a refusal names it. Numbers in a call's digest and in cells are written in place. With 50,000 rows of 10 columns, the CPU for one call fell by about a fifth and its peak memory by about 330 MB; for the same rows in 101 calls the CPU fell by about a fifth. Replies, refusals, records and saved files are unchanged (phase 5, A3).

- Writing many rows costs less per cell: each new cell is built at once, with its names and short values shared, and its reference and value written in one buffer. Rows' plain-write notes are kept once per row, and a sheet that had no rows is not measured again over every row it was given. With 50,000 rows of 10 columns in one call, the CPU fell by about a fifth; for the same rows in 101 calls it fell by about a sixth. Replies, refusals, records and saved files are unchanged (phase 5, A3).

- **Case-insensitive matching folds as Python's `str.casefold` everywhere** (decision casefold-everywhere-2026-12-15). Word style names, bookmark and field names, built-in style names by language, key and column lookups, `check`'s number phrases and scales, the assets catalogue's words, hyphenation word lists and language detection used to fold case in one of three ways. They now share one rule: Python's full case folding, over every character, as CPython 3.12 folds it. Text that holds a word-final capital sigma (`Σ`), a ligature (`ﬁ`), the micro sign (`µ`), a long s (`ſ`), Greek letters with iota subscript, Cherokee, or a letter newer than Unicode 15.0 now matches as 0.1 matched it. Before, some of these did not match the same name typed in another case. Other text is unchanged.
- A Word style name holding a character Python does not print (such as a no-break space) is quoted in messages as Python's `repr` writes it (`'Cell\xa0text'`). A malformed number in a Word table width, or in a slide id, is read only where Python's `float()` or `int()` would read it (`1__0` is no number).

- **The remaining Python-behaviour helpers have one home each** (decision helpers-one-home-2-2026-12-15). Each now gives CPython 3.12's answer. This changes only messages and values built from unusual input:
  - In a message, a list or object value is written as Python writes it (`['a', 1]`, not `["a",1]`). This covers a refused Word block's identifiers, a workbook catalogue's field names and a chart series named by a list. A large float is written as Python writes it (`1e+20`).
  - A number read from text is read exactly as Python's `int()` and `float()` read it. This applies to a Word attribute, a table width or a slide id. `1_000` is 1000. Decimal digits of other scripts (`١٢`) are read. A number padded with the separators U+001C to U+001F is no number: CPython refuses it, although `str.isspace` counts them as white space. Part 1 (p5-g1) had stripped them.
  - Word refusals and `check` messages quote text holding a line break or control character as Python's `repr` quotes it (`'a\nb'`).
  - Point sizes in `check` and table messages are written with Python's `%g` at every value.
  - The tags suggested for an unknown Word language rank ties as Python's `difflib.get_close_matches` ranks them.
  - A font name holding `&lt;`, `&gt;` or `&quot;` in a rendered SVG's font list is read back whole.

- **A call on its own, a `batch` op and a `read_batch` op are admitted in one step** (phase 5, G2). The step reads the tool's name, checks the roles, takes the arguments and refuses a changing op in `read_batch`. So an op's refusal is now the same call's refusal on its own, at its field in the op:
  - A refused op whose tool name was read as another name (`deck.toy_set` read as `toy_set`) has a way-out call that names the tool as read, as a call on its own always did.
  - A `batch` or `read_batch` op with an unknown `action`, or a `key` its tool does not take, is refused in the host's words, as the call on its own is (`…; did you mean 'delete'?`).
  - A `read_batch` op whose action needs a role the session lacks is refused at `arguments.action`, as a `batch` op is. It was at `action`.

- **The fonts decks draw and measure with are kept within 128 MiB per process** (phase 5, G3). Each set of deck font folders a `Host` is given (`deck_font_dirs` with the font bundle) is still read once and shared by every host with the same folders. Before, every set was kept for the life of the process, and each one held all of its font files' bytes, the bundle's 21 MB included. Now the least recently used set is dropped once the sets kept pass 128 MiB. A host still using a dropped set keeps it. A later host with those folders reads them again. A process with one set of folders, the usual toolbox, reads them once as before.

- **A search of the asset catalogue on a host with none says how to offer one** (phase 5, G4). `word_find_asset` or `ppt_find_asset` on a host without a catalogue is now refused with the `assets` setting named: `Host(assets=(folder, index))`, and `asset_kinds` to choose which formats offer it. The reply carries `details.setting = "assets"`. Before, it said the tool was "not supported in the Rust host yet". A toolbox never shows this, because it lists the search only when a catalogue is set.

### Fixed

- **Slide text in a face the render lacks** (decision glyph-positions-absent-faces-2026-12-15): text in a face that is
  neither embedded nor metric-compatible with a bundled face, but whose PowerPoint widths are measured (Aptos,
  Trebuchet MS, Gill Sans MT, Tahoma, Verdana, ...), is drawn with each glyph where PowerPoint puts it, instead of at
  the stand-in face's own advances. Lines no longer end short or, when justified, run past their box. The SVG gives
  such a span one `x` for each character, about 8 bytes a character. Underlined or struck-through text, a face that
  only a stand-in's table measures (such as Open Sans), Word's pages and the agent view are unchanged.

- A `batch` op that shows images (a render before the batch's last change, or a read after it) has its images in the batch's reply, in op order, with their files for the application. The summary says how many follow. Before, a batch dropped them. Each image is counted once against the session's and the round's image budgets when the batch is published, and a later op in the batch sees the images that earlier ops showed when it checks the budgets.

- Word: a measure written as a decimal number without a unit (`w:gridCol w:w="4514.5"`, `w:sz w:val="21.0"`, `w:ind w:hanging="0.9999999999999964"`, as some exporters write them) is read as Word reads it, cut toward zero, in the layout, the drawing and the tools' reads alike. Before, it was read as absent: a table's columns came out at no width (text one character to a line), a two-column section's columns likewise, and sizes, indents, spacing and row heights fell back to defaults, so such documents laid out pages longer than Word's.

- **HTML-style autospacing in table cells**: a cell paragraph with automatic space before or after
  (`w:beforeAutospacing`, `w:afterAutospacing`, as documents saved from web pages and some exporters write it) no
  longer keeps 14 pt at the cell's top and bottom. As measured in Word, the cell's first block gets no autospaced
  space before and its last block none after; every other autospaced side keeps 14 pt, beside nested tables and
  top-level tables too. Rows are as tall as Word's, so such documents no longer lay out pages longer than Word does;
  drawings, page breaks and layout facts follow. The paragraph's stated spacing (`word_format`, `describe`) is
  unchanged.

- **Hidden paragraphs take no room**: a paragraph whose mark and text are all hidden (`w:vanish`, written or through
  a paragraph or character style) no longer keeps an empty line and its spacing on the page. As measured in Word, it
  takes no room at all when hidden text is not printed: no line, no space before or after, no page break before,
  no break of its own. A list still counts it, the paragraphs beside it still read it for their contextual spacing,
  and a table cell's last paragraph stays an empty line. Documents with many hidden paragraphs no longer lay out
  pages longer than Word does; drawings, page breaks and layout facts follow. Hidden text before a shown paragraph
  mark still draws an empty line, as in Word.
- **`check`'s `empty_paragraphs` reports what the page shows**: a paragraph that is hidden and shows nothing is
  passed over (it is no blank line and does not split one run of blank lines); a paragraph holding only hidden text
  before a shown mark is now an empty paragraph, since the page draws a blank line there.
- Not yet as Word: shown text before a hidden paragraph mark (Word joins it to the next paragraph's first line), and
  a hidden paragraph holding a section break (Word starts no page there); both lay out as before.

- **A face the machine lacks is laid out as Word lays it out**: a run in a face that is neither installed nor
  embedded, and has no substitute named, is now laid out and drawn in Calibri (its open twin Carlito where Calibri is
  absent), or Cambria (Caladea) where the document's font table calls the face roman or does not list it, as measured
  in Word -- whatever the document's default face, theme or styles say. A face the font table gives an installed
  `w:altName` is drawn in that face. Before, such a face was laid out in Liberation Sans or Liberation Serif, so
  documents in an absent script or display face broke lines and pages differently from Word. The coverage report names
  these substitutions `word_default` and `alt_name`. Measured in Word for Mac; Windows Word is not yet probed.
- **Symbol bullets are drawn without the Symbol face**: a list bullet (or any text) in Symbol, Wingdings or another
  symbol face the machine has no copy of is now drawn as the Unicode character it stands for (the U+F0B7 bullet as
  •), in the body and in table cells alike. Before, nothing was drawn where the face was missing, and a wrong glyph
  where an installed copy lacked the code.

- **Table rows at the page's foot break where Word breaks them** (measured in Word, 44 made-up cases in compatibility
  modes 15, 14 and none):
  - A page or column break inside a table cell takes no room and breaks no line, as in Word: the text before and
    after it stays on one line. A repeated header row holding page breaks no longer draws empty lines on every page.
  - The first line of a split row's part on the next page no longer keeps the space after of the paragraph above
    it; only what of its own space before goes past that space stays.
  - A row of exact height is never split; it moves to the next page whole. A row whose lines all fit but whose
    at-least height does not moves to the next page whole, and a split at-least row's part on the next page is at
    least that height.
  - In compatibility mode 15, a cell paragraph that keeps its lines together (`w:keepLines`) is not split by the
    page's foot; it moves with its row's part to the next page.
- Not yet as Word: a table nested in a cell is not split between its rows at the page's foot (the outer row moves
  to the next page whole).

- **Floating tables (`w:tblpPr`) at the page's foot break where Word breaks them** (measured in Word, 26 made-up
  cases in compatibility modes 15, 14 and none):
  - A floating table taller than the room left is split at the page's foot as a table in the flow is: the rows (and
    lines of a tall row) that fit stay where it is positioned, the rest go on at the next page's top, and the text
    after the table goes with them, below or beside that part. It is no longer moved whole to the next page, drawn
    past the page's foot, or followed by a blank page.
  - Positioned against the margin or the page, a floating table never reaches past the page's bottom edge: it is
    moved up until it ends there.
  - Below compatibility mode 15, a floating table against the margin or the page keeps on its page as many rows as
    fit in the room below the paragraph after it, drawn where it is positioned; when all fit it is drawn whole,
    even past the bottom margin.
  - In compatibility mode 15, a floating table's row is split at the page's foot even when it may not split
    (`w:cantSplit`), as Word splits it.
- `render` no longer reports the `pagination` approximation "a floating table ... that reaches below the bottom
  margin ... is drawn whole where it is positioned": such a table is now laid out as Word lays it out.

- **Tables nested in a cell break at the page's foot where Word breaks them** (measured in Word, 29 made-up cases in
  compatibility modes 15, 14 and none, all drawn alike):
  - A nested table taller than the room left is split as a table in the flow is: the rows that fit stay on the
    page, a tall row keeps the lines of each of its cells that fit, and the rest goes on in the outer row's part on
    the next page (over as many pages as it takes), with two levels of nesting and with text before or after it in
    its cell. The whole outer row is no longer moved to the next page.
  - The nested table's own rows keep their rules: a row that may not split (`w:cantSplit`) or has an exact height
    moves whole to the next page, and so does one whose lines fit but whose at-least height does not. Its header
    rows are not repeated on the next page (the outer table's still are). Where nothing of the cell fits, the outer
    row moves whole, as before.
- **A table row whose at-least height (`w:trHeight`) does not fit in the room left on the page moves to the next page
  whole** instead of being split, as Word moves it; a row whose at-least height fits is still split.
- Not measured, unchanged: a nested table in a cell merged down across rows is still moved whole with its row.

- **A Word document's text is measured with its family's regular face where the fonts folder's bold cut calls itself
  regular.** Some fonts folders hold bold cuts that name themselves the regular face and set the regular style
  bits; only their weight (`OS/2` usWeightClass 700) marks them bold. Such files are typically the bold instance of a
  variable font left with the regular instance's names. The catalogue no longer lets such a file stand in for
  the regular face:
  - Where a family's faces in one folder claim the same style, the one whose weight is nearest the style's (400
    regular, 700 bold) is used.
  - A face of weight 600 or more that calls itself regular is the family's bold face when no face of the family
    says it is bold and a lighter face is there for regular. A family whose only face is heavy (an Arial Black)
    keeps it as its regular face.
  - Lines no longer wrap a word early with every character measured bold, and a bold run uses the bold cut.
  - The rest is unchanged: the first folder's face still wins over a later folder's, and Word's bundle copy of a
    family Word prefers from its bundle still wins.
  - No Word recording was made: Word sees only faces installed on the machine. Word's own PDF of a document set in
    such a family shows the regular face's advances.

- Word pages place text around drawings wrapped top and bottom as Word does. When a paragraph's first line moves below such a drawing, the paragraph's own space before moves below the drawing too, and a drawing lying only in that space before also moves the paragraph. In a document with a section of several columns, each drawing on a page is now positioned from where its paragraph lands once the drawings above it have pushed the text down, as on every other page. A document separated by thin rules now has Word's page count (Phase 5 F1).

- Slides draw a run's symbol font (`a:sym`) as PowerPoint does. A private-use character such as U+F098, which Insert Symbol writes, is laid out and drawn in the run's symbol font and nowhere else: a circle from Wingdings 2, not the theme font's fallback. Where the server has no copy of the symbol font (Linux), the character is drawn as the Unicode symbol it stands for, at the font's measured widths. Every other character in the run keeps its latin font, as in PowerPoint. `ppt_read_slides` geometry lists the font under `faces.symbol` (round 66, T2).

## 0.13.5 -- v2026.12.14

### Changed

- **A long field no longer refuses its whole export** (data tools, round 65 L1). A field (a CSV
  field, a JSON value) is read whole up to `max_field_bytes`, now 2 MiB (was 32 KiB). The
  application raises or lowers it with its `Limits.max_field_bytes`. Past it, the export is
  refused with the field's whole length (read on to its end, nothing kept), its record and its
  column's name. The refusal's details give `limit`, `given`, `setting`, `record` and `column`
  (the message used to give the bytes read when reading stopped, and no column name).
- A record (a CSV line, a JSON item) is bounded by `max_record_bytes`, 32 MiB, and never by less
  than `max_field_bytes`. That is the bound JSON records had before (`max_columns x
  max_field_bytes`), now under its own name and applied to CSV records too. A record past it is
  refused with its whole length.
- `data_query` marks a text cut in its reply with a final `…`. `cut.long` lists up to 5 cut
  texts as `[row, column, whole length in characters]`. A row longer than the whole reply's
  budget has its texts cut to fit, where it used to be given whole past the budget.
  `data_distinct`, `data_search`, `data_profile`, `data_group` and `data_join` mark their cut
  values the same way.

### Fixed

- A deck's refresh (`Session::refresh`) names only shapes, slides, layouts and masters in `blocks` and in each handed-back step's `blocks`. It uses the changes feed's addresses: `<sldId>.<local>`, `s:<sldId>`, `L<n>`, `M<n>` and their shapes. A changed package part (`docProps/app.xml`, a theme, the presentation's settings) is listed in `parts` only. Our own save of a version, coming back unedited, is no change: the save brings `app.xml` up to date and the version keeps it as opened (round 65, P1).

## 0.13.4 -- v2026.12.13

### Added

- Decks: `ppt_set_shape` `fill` takes an image blob (`"b2"`), which gives the shape a picture fill (round 63, R4). A shape that already has a picture fill keeps its stretch or tile and its crop. `ppt_add_picture` with `target` on a plain shape (not a picture, not a placeholder) does the same, with a warning.
- `ppt_read_slides` geometry gives `ole: true` on an OLE frame, `media` on a picture that only its `p14:media` makes play, `mode` (`stretch` or `tile`) on a picture fill, a table's `cells` (at most 50 rows × 20 columns and 200 characters a cell, with what was cut in `cells_cut`), and per shape the `faces` its text asks for (latin, east_asian, complex, bullet), each `installed`, `substituted: <face>` or `missing` as this server draws it (round 63, R4 and R5).
- `render` warns once for each face its slides ask for that the server does not have (round 63, R5).

- `xlsx_format`: `hide_rows: false` saves `filter`'s criteria without hiding or showing any row (the rows they exclude listed as `would_hide`; Excel shows them until Data > Reapply, measured); targets take a table's cells at its current range, `t:Orders`, `t:Orders/header` (or `[#Headers]`) and `t:Orders[Qty]` (the column's data cells); `like` takes a whole column (`Stock!D:D`), whose format and width go onto every target's columns, cell targets too.
- `xlsx_rows_columns`: `order` puts the span `lines` names in a new order in one move (`lines: "A:C", order: ["C", "A", "B"]`), one undo step, every reference following as Excel's single moves; a delete that takes a merged area's first cell lists the value Excel drops there (`merged_values_dropped`).
- The cells one `xlsx_set_cells` or `xlsx_write_table` call writes are the session's `Limits.max_cells_per_write` (5,000 by default); `Limits.max_pages_per_render` (4) is read by the host too.

- `xlsx_read` of a range, whole columns or rows lists, on its first page, the cells past the
  values (the used range) inside the range asked for that hold a note or link asked for
  (`annotated`, at most 100, the rest counted in `cut.annotated`), and with `merges` the
  merged areas there (round 63, R2).
- `describe` gives each sheet's AutoFilter (`autofilter`, `filtered` while it has criteria), a
  table's own (`autofilter: false` for a table without one, `filtered`), and a protected
  sheet's `allow` list in `xlsx_manage_sheets protect`'s words, with `password: true` where it
  has one; never the hash (round 63, R2, R3.4).
- `HostSession::read_cells`: every cell of a workbook target, whole, over `xlsx_read`'s pages,
  one version's (round 63, R3.7).
- Every workbook tool's `details.code` refusal reasons are listed in one place
  (`ooxml_tools_sheets::codes`), checked in debug builds (round 63, R3.10).

- `data_open` takes `delimiter` (`,`, `;`, `|` or `tab`) over the one found, and `|` is found
  among the delimiters (round 64 D1).

- `data_join` counts parents by their children in one call (round 64, D2): `right_where`
  filters the right's rows before they join (a left join keeps every left row, matched only
  with the rows that pass), `kind: "anti"` gives the left rows without a match, and
  `group_by` and `measures` group the joined rows as `data_group` does, with paging, caps and
  `id` (each kept group sourced at its joined rows). An anti join's `where` on a right column
  is read as `right_where`, with a note.
- `count_distinct` is a measure of `data_group` and `data_join` (`distinct` read as it).
- `HostSession::with_tools`: the tools the application sends the session's model; a refusal
  names another tool as its way out only where the session offers it
  (`HostSession::offered`, `ooxml_tools::offered::Offered`). A data tool's refusal of a
  dataset named where an export goes names `xlsx_read`/`xlsx_derive` only where they are
  offered; with the data tools alone, its way out is the data call that kept the dataset.

- The data tools' kept datasets record the SHA-256 the application registered a file with as
  `registered_key` in their provenance (a zip's key for its members; `right.registered_key` for
  a join's other export), and `data_open` lists it on each export entry. It is left out where no
  key was registered (round 64, F3).
- `ooxml_data::locales::KNOWN` and `LANGUAGES`: the locale tags whose decimal mark, grouping
  mark and date order the data tools know (CLDR 47), public; `data_locales()` and
  `data_languages()` give them to the Python facade (round 64, F2).

### Changed

- Deleting a shape (`ppt_arrange delete`) also removes the slide's animations and media timing that target it, as PowerPoint does; a deck left with timing that targets a deleted shape opens in PowerPoint only after a repair. Replacing the image of a video or sound picture (`ppt_add_picture target`) makes it a still picture: its media and timing go, and so do the media parts nothing else uses.
- `render`'s cap on slides per call is `max_pages_per_render` (default 4). The refusal carries `limit`, `given` and `setting`.

- **A table, chart or reference from a workbook serves saved values Excel may recalculate**
  (round 63, R1). Word's `word_insert_markdown` and `word_edit_table` `from`, a deck's
  `ppt_add_table` and `edit_chart` `from`, and a text's references no longer refuse a workbook
  region with `stale_saved_values` when a formula's saved value is unverified (a workbook the
  tools wrote, one in manual calculation, one asking for a full calculation, one another
  application saved). They place the saved values, as `xlsx_read` serves them. A formula with no
  saved value is placed blank. The reply warns once per source: how many cells by state, as
  `xlsx_read` marks each (`invalidated`, `cached_unverified`, `absent`), the first 10 cells and
  how many more, and the `xlsx_read` that shows each cell's state. Nothing is marked in the
  document. Values are still never recalculated.

- The eight data tool definitions say each thing once: nested fields whose name says it
  carry no description, the export notation is given in `data_open` only, and the paging, table,
  filter and keeping wording is shorter. No field or default changed (round 64, F6).
- An export's `key` is documented: it is the store's content key, the BLAKE3 hash of how the
  export was read and of its bytes as read. It is neither the registered name nor the file's
  SHA-256 (round 64, F3).

### Fixed

- **A `;` export with decimal commas keeps its header when one record has an extra field**
  (data tools, round 64 D1). The delimiter is decided on the header and the records together:
  a count that holds for the header and every record but a few (the extras kept in `extra_rows`)
  beats one that holds only once the header is passed over, as decimal commas give `,`. A close
  call is warned of, naming both delimiters and the `data_open` call with `delimiter` that reads
  it the other way. The import rules move to version 8, so every export is read again once.
- A text column's `date_order` and `decimal` are given only as its values that read as a type
  settle them, or as the caller fixed them, each with its `_by`; a day-first column with a
  placeholder no longer says `mdy` (round 64 D3).
- Lines passed over above the header are given whole up to 200 characters; a longer one is cut
  there and ends in `…` (was 40 characters, unmarked; round 64 F4).
- A file whose name says no format (none, or only `.zst`) is typed by its content, decompressed
  first: JSON in an extensionless `.zst` reads as JSON. When the name says one format and the
  content starts as the other, the name decides and a warning says so (round 64 F5).
- "opened with the default readings" is said once per export per session, again only after a
  `data_open` read it otherwise (round 64 F7).

## 0.13.3 -- v2026.12.12

### Added

- **Exports in other encodings, and imperfect CSVs** (`data_open`, round 62 B2 and B3). The import rules move to
  version 7, so every export is read again once.
  - Encoding: a byte-order mark (UTF-8, UTF-16LE, UTF-16BE) wins. Otherwise the `encoding` given (any WHATWG
    label: `windows-1252`, `utf-16le`, `shift_jis`, ...). Otherwise, for CSV and TSV, UTF-16 found by its NUL
    bytes, then UTF-8, then Windows-1252 when the export is not UTF-8. A UTF-16 JSON export with a mark is read
    too. An export that is not UTF-8 says `encoding` and `encoding_by` (`bom`, `given`, `detected`, `fallback`).
    One that mixes UTF-8 with other bytes is refused at the byte, and the `try_call` gives
    `encoding: "windows-1252"`. Before, anything not UTF-8 was refused.
  - Lines above the header (a title, a "generated on" line, blanks) are found by the records' widths and passed
    over: `skipped_lines` and `skipped` (the lines' text). `skip_lines` says it instead
    (`skip_lines: 0` reads the first line as the header; a `header_line` sent is read as `skip_lines` one
    less, with a note). A record that does not read in the first 20 lines is
    refused with a `try_call` that passes over it.
  - A record with more fields than the header keeps them as columns `_extra1`, `_extra2`, ..., reported as
    `extra_rows` and `extra_records`. Before, it was refused.
  - `blank_values` on `data_open`, and on a `read` entry for one column, reads the values it names as blanks
    (matched as written, white space around them ignored). Each column's readings count them (`blank_values`).
    There is no default list.
  - A column whose values mostly read as one type but is text says why in its readings: `text_because` with
    the type, how many values are not of it, and the first three with their records.
  - A `read` with `as` whose values read two ways that nothing settles (a decimal mark, a date order) is refused
    `ambiguous`, with the two readings and the call that gives one. It was an internal error before.
  - A `read` with `as` and values that are not of the type is refused naming the values and their records,
    and the reading only where it mattered. The `try_call` adds them to that entry's `blank_values`. The
    message says `as`, no longer `as_type`.

- `describe` takes `doc` as optional. Without it, `describe` answers for the session alone: `documents` lists each open document's id and kind, followed by the kept datasets (`datasets`) and the registered exports (`exports`), each in the same form `describe` of a document lists them. A key is sent only when there is something to list, and the summary counts what is there. With a `doc`, the reply is unchanged.

- When a JSON export's root is one row (its records wrapped in one object), the data tools read the records' table by default: the root's child table with the most rows. `data_open` lists it as `default_table`.
- `data_join`'s `right_table` defaults to `left_table`'s parent within one export, so a grandchild table joins its parent without naming it.
- A data tool's `table` (and `left_table`/`right_table`) may name a table by the unique last parts of its name (`lines` for `root.value.lines`). When several tables end that way, the tool refuses as `ambiguous` and lists their full names.

- `register_data(name, path, key=None)`: with `key`, the SHA-256 hex digest the application holds for the registered file, an export whose store was built before reopens from `data_dir` without reading the file (about a millisecond on a small export), even when the file is gone. The key is trusted and never checked: a wrong key opens the stores recorded under that key.
- `data_open` of a zip with more data exports than may be open (32) no longer refuses. It lists the zip's members a page at a time (`members`: export, bytes, kind; `cursor` reads on) and opens none; open one as `zip/member`.

- `data_query`, `data_group`, `data_join` and `data_distinct` take an optional `id`: the whole answer, every matching row and not only the reply's page (the first `limit` rows when `limit` is given), is kept as the dataset `d:<id>`, up to the values one dataset holds. Past that, the call is refused with the `limit` that fits. A kept dataset is listed in the reply's `datasets` and by `describe`, and later calls read it like any other (`xlsx_write_table` and `xlsx_derive` `from`, `d:<id>/#9:#16`). Each value's sources give its record (`orders.csv/root#12`), or, for a group or a distinct value, the filter selecting its records and their count. The dataset's `provenance` gives the recipe: the tool, the call's arguments, the export, its content key, the table and the rows matched. A data tool given a `d:` name instead of an export is refused with the way out (`xlsx_read`, `xlsx_derive`).
- `HostSession.register_data(name, path, options)`: `RegisterOptions.locale` is the user's locale for that export alone, and the session's locale stays its documents'. From Python, `register_data(name, path, locale=...)` takes a `Locale` or a BCP 47 tag.
- A BCP 47 tag given as the data tools' locale (`session(data_locale="nl-BE")`, `register_data(..., locale="nl-BE")`) now reads its decimal mark, grouping mark and date order from the Unicode CLDR (release 47; 29 locales, a bare language its default region's). Before, a tag alone read en-US's ways. An unknown tag is refused at registration, naming the known tags and the `Locale(...)` way out. A session's own unknown tag decides nothing for the data tools, and its documents still take it.

### Changed

- A CSV or TSV column whose cells are all JSON objects or arrays is kept as a text column beside the columns and tables its JSON makes, and its reading says `json_parsed: true`. A `read` with `as: "text"` on that column leaves its JSON unread.
- In a JSON export, a record's child tables are now listed depth first, in the order their arrays first appear (`root.rules`, `root.rules.ports`, `root.tags`). Stores built under the old order are rebuilt once, because the JSON reader's version is part of the import's recipe.

- The data tools' filters take `ne`, `not_in`, `not_contains` and the strict `gt` and `lt` (also written `!=`, `<>`, `>` and `<`). A blank meets none of them, as in SQL: only `blank` finds blanks. A filter's `value` and `values` take JSON `true` and `false` as well as text and numbers.
- `data_distinct` past 100,000 distinct values no longer refuses. It gives the most frequent values, each with its exact count (every value in more than one in 100,001 of the matching rows is listed), and says `total_at_least: true`, with a warning that the total is a lower bound.
- `data_profile` gives each column's `top`: its 5 most frequent values with their counts. Past the cap of distinct values, `top` lists only the values in more than 5% of the rows. A 1M x 12 profile and a top-10 sort are several times faster: chunk statistics stand in for reading where they can, and a sort reads only the rows that can make its page.
- `data_group` without `sort` gives the largest groups first. Past its most groups, the refusal's `try_call` is a call that runs: `data_distinct` of a single `group_by` column, or the grouping by one column fewer.
- A column named in another case (`Region` for `region`) is read as that column, with a note. A misspelt one is refused with `did_you_mean` and a `try_call` with the closest name.
- A `limit` past 500 gives 500 a page with a note, instead of a refusal.

- Past the open limit (32 exports), opening another export closes the least recently used one, never one the same call opens, and names it in the reply's warnings. Before, the open was refused.

- The data tools' replies leave out the envelope fields that say nothing: `doc` and `version` (a data tool names no document), and `changed`, `created`, `removed`, `renamed`, `warnings`, `checks` and `next_cursor` when empty. `total` is said once, in the envelope beside `next_cursor`: no longer also in `data`. Read a page's total and its next cursor from the reply itself, not from `data`.

### Fixed

- A JSON export whose records sit inside one object (`{"value": [...]}`, `{"data": [...]}`, `{"d": {"results": [...]}}`) is now read one record at a time, the same as an array of records. Opening one used to take memory several times the export's size, and some of it was not returned. A pretty-printed object over several lines, which used to be refused at line 1, now reads too.
- Opening an export whose store is already in the data directory now only hashes the export and never parses it again.
- A data tool's `read` that names a column or table the export does not have is now refused with the names it has, instead of failing as `internal`.

- `data_close` gives the closed export's memory back at once. Before, its decoded column chunks stayed in the chunk cache until newer chunks pushed them out.
- An open past the limit of a zip with more data exports than may be open said "close  first", and its `try_call` closed `""`. Such a zip now lists its members instead (see Added).
- A registered file that is gone, with no store of it kept, is refused as `not_found` naming the export, rather than `internal`.

## 0.13.2 -- v2026.12.11

### Added

- The data tools run on the host: `data_open`, `data_query`, `data_profile`, `data_distinct`, `data_search`,
  `data_group`, `data_join` and `data_close` query CSV, TSV, JSON
  and NDJSON exports, alone or in a zip, without loading them into a workbook. They are offered when the host is
  given a data folder (`Host` settings `data: {"dir": ...}`), and `tool_specs("data")` gives their definitions.
  Without the folder, a call of one is refused, and the refusal names the `data_dir` setting.
- `HostSession.register_data(name, path)` registers an export under the name the tools take. The model never sees
  the path. `describe` lists the registered exports and the open ones, with their kind, tables and rows.
- `Host.session(data_locale=...)` sets the user's locale for the data tools. It decides a column that reads both
  ways, and only when it is given. `HostSession.stop()` stops an export's import at its next chunk.

- Decks can be made neutral samples (round 61): `set_properties clear: true` takes out every property that names a
  deck's people or origin (every core property, the last modifier included; company, manager, hyperlink base and
  template; custom properties, custom XML data, revision information, the thumbnail) and lists what it cleared;
  `ppt_read_slides` geometry shows a shape's alt text (`alt_text`, `alt_title`), its click link (`link`) and whether
  a picture plays media (`image.media`), and `ppt_set_shape` sets or removes them; `replace_text` replaces inside
  SmartArt nodes (data model and drawing) instead of failing the call; a comment author no comment names any more
  is dropped from the authors part, and the part with it when it lists none (after deleting comments or a commented
  slide). A Word document refuses `clear` with the call that sets each property instead.

- `describe` of a workbook takes `max_tokens`, its token target: 3,000 by default, at most 60,000, where every region
  and column comes back when it fits (0.1's `catalogue(max_tokens=60000)`). A cut catalogue names it in `cut.next`.
- `describe` lists the tables first, Excel's and then the declared ones, and never cuts them: a tight catalogue leaves
  out detected regions only. Declared tables came last before and went to `cut` first.
- Each sheet in `describe` gives `widths`, the widths its columns are given, by run (`{"B:B": 42}`), in characters as
  `xlsx_format`'s `width` takes them (the width given back gives the column the same width).
- `xlsx_format` with `like` on whole columns gives them the width of the cell's column too (or the default width,
  where that column has none of its own).

- `xlsx_format` sets an AutoFilter (round 61): `autofilter: on` on a header row target (Stock!A1:F1) puts the
  filter buttons over the header and the rows below it; on a table's header row it sets the table's own filter.
  `filter` gives criteria per column (by header or letters): a value list (`values`, `""` the blank cells, dates as
  whole days) or Excel's custom comparison (`op`/`value`, a second `op2`/`value2`, `or`). It is written as Excel for
  Mac writes it (`autoFilter`, `filterMode`, the hidden `_xlnm._FilterDatabase` name; a table's in its part), and the
  rows the criteria exclude are hidden, because Excel does not apply saved criteria when it opens a file. The reply
  lists the hidden and shown rows as runs, bounded with counts. `autofilter: none` takes the filter away and shows its
  rows (a table keeps its buttons; its criteria are cleared).

- **Merged cells, sheet protection and hidden rows and columns in the workbook tools** (round 61,
  r61-merge), as Excel for Mac writes them (measured: `excel/observations/merge-excel.json`):
  - `xlsx_format` `merge: true` merges each target range: only its first cell's value stays and
    the reply lists every value dropped (`dropped`, with a warning); every cell takes the first
    cell's format. `merge: false` splits the merged areas the targets meet, changing no cell, as
    Excel's Unmerge does (`like` with the first cell gives every cell its format). A write into
    a merged area's other cells is refused naming the area and the call that splits it.
  - `xlsx_manage_sheets` `protect` (optional `password`, `allow`: what stays allowed, Excel's
    default selecting cells) writes Excel 365's protection (SHA-512, a random 16-byte salt,
    100,000 spins); `unprotect` takes the password that opens it, Excel's own hash or the legacy
    16-bit one, or `force`. The password is never kept or echoed back.
  - `xlsx_format` `hidden: true|false` hides or shows whole rows and columns; `describe` lists
    each sheet's `hidden_rows` and `hidden_columns`. A row of height 0 reads as hidden, as Excel
    saves it.

- `xlsx_rows_columns` inserts or deletes whole rows or columns of a sheet as Excel does (round 61): every reference
  follows, on every sheet, in defined names (print area and titles too), merged areas, data validations, conditional
  formats, the autofilter, tables (a column put in inside a table becomes a table column), column widths, row heights,
  notes and drawings. A reference to deleted cells becomes `#REF!`; the reply counts the formulas that now hold one
  (`ref_formulas`) and lists where. Inserted lines take the format of the line before. Refused with a code, nothing
  changed: `array_split`, `off_grid`, `table_header_row`, `protected`, `not_measured`, `not_rewritten`. Measured in
  Excel for Mac: `crates/ooxml-oracle/excel/observations/structure-excel.json`.

- `xlsx_rows_columns` moves whole rows or columns of a sheet as Excel's Cut and Insert Cut Cells does
  (`action: "move"`, `lines`, `before`), several adjacent lines in one step (round 61). The cells, their formats,
  widths and heights, notes, merges, hyperlinks, conditional formats and data validations go with the moved lines,
  and every reference follows as Excel rewrites it: on every sheet, in defined names and the print area, the
  autofilter and tables (a table's columns or data rows moved among themselves are reordered). A move to where the
  lines already are changes nothing. Refused with a code, nothing changed: `move_into_itself`, `merge_split`,
  `array_split` and `table_split` (a merged area, array formula or table the move would part, which Excel refuses).
  Measured in Excel for Mac: `crates/ooxml-oracle/excel/observations/structure-excel.json`.

- Workbook notes, properties and PivotTable refresh (round 61): `xlsx_set_cells` writes, replaces and removes a
  cell's note (`comment: {text, author}`, text `""` removing it) with or without a value, in one step, as Excel
  writes a note (comments part, VML shape, `legacyDrawing`); `set_properties` serves workbooks: title, author,
  subject, custom properties typed text, number, bool or date (`custom`, a property with no value removed) and
  `refresh_pivots` (all PivotTables or `pivots` by name) marking their caches to refresh when Excel opens the file
  (Excel for Windows; Excel for Mac keeps the flag but does not refresh); `describe` of a workbook gives its
  properties as a deck's does. Decks and workbooks now share one core-and-custom properties writer.

### Changed

- Every tool call checks its arguments with less work: a path such as `cells[4321].number` is written out only when
  a refusal or a note names it, the arguments are no longer copied whole to keep them for a refusal or to read
  them as the tool's types, and a call's dates classify each cell format once. On a made-up workbook, the CPU of a
  5,000-cell call went from about 71 to 50 ms (`xlsx_write_table` appending to a table) and from about 144 to
  102 ms (`xlsx_set_cells`). Refusals, notes and the cells written are as before.

- `xlsx_format`'s AutoFilter now filters a column of booleans by a value list, as Excel does in en_US: `values: ["TRUE"]` (or `op: eq`, `value: "TRUE"`) keeps the TRUE cells and is written `<filter val="TRUE"/>`. It used to refuse booleans as `filter_unmeasured`; a comparison of a boolean (`gt`, `contains`, ...) is still refused, and the refusal now says to give the value list instead.

- A page of `xlsx_read`, `xlsx_query` or a dataset read ends at a row's end: a row that does not fit after others
  starts the next page whole. Only a row alone wider than a page is split between its cells, and says so
  (`cut.cells`).
- `describe`'s `more_columns` is always `{"count": n, "names": [...]}`: every name, or the first five when the
  catalogue is tight. It was a list of names at some sizes and a number at others.

### Fixed

- A slide with drop shadows or 3-D bevels is drawn as PNG faster: resvg works a filter only as far beyond the canvas
  as the canvas's pixels read it, and runs its blurs, lights and pixel-wise steps on several threads. The pixels are
  unchanged.

- Appending rows to an Excel table again and again (`xlsx_write_table` at `t:<table>`) no longer grows memory and
  time with the table. The rows the writer makes share their element and attribute names and the heads of
  elements without attributes. A sheet's rows are spliced into its data, so a version shares all but its last
  chunk of rows with the one before. The row index each version carries is shared in chunks too. On a made-up
  100,000 × 8 table grown in 5,000-cell calls, resident memory went from about 15 KB to 3 KB per row, and the CPU
  of an append went from 150 ms near 10k rows and 230 ms near 100k to about 120 ms at both. Undo is exact as before.

- `xlsx_format`'s refusal of an AutoFilter on a protected sheet named `allow auto_filter` as its second way out; it now names `allow autofilter`, the value `xlsx_manage_sheets` accepts.

- `xlsx_write_table` now refuses the table name `RC` (it reads as an R1C1 reference), as Excel does: Excel for Mac refuses it in its Table Name box and asks to repair a file that holds it. The refusal says which name would do (`RC_`). Names like `T2`, `A1`, `R1C1` and `XFD1048576` were already refused this way; `XFE1`, `A1048577` and `AB` stay allowed, as Excel allows them.

- Column widths are now checked against Excel for Mac for five default fonts (Calibri 11 and 14, Aptos 11, Arial 10, Times New Roman 12). `describe` and `xlsx_format`'s `width` now treat widths under one character as Excel does. Before, a stored width of 0.5 read back as 0; it now reads back as 0.27. A `width` of 0.5 is now stored as 1, as Excel stores it, where before it was stored as about 1.3. Wider columns were already right. They read and set as Excel for Mac does: in Calibri 11, a stored 9.33 reads back as 8.5. Notes and moved drawings now place a column that has no width and whose sheet has no `sheetFormatPr` at Excel's 10 characters, not 8. Widths follow the Mac's pixel unit (72 per inch). Excel for Windows' 96 per inch is not measured yet.

- **Provenance and the application's datasets on the Rust host** (round 61, r61-hosted):
  - The host reads a document's records of placed values through its format
    (`HostSession.provenance`). A deck lists every frame's source record (a table's or a chart's,
    from its tags part, or a chart part's own record) and the text facts still true in its
    shapes and table cells, by shape address. A Word document lists its tables' and charts'
    records, as before. A workbook keeps none.
  - A dataset the application keeps that names an open document by handle alone takes that
    document's kind and name from the host, and its head now when no version is given.

- `xlsx_read` gives a cell's whole text, up to Excel's 32,767 characters: a text alone longer than a page comes in
  parts, one a page, each with `from` and `length`, and `next_cursor` continues inside the text (`cut.continues`
  names the cell). Every read gave the same prefix of about 11,500 characters before, and the call `cut.text`
  suggested (`text_chars` as long as the text) gave that prefix again. `xlsx_query` and dataset reads page the same.
- A declared table's rows under a merged group label (a merged area of one column in its data rows) read the
  label's value, and `describe` flags it `merged_cells_filled`, as a detected region's always did. A read of the
  sheet's cells as cells is as stored.

## 0.13.1 -- v2026.12.10

### Added

- **3-D bevels seen from the front** (lane ph4-r3): a shape's or a picture's top bevel under an
  `orthographicFront` camera is drawn lit by its scene's light rig and material, as PowerPoint
  draws it (fitted to its screen captures), with its contour and its lit front face; a theme's
  effect style gives its 3-D through `effectRef`. A shape with `a:sp3d` and no `a:scene3d` stays
  flat, as in PowerPoint. Other cameras are not drawn in 3-D.

- **A deck's changes feed** (`HostedSession.changes` on a pptx document): the live view of a deck in the same
  shape as a Word document's. A slide is a page and names its `slide` (`sldId`) beside its place, also in
  `list`; a group is a top-level shape of the slide, its layout or its master by its address (`256.3`, `L1.2`,
  `M0.1`) or the background (`bg`); shapes are never offset (`moved` is `{}`, every `dy` 0); `blocks` lists the
  shapes changed, came and gone. A change to a layout or master sends every slide on it, only the groups that
  differ; pictures go by content address, their bytes once. Before, a deck's feed was refused `not_supported`.

A deck takes in another editor's version (co-authoring refresh, `refresh(doc, base, file, editor)`), as a Word document does. Their parts land as their file has them. The presentation part, the relationships and the content types are merged with what was made here since their base, so slides both editors added are both kept. A `sldId` of ours that theirs took is drawn anew. A step of ours that read or wrote a part they changed is taken back and named in `handed_back`. Before, a deck refused with `not_supported`.

- **Values styled by a scale on a deck** (lane ph4-t7, T7d): `style_by_value` and `check`'s
  `scale` serve decks as pptx-agent 0.1.27 does -- shapes, table cells, a table's column and
  values written by reference (`{{d:...}}`), by ranges, exact values or texts, `preview`, and
  `show: label` with the value kept beside its label. The host chooses each value's step for
  every format; the deck writes fill and text colour directly. A cell of a shape that is no
  table is skipped as not a table, where 0.1 failed.

- A host session takes a fixed time (`Host.session(fixed_time=<seconds since 1970 UTC>)`; in Rust
  `SessionConfig::fixed_time`, read through `Session::now` and `Session::date`): every write of the
  session is dated by it, whatever the format, and a call reads one moment for all its writes (a
  batch's ops among them). Without it, the session's clock dates each call, as before.
- The save guarantee is a test: a save keeps every part no edit changed byte for byte and in the
  order read, and two saves with no edit between them are byte-identical (every Word fixture).

- **Charts on slides are drawn** (lane ph4-ch): a chart in a slide's graphic frame is laid out
  under PowerPoint's rules and drawn in its frame, as pptx2svg 0.3.10 drew it. It uses the theme's
  minor face, `tx1` text and the accents, and its colours come from the slide's colour map, or
  from the chart's own `c:clrMapOvr` over the master's map. A rich title is drawn as a plain text
  box is: Arial 18 pt where it states nothing. A chart line that states no width is 0.75 pt, as
  PowerPoint draws it (0.3.10 drew 1 pt). An Office 2016 chart and any other graphic frame are
  drawn as the empty frame 0.3.10 draws; before this, they and charts were left out of the slide.

- The Rust core serves `check` on decks: fit, collisions (with `boxes`), each slide's problem and design facts,
  empty paragraphs between text (`layout`) and validation, the facts kept per version.

- The Rust core serves `save_document` on decks (pptx, potx, outline) with the facts still in the deck
  (`unresolved`), which the host keeps in the reply beside the output.

- The Rust core serves `check`'s `spacing` and `contrast` on decks. WCAG 2's luminance and contrast ratio live in
  one place, `ooxml_colour::wcag`, which the scales' text colour uses too.

- The Rust core reads a deck's texts for `check`'s `numbers` (`SlidesDoc::number_texts`), as 0.1 did.

- The Rust core serves `check`'s `misaligned` on decks, from `ooxml_slides_layout::facts::alignment` (now public).
  Siblings are grouped by spacing's nesting rule, which both facts now share.

- The Rust core serves `render` of a deck's slides: tools-slides sizes each image by its smallest drawn text
  (`ooxml_render::width`), and session-slides draws it with the host's `SlideRaster`, kept in the deck's
  `ImageStore` (ooxml-tools-shared) through the new `DeckDrawing` port on `DeckCall`.

- The Rust core serves `render` with `sheet` on a deck: tools-slides tiles the slides with `ooxml_tools::tiles`
  (0.1's 360 px tiles by default; a width given held to the slide's ceiling), and the sheet is drawn and
  kept whole through `ImageStore::sheet` (ooxml-tools-shared), which Word's sheets now use too. Each deck render
  carries the check's facts of the slides drawn.

- A workbook opens with the application's declared tables (`format(tables=...)`, a session's `declare`): every
  declaration is checked against the workbook as xlsx-agent 0.1 checks it, with its refusals (code, path, words
  and options), and whole sheets are withheld from the model (`{"sheets": ..., "hidden": true}`). An Excel table
  a declared table covers is refused as a source toward it, and tables on withheld sheets are left out. A
  declared table is served as a source in the next release; until then, and until terms are redacted and
  columns cleaned, a workbook whose declarations redact terms or clean a column is refused at open by name.

- A declared table is a source: a deck's or document's `from: "t:<name>"` (and a reference to one
  of its values) reads it as xlsx-agent 0.1 did, over several sheets, its hidden columns left out,
  a field derived from another reading that column's cells, a key-value table by its fields. A
  value its column's `clean` rules changed is placed cleaned (a list as its items, one per line),
  and the tool's result says so after its own warnings (`CleanedWarning: t:<name>: N values were
  cleaned ...`, and one for an extract whose label was found without a value). A workbook whose
  declarations clean a column now opens.

- A workbook whose declarations redact terms (`{"redact": ["Acme Corp", "re:Project\s+\w+"],
  "with": "[redacted]"}`) now opens, and gives every text with them replaced, as xlsx-agent 0.1
  did: cell text (shared, inline and a formula's saved text), number format codes, an Excel
  table's column names and sheet names (shown redacted, made unique with ` (2)`; declarations
  still name a sheet as the file stores it). An Excel table or defined name whose name holds a
  term is not listed, and a formula whose text holds one is withheld. A deck's or document's
  `from: "t:<name>"` reads the redacted values. A declaration's own name, column id or
  description that holds a term is refused (`redacted_term`), and a refusal names a sheet
  redacted.
- A redaction's `re:` patterns are compiled in linear time, as a `clean` rule's are (decisions
  regex-without-lookaround-2026-12-02 and regex-linear-2026-12-02), and matched over the whole
  text: lookaround is refused as `bad_pattern`, and so is a pattern that matches empty text.

- A session with a write policy (`policies` in its xlsx settings) now opens workbooks. The policy
  is checked against each workbook as it opens, as xlsx-agent 0.1 checked it: a sheet, table or
  column it names that the workbook lacks, a derived column, or `new_rows` on a table with no
  capacity or key refuses the open (`refused`, details `{"code": "bad_policy", "path":
  "tables[0].columns[1]"}`, 0.1's words and options). A policy naming a defined name or detected
  region is not supported until those are read. Writes stay refused until the write tools'
  port, which applies the policy to every write.

- A workbook's defined names and detected regions are sources, as xlsx-agent 0.1 read them. `t:Prices` (a
  workbook-wide name over a range) and `t:Stock!Prices` (a name local to a sheet) read the range with no header
  row, its columns named by letter (`Column C`). `t:Stock!A1` reads the region detected at that header cell: a
  single-row header over rows of data, a two-column key-value block, a title above it, merged cells of one column
  in its data rows filled. A header that is not simple is refused with why (`header_unclear`, details `reason`:
  `merged_header`, `rows_above`, `header_not_text` or `multi_row_header`). So are a name that is not a range
  (`not_a_range`, its reason) and a name over a column a declared table hides (`declared`). Deck and document
  `from`, `{{t:...}}` references, a check of numbers and a write policy naming a name or region now read them
  instead of refusing them as not supported. Like a table's, a
  name's or region's formula values Excel recalculates on open are refused (`stale_saved_values`), where 0.1
  served them marked `cached_unverified`.

- `xlsx_read` reads a workbook's cells, as xlsx-agent 0.1 read them, in place of refusing as not supported. A
  cell or range (`Stock!A1:H40`, `Stock!A:C`, `#1!`) is read with a rectangle, whole columns, rows and sheets
  clipped to the used range (`requested` says what was asked); a table, declared table, name or region (`t:...`),
  a column, rows by position, range or key, or one value reads its data rows, `columns` picking columns. Each cell
  comes typed with its address, with `formats` its number format and with `formulas` its formula's text; a declared
  column's cleaned values are marked and counted (`cleaned`, `extract_unmatched`), a cell a declared table hides
  comes as `withheld`, and the array blocks over the rows are listed (`arrays`). Pages hold `limit` rows and
  `max_chars` characters, texts are cut at `text_chars`, and `cut` with `next_cursor` says what was left out. A
  key its table's key column does not find names the columns that hold it, as the options for `key`. Still refused
  as not supported: a dataset (`d:`), `comments`, `hyperlinks`, `merges`, `validations`, `markdown`, `key`, a
  sheet's cells inside a table's data rows (0.1 read the table's rows), and `formulas` where the workbook hides
  cells from the model.
- A chart sheet or dialog sheet named where cells are read (a source, a region) is refused `refused`, as 0.1's
  read tools refused it, where it was an internal error.

- `xlsx_read` of a sheet's cells that one table's data rows hold reads those rows, as xlsx-agent 0.1 did:
  `held_by` names the table, the rows (by key where the table's key column has every key unique, else by
  position or a row range) and what was read; `cells` gives the cells asked for, and the first such read
  in the workbook's session says so once. `cells_only: true` reads the cells alone. `key` names the column
  a row by key is looked up in; where it cannot be that, it is read as what it was meant as (a column to
  read, or the row's key) with a note, or refused with the columns that can be the key as the options.
  These were refused as not supported.

- `xlsx_read` with `formulas` where the workbook hides cells from the model (a declared table's hidden column,
  a withheld sheet) gives each formula whose text reaches such a cell without its text
  (`"formula_withheld": true`), as xlsx-agent 0.1 did, in place of refusing as not supported. It reaches one by
  a reference over it, a structured reference to the hidden column or the whole table, a defined name over it
  or whose formula reaches it, `INDIRECT` or `OFFSET`, a reference that cannot be placed, or the withheld
  sheet's name anywhere in the text; a shared formula is judged by its group's text and the range it fills.

- `xlsx_read` with `comments`, `hyperlinks` or `merges` reads them as xlsx-agent 0.1 did, in place of refusing
  as not supported: each cell gives its comment (`author`, `text`) and its link (`url` from its relationship, or
  `location`), their texts cut at the page's `text_chars` and counted in `cut.text`; `merges` lists the merged
  areas over the rows given. Comments, authors, links and places are redacted, and a link whose place names a
  sheet withheld from the model is left out.

- `xlsx_read` with `validations` gives, on its first page, the data-validation rules over the whole target (a
  range as asked, before it is clipped to the used range) as xlsx-agent 0.1 did, in place of refusing as not
  supported: each rule's sheet, origin (`standard` or `x14`), type, operator, `allow_blank` and cells, and for a
  list where its values come from (`inline`, `range`, `name`, `table`, `indirect`, `offset`, `formula`,
  `external`), whether that resolves without evaluating anything, and how many values it allows; its formulas
  with `formulas`; at most `limit` rules, the rest counted in `more_validations`.

- `xlsx_read` with `markdown` gives each text value no column rule changed as Markdown, as xlsx-agent 0.1 did, in
  place of refusing as not supported: its bold, italic and struck runs (shared and inline rich strings) as `**`,
  `*` and `~~`, the lines a cell shows as list items (`•`, `1.`, `1)`, indented by four per level) as list
  items, every other character escaped. The Markdown subset is read and written by `ooxml-markdown`'s new
  `runs` module, on markdown-it's inline rules.

- `xlsx_profile` profiles a table's or region's columns, or one column, as xlsx-agent 0.1 did, in place of
  refusing as not supported: per column its cells, fill and formula share, each type with its first addresses
  and the majority type, min/max/mean over that type (an exact sum), distinct values (listed with counts when
  12 or fewer), text lengths in characters and words, dates stored as text, its validation lists' allowed
  values, its flags and its formulas' cache statuses. Columns are paged within the result's characters, with a
  `columns` choice and a cursor; texts over 200 characters and lists over 100 values are cut and counted.

- `describe` of a workbook catalogues it as xlsx-agent 0.1 did, in place of refusing as not supported: its
  kind, date system, protection, flags and calculation cache, what the session's write policies let a model
  write (`writable`), its sheets, every region with its key columns, columns summarised and two sample rows,
  the blocks whose header is unclear, the names that are not ranges and the problems. A workbook too big for
  about 3,000 tokens loses sample rows, then columns, then items, then regions, and `cut` says what and where to
  ask for it.

- `find_text` on a workbook finds a text or a Python regular expression as xlsx-agent 0.1 did, in place of
  refusing as not supported: in text cells, table and region names, Excel tables' column names, comments and
  defined names, in the workbook or `range` (a sheet, range or table), each match with its kind, address and
  context and whether it is hidden, paged by the list limit and the reply's budget, with the sheets the page's
  matches are on and the count of each kind. A pattern Python refuses is refused as `invalid_arguments` at the
  character Python names.

- `xlsx_trace` traces a workbook's table rows as xlsx-agent 0.1 did, in place of refusing as not supported:
  each row with the rows its text names by key (as deep as `depth`) and the rows whose text names its key,
  why and through which column, every value in full within the reply's budget, what did not fit listed as
  key sets and row ranges to pass back. A dataset's rows (`d:`) are refused as not supported for now.

- `xlsx_query` queries a workbook's table or region as xlsx-agent 0.1 did, in place of refusing as not
  supported: the rows that meet every filter (`eq`, `in`, `gte`, `lte`, `contains`, `contains_any`,
  `words_gt`, `blank`, `not_blank`, `is_true`, `is_false`, with `loose`), each checked against its column's
  type, sorted, with the columns asked for, paged and cut as `xlsx_read` pages a table; `types`,
  `not_compared` and `loosened` per column, and a hint when `loose` would match. A dataset (`d:`) is refused
  as not supported for now.

- `xlsx_read` and `xlsx_query` of a dataset (`d:by_region`) answer as xlsx-agent 0.1 did, with or without a
  `doc`, in place of refusing as not supported: its values paged with their `d:` addresses, rows by position,
  range, key or key set (`key` naming the key column), `columns` picked, a value's `sources` paged by unit,
  `dataset` saying where it came from and whether it is stale; a query filters and sorts its rows as a
  table's. Until `xlsx_derive` is ported, the datasets read are those the application keeps.

- `xlsx_derive` derives from a workbook's table, name or region as xlsx-agent 0.1 did, in place of refusing
  as not supported: the rows that meet `where`, grouped by `group_by`, with `count`, `distinct`, `sum`,
  `mean`, `median`, `min`, `max`, `first`, `last` and `share` computed exactly from the cells' stored values
  and rounded once, sorted, cut to `top`, rounded half away from zero for the reported rows; every value with
  its source cells, by key where the table has one; what was left out, excluded, not compared, loosened,
  cleaned, hidden and read from formula caches; the result kept as dataset `d:<id>`, paged as `xlsx_read`
  pages a dataset. A dataset as `from` and `coerce` (next), `where` alone, `bins`, `pivot`, `pivot_values`,
  `join`, `fill` and `split` are refused as not supported for now.

- `xlsx_derive` derives from a dataset (`from: "d:by_region"`, with or without `doc`) as xlsx-agent 0.1 did:
  its values before rounding, each value's sources the cells the dataset's came from, merged; its formula caches
  counted; the result going stale with the dataset it came from. `coerce` (`number_as_text`, `date_as_text`)
  reads numbers and dates stored as text, in the workbook's locale, and says which cells it read. A text value
  that came from one cell with bold, italic or struck runs or list lines keeps its Markdown in the dataset, for
  a document that writes it as blocks.

- `xlsx_record_values` keeps values judged from a column's text, one per row by key, as dataset `d:<id>`, as
  xlsx-agent 0.1 did: each value traced to the cell judged, the rows with text and no value listed with the call
  that reads them, keys matched among the rows with text (a key two such rows hold refused alone), every problem
  refused at once with the rows whose key is loosely equal, `type: "number"`, and `add` to extend a recorded
  dataset.
- Keys match loosely by one rule for every tool (Word's table sync and a workbook's recorded values), its letters
  case folded as Python's `str.casefold` folds them (`ſ`, `µ`, `ς`, `ẞ`), where Word's table sync folded them as
  lower case alone.

- `xlsx_trace` of a dataset's rows (`d:by_group/#2`, a row range, a key set, a row by key, the whole dataset) is
  served by the Rust core, as 0.1 answered it, in place of refusing as not supported: each row with the rows its
  values came from (`source`, with the columns), the names and lists of its text and of those rows; rows not
  traced listed as runs (`d:by_group/#51:#80`). A dataset derived from another workbook than `doc` is refused
  at `doc`, with the workbook it came from.

`xlsx_derive` with `where` alone (no `group_by`, `measures`, `bins` or pivot) runs on the Rust core, as xlsx-agent
0.1.43's did: the rows that pass, every column, in the table's order (`sort` and `top` apply; `round` is refused),
each value with its own cell as its source (by key where the table's keys are unique), kept as a dataset; from a
table, name, region or dataset.

`xlsx_derive` with `bins` runs on the Rust core, as xlsx-agent 0.1.43's did: ranges of a number, percent, date,
time or datetime column (`[0, 10)`, the last `[10, 50]`), every bin listed for every group, a row outside every
bin left out and counted (`outside_bins`), edges written as filter values; from a table, name, region or dataset.

`xlsx_derive` with `pivot` and `pivot_values` runs on the Rust core, as xlsx-agent 0.1.43's did: each value of the
pivot column a column per measure (`North`, `North sum Amount`), in the order met or as listed; names that clash get
the type (`1 (text)`), the blank cells' `(blank)` never; rows of a value not listed left out (`not_listed`) and named
in `pivot_unlisted`; from a table, name, region or dataset.

`xlsx_derive` with `join` runs on the Rust core, as xlsx-agent 0.1.43's did: another table's or dataset's columns
added to each row by key (`on`), every row kept once; keys matched by type and value, a list by any of its items; a
row joined by several rows makes every joined cell a list; clashing names renamed `Status (Issues)`; each joined value
with the cells it came from; then the pipeline, or the joined rows themselves; the result's `joined` says what was
matched. A dataset joined with a table needs `doc`, and the result goes stale with the joined side too.

`xlsx_derive` with `fill` and `split` runs on the Rust core, as xlsx-agent 0.1.43's did. `fill` gives a column's blank
cells the same row's value of another column (after a join, a joined one too), in order, never overwriting; `coerce`
takes numbers or dates, text stored as one included; each filled value keeps the cells it came from and is marked
`filled` with its column; the result's `filled` counts the cells filled and those left blank, by reason. `split` makes
a column's text one row per part, cut at line breaks or at `by` (a list's items as they are), each part trimmed, the
row's other cells repeated; the result's `split` says how many rows came from how many. Both come after a join and
before the pipeline, or give the rows themselves.

`undo` takes a `scope` on a workbook, as xlsx-agent 0.1.43's did: a sheet's name (matched as Excel matches names, or
as an address writes it; a sheet withheld from the model is none). The latest step that changed that sheet is taken
back from under later steps on other sheets. A step that changed what every sheet shares (the workbook part, the shared
strings, the styles, the calculation chain, the content types) is taken back only by a plain undo.

`xlsx_validate_data` runs on the Rust core, as xlsx-agent 0.1.43's did: a workbook checked against a schema (required
sheets; tables, defined names, detected regions or a region declared for the check; keys never blank and unique
together; per column type, required, unique, min/max, step on the decimals, enum, the column's own drop-down list,
case and pattern), problems by code and address in runs over adjacent cells, never a cell's content; counts always,
formula caches counted, paged with `next_cursor` and `cut`. A bad schema is refused at its path with what is valid
there, or `describe` as the way out. A pattern Python takes but the core cannot match as Python does is refused at
the pattern rather than approximated.

`xlsx_compare` is served on the Rust core, compared by table: sheets, tables, columns, rows by key and cells by type and value, with the first page's summary by column, paged as xlsx-agent 0.1.43.

`xlsx_compare` with `cells` is served on the Rust core: every cell of every shared sheet by address, with formulas compared by their text (normalised, a shared member as its expanded text). It also lists the structural changes apart (defined names, data validations, merges, conditional formats) and the changes `a`'s write policies do not allow, as xlsx-agent 0.1.43 does.

xlsx_set_cells runs on the Rust core: text, numbers, booleans, formulas and blanks, with the guards, expectations, revision and the reply 0.1 gives (dates, Markdown and values by row key follow); `undo` takes a sheet as its scope for workbooks.

`xlsx_set_cells` writes dates, dates and times and times of day (`date`, in ISO 8601 or the locale's date order,
with an optional `format`), giving the cell Excel's format for a typed value where Excel gives one, and Markdown as
rich text (`markdown`: bold, italic, struck runs with the cell's font; lines and lists), wrapping a text with line
breaks and listing the cells in rows of a fixed height (`fixed_height`).

`xlsx_set_cells` writes under the host's write policies and declared tables: a cell outside a policy is refused
(`not_writable`), a formula where a policy writes none (`formulas_not_allowed`), and a cell of a declared table's free
capacity rows (`capacity_row`). On a protected sheet, unlocked cells are written and locked ones refused
(`protected`), the refusal listing the sheet's unlocked cells, as Excel measured.

`xlsx_set_cells` writes values by key (`t:stock/Kettle/Qty`, the row whose key cell holds the key now) and starts new
rows in a declared table's capacity, each in the free row its item names (`row`); the reply lists the new rows' key
cells (`new_rows`). A declared table's data rows follow its cells from version to version: a new row joins it, and
leaves it when undone. A locked cell's refusal now names a way out that exists.

`save_document` saves a workbook as xlsx, xlsm or xltx, checked before it is handed over: a VBA project is refused
for a kind that cannot carry it (`vba_project`, with the xlsm save as the way out), and the saved file is reopened
and every cell the session changed (the net change since the open: added, changed or removed) must read back as it
is now (`readback`, the cells listed). The reply's `saved` gives the cells verified and the calculation status.

A workbook's save is held to the structure check (19 codes, as xlsx-agent 0.1 checks them: rows and cells in order,
references, shared strings and their counts, styles, the dimension, tables, defined names, relationships, content
types and the calculation chain). `save_document` refuses a structure issue the workbook did not open with, and its
reply's `validate` lists the issues (`new`, `fixed`, `baseline`); `open_document`'s `baseline_problems` counts those
it opened with.

- Workbooks: `xlsx_manage_sheets` adds, renames, hides and shows sheets as xlsx-agent 0.1 does. A rename rewrites every formula, defined name, rule, validation, chart reference, pivot cache source and table formula that names the sheet, and lists the hyperlinks Excel leaves. `clear` and `delete` are not supported yet.

- Workbooks: `xlsx_manage_sheets` deletes and clears sheets as xlsx-agent 0.1 does. A delete is refused while anything refers to the sheet (each referent listed); with `force` every reference becomes `#REF!` as Excel writes it, the sheet's local names, part and unused pivot caches go, and the calculation chain is dropped. A clear is Excel's Clear All on every cell: cells, merged areas, rules, validations, comments, hyperlinks, tables and pivot tables go; references to the sheet stay.

- Workbooks: `xlsx_write_table` writes headers and rows at a first cell (`Stock!B2`) as xlsx-agent 0.1 does: typed like `xlsx_set_cells`, a date given Excel's format where its cell's would not show it, the workbook given a shared-string table for its first text; refused, nothing changed, over cells holding values (unless `overwrite`), tables, merged areas, the grid's edge or withheld columns. At most 5,000 cells a call. A table made (`table`, `name`), rows appended (`t:<table>`) and a dataset's rows (`from`) are not supported yet.
- Workbooks: a whole number past 2^53 given as `number` to `xlsx_set_cells` is refused as 0.1 refuses it (it was written rounded).

- Workbooks: `xlsx_write_table` at `t:<table>` appends rows to a table as xlsx-agent 0.1 does: written after its last data row like `xlsx_set_cells` (typed), the table grown (its `ref`, and its AutoFilter's less a totals row), its calculated columns filled into the cells a row leaves blank, each new cell given the format above it where it has none, a totals row moved down below the new rows. Refused, nothing changed, on a protected sheet, where the rows below hold values or meet a merged area or another table, or where something refers to the totals row by address. Headers, `table`, `name`, `style` and `overwrite` are ignored with a note. A strict workbook is refused (`strict`) where 0.1 failed.

- Workbooks: `xlsx_write_table` makes the block an Excel table (`table`, or a `name`) as xlsx-agent 0.1 does: the table part, its relationship, its content type and the sheet's `tableParts`, an AutoFilter over it, the workbook's default table style or the one asked for, the workbook's next id; the name checked as Excel checks one (a refused name comes with one that would do; `Table` and the lowest number free by default); headers required, on one line and named apart; one empty data row for a table with no rows. Refused, nothing changed, on a protected sheet or over the sheet's AutoFilter. `from: d:<id>` writes a session dataset's columns and rows instead of the call's, at a cell or appended to a table, within the 5,000-cell cap.

- **`render` of a layout or master on a deck** (lane ph4-r3): `slides: ["L2", 1, "M0"]` draws each
  layout or master as its template view, as 0.1 did: what a new slide on it starts as, its own
  placeholders as dashed boxes tagged with type and idx, labelled `layout L2 'Title and Content'`,
  with 0.1's summary (`Rendered slide(s) 1, L2 (layout), M0 (master)`) and `data.template_note`.
  It is as wide as its smallest text needs unless `width` is given, as a slide is, kept in the
  store by its drawing and listed by its key in `cached`; a `sheet` tiles it as `L2 Title Only`.
  Before, it was refused `not_supported`.

- A SmartArt diagram without a cached drawing (as `edit_smartart` leaves one after adding or removing nodes) is now
  drawn: it is laid out from its data and layout definition and styled by its quick style and colours as
  PowerPoint 16.106 draws it (the `default`, list and process layouts: `lin`, `snake`, `composite`, `tx`, `sp`).
  Before, its frame was left empty. A layout with another algorithm (hierarchies, cycles) stays empty for now; a
  cached drawing still wins.

- `ppt_read_slides` with `detail: "svg"` gives each slide's agent view, as 0.1 did, in place of refusing as not supported: a compact SVG in points, each shape addressed by its id (`data-id`), colours with their theme names, text as plain runs, and pictures, charts, tables and SmartArt as placeholders. It is paged by slide within the reply's room.

- `tool_specs("pptx")` gives PowerPoint's tool definitions, defined in Rust: pptx-agent's own tools (`ppt_*`) and the shared tools it offers for decks, each equal to pptx-agent's definition. With `assets=True`, `ppt_add_picture` takes `asset` and `ppt_find_asset` follows the others. The Rust core holds decks itself (open, save, undo and redo through the shared store), and every deck tool answers a refusal naming the tool as not supported yet.

- `tool_specs("xlsx")` gives Excel's tool definitions, defined in Rust: xlsx-agent's own tools (`xlsx_*`) and the shared tools it offers for workbooks, each equal to xlsx-agent's definition. The Rust core holds workbooks itself (open, save, undo and redo through the shared store), and every workbook tool answers a refusal naming the tool as not supported yet. Opening a workbook while declared tables apply is refused as not supported yet, and so is reading a workbook's table as a source.

- The session's undo and redo take a scope where the document's format has them (a deck's slide): `Session.history(..., scope=)` and the `undo` tool's `scope`. A document whose format undoes document-wide only (a Word document) refuses a scope as `invalid_arguments`, with the undo without it as the way out. After an undo or redo by scope, refs follow each step taken out or brought back, not the state the document returns to.

- Decks: `ppt_set_text` is served for a shape's text (`text`, on a slide's shape or a layout's or master's
  placeholder), as pptx-agent 0.1 answers it: the shape stamped with its id, `data.fits` for up to three
  items, and the deck's post-edit checks (`slides`, `affects`, `overflows`, `off_slide`, `collisions`,
  `near_wrap`, `within_allowance`, `empty_placeholders`, `validate`), computed in one place for every deck
  tool. `app.touched` and `app.changed_parts` name the slides, layouts and masters a call changed, with the
  slides a layout or master `affects`. Still refused as not supported (waiting): `paragraphs`, `frame`,
  notes, table cells, paragraph and run steps, `$ref` written facts, shapes with tags, and slides holding a
  table or a chart.
- A saved deck's `docProps/app.xml` is brought up to date with the slides an edit changed (titles, slide,
  notes and hidden counts, words, paragraphs), as 0.1 saves it.

- Decks: a changing call's checks list `small_text` (a shape's text below the application's minimum, with
  where its size comes from), `overrides` (a placeholder whose slide sets another size than its layout or
  master gives, with the `ppt_format_text` fix) and `layout` (pptx-agent 0.1's layout facts about the shapes
  the call touched: near-alignment, uneven gaps, text sizes unlike their like shapes', labels far from their
  markers, each with its fix). Table cells' and charts' small text come with those slides.

- DrawingML text formatting writers (`ooxml_drawingml::text_format`: runs, paragraphs, a body's frame),
  over `ooxml_xml::owned` (moved from ooxml-chart, one home for chart and deck text edits); the deck
  tool `ppt_format_text` served through them.

- A table's rows' text heights from the one table layout (`ooxml_drawingml::layout::table::row_text_heights`,
  the rows laid out at height 0), measured in a slide's checks with its other facts
  (`ooxml_slides_layout::checks::row_slack`); a cell's text body and frame writers
  (`ooxml_drawingml::text_format::cell_body`, `format_cell_frame`); an axis title's own text properties in
  the chart model; PowerPoint's new-chart look (`ooxml_chart::edit::create::POWERPOINT_LOOK`). The deck
  tools write and format table cells, and their checks list row slack, chart title fonts and small
  text in tables and charts.

- New parts in a package as ooxml-edit adds them (`ooxml_opc::write`: a free part name, an `Override`,
  a relationship reused or the next `rIdN`, each indented like its siblings); a deck's new parts in one
  home (`ooxml_slides::new_parts`: a notes page, with the notes master and a theme copy where the deck
  has none, byte for byte as pptx-agent 0.1 writes them); a paragraph cut into runs
  (`ooxml_drawingml::text_edit::resegment`); a resolved paragraph's size by its level
  (`ooxml_slides_layout::text::ResolvedParagraph::default_size`). The deck text tools write and format
  speaker notes and take a text spec.

- Decks: `replace_text` is served (pptx-agent 0.1's): its matches in the deck's text blocks, the not-found
  refusal naming the layouts or masters that have the text, the ambiguous one listing each block, and each
  block's new text written as `ppt_set_text` writes it, as one step.

- `ooxml_opc::write::with_external_relationship`: an external relationship (a hyperlink's), one of the same
  type to the same address reused, numbered and indented as `with_relationship` adds one (one helper for
  both); `ooxml_drawingml::text_format::RunFormat` takes a hyperlink (`a:hlinkClick`, its id the caller's).

- The slides tools read the steps after a text holder (`/p0`, `/p0/r1`) in one place for shapes, cells and
  speaker notes, and say text written with the outline's Markdown in it as 0.1 says it
  (`MarkdownEscapeWarning`, the outline escaper's inverse beside the escaper).

- `ooxml_drawingml::shape_props`: a shape's `spPr` pieces written as pptx-agent 0.1 writes them, the one home for
  every format's shapes: the transform, the preset geometry with every adjustment once one is given, the fill and
  the outline (colour, width, dash, arrowheads), each where the schema puts it.
- `ooxml_slides::new_shapes`: a new autoshape (theme-styled as PowerPoint styles one) and a new text box, stamped
  with their durable id from the start, named as PowerPoint names them, added last in a slide's, layout's or
  master's shape tree.

- `ooxml_store::Store::keep`: changes that write only what no step takes back (an id ledger's draws) published
  on the head with its number and no step, for any format's model; `StoreError::NotLedger` refuses any other
  change. A deck's refused edit keeps the ids it drew this way.

- `ooxml_slides_layout::checks::lines`: a laid-out body's lines as measuring before building states them -- each
  line's text, the widest line and the insets.
- `ooxml_drawingml::shape_props::set_extent`: a shape's size changed, a frame it inherits made its own.
- `ooxml_slides::new_shapes`: `copy_as` (a shape's copy under an id of its own, its stamp and creation id left
  behind) and `with_shape_beside` (a shape added in the container of another).

- `ooxml_drawingml::transform`: a shape's transform changed as 0.1 changes it, on the transform element itself (a
  shape's or group's `a:xfrm`, a graphic frame's `p:xfrm`): offset and extent made whole from what it inherits,
  rotation, flips, a group refitted around its members, a connector's routed frame put on it. `set_extent` moved
  here from `shape_props`.
- `ooxml_drawingml::table_grid`: a table's columns or rows rescaled to a new frame in proportion.
- `ooxml_drawingml::shape_props`: gradient fills, `set_preset`, `set_adjustments`.
- `ppt_set_shape` on the Rust core, as 0.1 changes shapes; connectors glued to a moved, sized, turned or reshaped
  shape are routed again, and the groups around it refitted.

- `ooxml_drawingml::shape_props`: `fill_of` (the fill a shape's or group's properties state) and `put_fill` (another
  shape's fill put in their place).
- `ooxml_slides::reshape::with_parent`: the element holding a shape (the shape tree, a group) changed;
  `ooxml_slides::stamp::STAMP_PREFIX`: the one prefix a stamp (an existing shape's, a new one's) declares.
- The host's checks after a call read what it removed as touched too (a deleted shape's slide).
- `ppt_arrange` front, back, forward, backward, group, ungroup and delete on the Rust core, as 0.1 arranges shapes;
  duplicate, align, distribute, grid and flow are refused as not supported until their port.

- `ooxml_opc::write::with_copy_sharing`: a part copied beside itself with the parts it relates to shared or copied in
  turn, once (ooxml-edit's `copy_part`); `with_copy` is it with every target shared. A copied part is its tree where
  it was written as one, else its bytes.
- `ooxml_slides::copies`: a shape copied within its deck as 0.1 duplicates one: fresh ids, no identity, glue inside
  re-pointed, and the relationships it uses carried (pictures, media and links shared; a chart, a diagram or a tags
  part copied for the copy).
- `ppt_arrange` duplicate, align, distribute, grid and flow on the Rust core, as 0.1 arranges shapes.

- `ooxml_drawingml::connectors`: a connector's route between two ends and the frame, preset and adjustments that
  draw it, as PowerPoint writes them (0.1's router, checked against a new PowerPoint probe: 258 of 280 glued
  layouts to within 2 EMU, every straight one).
- `ooxml_drawingml::presets`: each preset's connection sites (`data/sites.tsv`) and their places for a size and
  adjustments (`connection_sites`); a custom geometry's (`custom_sites`).
- `ooxml_slides::new_shapes::connector`: a new connector, its ends glued to shapes' sites.
- `ppt_add_connector` on the Rust core, as 0.1 adds connectors. An end facing back at the start is stepped out of
  from its site, not its shape's box, as PowerPoint does (an ellipse's diagonal sites, a turned shape's); a shape
  without sites is refused at its end, listing the shapes that have some.

- The Rust core serves `ppt_edit_master`'s `set_prompt`, `set_footer` and `add_placeholder` (tools-slides
  `slides::edit_master`), written as 0.1 writes them; new layout placeholders come from one shared placeholder function,
  `ooxml_slides::new_shapes::placeholder`, which the draft's placeholders now use too. The layout actions are refused
  as not supported yet.

- The Rust core serves `ppt_edit_master`'s layout actions (`add_layout`, `duplicate_layout`, `rename_layout`,
  `delete_layout`; tools-slides `slides::edit_master::layouts`) and `ppt_set_theme` (`slides::set_theme`), written as
  0.1 writes them. A master's list of layouts has one home, `ooxml_slides::layout_list`, which an imported layout is
  listed by too; a custom layout is `ooxml_slides::new_parts::layout`, a theme change `ooxml_slides::theme_change`.

- The Rust core serves `new_document` for decks (blank, or from a template: `ooxml_slides::new_deck`, the 16:9 parts
  in `crates/ooxml-slides/data/blank`, another size laid out by `ooxml_slides::slide_size`) and `set_properties` on a
  deck (`ooxml_slides::properties`), written as 0.1 writes them. A format may word `new_document`'s reply itself
  (`FormatDoc::made`); Word and workbooks keep the host's.

- Shape matching for like slides is one shared module (`ooxml_slides::matching`: placeholders by type and idx, then
  unique names, then kind and nearest box, as 0.1 matches them), and the copies of a sample are told by what a copy
  keeps of it (`ooxml_slides::copies_of`). `ppt_follow_sample` settles its sample and copies on them and refuses as
  0.1 refuses; following itself is not supported yet.

- `ppt_follow_sample` makes copies follow their sample, as 0.1 does: shape properties, style, name, text body (by
  position, else by level, each run keeping its own emphasis, language and links) and the box of frames and of
  placeholders the copy filled with another kind. A preview runs on a draft; a write is one undo step; new overflows
  come from the fit checks. Copies that need tables, pictures, groups, shapes added or removed, restacking or the
  sample's relationships are not supported yet, with nothing written.

- `ppt_follow_sample` follows tables (style, widths, row heights, cells, rows mapped to the sample's header, body and
  total rows), pictures (crop where they show the sample's image), groups (members in turn), the sample's
  relationships (across decks too), shapes added under fresh ids, shapes removed (`remove`) and the stacking order. A
  preview's new ids are not handed out again. Departures from 0.1, by ruling: a restack is reported (`order` on the
  shapes it moves), a sample's hyperlinks leave no stray relationship, and an unmoved frame in a placeholder reports
  no `box`.

- The Rust core serves `edit_chart` `from` on deck and Word charts (rows of a `d:` dataset or an open workbook's
  `t:` table, saved values only, with the placement's source record), reads a source as one value only where its
  argument takes one (`word_insert_markdown` `from`, `word_edit_table` `cells[].from`), writes nothing for a deck
  chart edit that changes no byte, and writes a new deck chart's text in the deck's default language.

- The Rust core serves `edit_smartart` on decks (node text, nodes added and removed, the cached drawing patched or
  dropped); Word keeps it withdrawn.

- The Rust core serves `ppt_comments` on decks: PowerPoint's modern comment threads listed, added, replied to,
  resolved, reopened, edited and deleted, and the legacy comments PowerPoint shows listed read only.

- **`ppt_compare_slides` on the Rust host** (pptx-agent 0.1.27's, byte-equal on 0.1's own compare tests and
  made-up decks): a run of like slides compared shape by shape -- box, text size per level, colour, face, text
  layout (alignment, spacing, bullets, anchor, insets, autofit, direction), fill and outline -- against the
  majority or a reference slide in this deck or another, near-misses and layout differences with their
  `ppt_set_shape` / `ppt_format_text` fixes, paged by shape. A slide holding a table is refused as not
  supported until tables are compared inside (T7c).

- **`ppt_compare_slides` compares tables inside** (pptx-agent 0.1.27's, byte-equal on its table tests): the
  header row's drawn height, fill and text size, the body rows' drawn height with their counts, column widths,
  cells' insets and borders, each difference with its `ppt_edit_table` calls or `ppt_format_text` items. A
  slide holding a table is no longer refused. A paragraph's stated `dist`, `justLow` or `thaiDist` alignment
  and a body's stated `just` or `dist` anchor read as written (they were read as `just` and `t`; `thaiDist` as
  unstated).

- The Rust core serves `check`'s `contrast` on documents (`ooxml_word_pages::layout_facts::contrast`), from
  each page read's new inks (`ooxml_word_pages::ink`): every text span's colour and the topmost fill behind it.

- **`xlsx_format` formats cells** (lane ph4-xf, PR1): number formats, fonts, fills, borders
  (an outline by the range's edges), alignment, protection, a named cell style (by its stored
  or English name) and another cell's format, on cell ranges, as xlsx-agent 0.1 did, with every
  problem of a call refused together and nothing changed. A number format code Excel does not
  open (an unclosed quote or bracket, five sections, a `\`, `_` or `*` with nothing after it)
  is refused as `bad_format` on `number_format`. Whole columns and rows, widths, AutoFit,
  heights, frozen panes and gridlines are still refused as not supported.

- `xlsx_format`'s `width`, `fit`, `height`, `freeze` and `gridlines`, and whole columns and rows, are served by the Rust core, as 0.1 answered them, in place of refusing as not supported. A fit lists a formula with no cached value as `skipped.no_cache`, and unfreezing keeps the sheet's active cell, as Excel does.

- **`new_document` makes a workbook** (lane ph4-xf, PR3), as xlsx-agent 0.1 made one: blank (the nine parts Excel
  writes for a new workbook, `ooxml_sheets::write::blank`, with the title, author and date asked), or from a template
  blob (a `.xltx` or `.xltm` saved as the workbook it makes, any other workbook as it is). A size is refused (a
  workbook has none), with the call without it as the way out. A title or author given with a template is ignored, as
  0.1 ignored it, with a warning (`xlsx-template-ignores-properties-2026-12-09`). The reply names the workbook's
  sheets.

- **SmartArt drawings for hierarchy6, pyramid2 and target1** (lane ph4-r3, R3c-4c): a diagram
  with no cached drawing in these layouts is now drawn from its layout definition, as PowerPoint
  draws it: the `hierRoot`, `hierChild` and `conn` algorithms (trees packed by their outlines,
  bent connectors), a composite's aspect ratio and content alignment, and pyramid2's line in the
  label colour. Text sized by hand beside fitted text now sets the fitted text at 36 pt, an empty
  child line adds its height, and a paragraph's hand-set alignment and spacing stand.

- **Tinted SVG pictures in Word** (lane word-tint): `word_drawings insert_picture` takes `color`
  on an SVG again, as docx-agent 0.1 did: a theme colour (`accent2`, `Text 1`, `tx2`...) or
  `RRGGBB`. Every shape of the SVG is filled with it, as PowerPoint's Graphics Fill does: a theme
  colour with the theme's value and PowerPoint's class (`MsftOfcThm_Accent2_Fill_v2`), which Word
  resolves against the document's theme. The PNG fallback is drawn from the tinted SVG. A bitmap,
  an unknown colour and a theme colour the document's theme does not give are refused with 0.1's
  messages. Calls without `color` are unchanged.

### Changed

- A deck takes in another editor's version by shape. Two editors who changed different shapes of one slide now both keep their edits; before, the whole slide came in as theirs and our step was handed back. A step of ours is handed back only where it read or wrote a shape the base has and theirs changed, read or wrote the whole slide, or changed the slide's shapes or their order while theirs changed the slide outside its shapes (its background). Shapes both editors added are both kept: ours stays before theirs, and where the two share a `cNvPr` id ours gets the slide's highest id plus one, as PowerPoint renumbers the later of two. Ours keeps its address unless theirs has the same one, in which case it takes the new id, and the refresh reply names it. Where their version holds a copy PowerPoint made of one of our stamped shapes, the stamp is dropped on the copy. A slide whose shapes cannot be placed past ours still comes in whole.
- The refresh reply's `blocks`, and each handed-back step's, now name a deck's shapes by address (`256.3`), and other parts by name.
- A plain `ppt_add_shape` (no paragraphs, frame or fitted height) now depends on the slide's shapes and their order, and on the shape it adds, not on the whole slide. A writer of another shape of the slide no longer makes it prepare again, and undo takes the other writer's step out from under it.

- A deck takes in another editor's review comments by comment. Threads and replies both editors added are all kept, in one comments part per slide, ordered by their `created` time (theirs first at one moment, where PowerPoint's save may order them otherwise). A thread's text or status is theirs where they changed it, else ours. The authors of both are kept: an author of ours whom theirs lists under another id takes that id, in our threads and replies too, and a legacy author of ours whose id theirs gives someone else gets a new one. A step of ours is handed back only where it changed a comment theirs changed too, or replied to, edited or resolved a thread they deleted (or the other way round). The slide's link to its comments (its relationship, its content type and the `commentRel` extension) is made once again after the merge, so PowerPoint opens the deck without repair. Before, another editor's comments part and the authors part came in whole: our comments on that slide were handed back, and where both added a slide's first comment ours moved to a second part.
- Another editor's comment no longer counts as a change of its slide: a step of ours that added shapes to the slide, or changed its shapes' order, is no longer handed back for it.
- `ppt_comments` now depends on the slides' comments, their relationships and the authors, on the slide's own extensions and on the shape a thread goes on, not on every slide whole. A writer of the slide's other shapes no longer makes it prepare again, and another editor's change of the slide's shapes no longer hands it back.

- A deck takes in another editor's layouts and masters by shape, as it takes in slides. A master's list of layouts and the presentation's list of masters merge by entry: a layout both editors added or duplicated (`ppt_edit_master` `add_layout`, `duplicate_layout`) is kept on both sides, theirs first, ours moved to a part of its own where both took one name. Where both drew the same layout or master id (they share one id space), ours takes one more than the largest id before it, as PowerPoint's repair renumbers a clash: PowerPoint does not open a deck whose ids clash without a repair, and opens the merged decks without one. Before, another editor's master came in whole: our layout on it was handed back, and so was every step of ours that read the master (text laid out on any slide).
- A step of ours is handed back for another editor's master or layout only where it read the part and theirs changed its shapes or what lies outside them (its background, its text styles), or where both changed one shape. Another editor's new layout alone meets no step of ours.

- Writers of different shapes on one slide no longer wait for each other. A deck's slide, layout and master parts
  are now keyed by shape: a change is stored as patches of the shapes it touched. A plain `ppt_set_text` and an
  `ppt_edit_table` `set_cells` depend only on the shapes they edit, and on the layout, master and theme their fit
  inherits from. Such a commit is moved past one on another shape, where before it was prepared again. Undo takes
  a writer's step on one shape from under another writer's step on another shape of the slide. Before, that undo
  was refused as entangled. A part a step patched and its undo took back is put back as it was, so a part as
  opened still saves its own bytes.
- Fixed: `ppt_manage_slides` `duplicate` now depends on the slide it copies, its relationships and its notes. A
  change of that slide committed meanwhile is no longer lost from the copy. The text fit of `ppt_set_text` and
  `ppt_edit_table` now depends on the slide's layout, master and theme.
- Fixed: a `ppt_manage_slides` `duplicate` or `move`, an `ppt_edit_table` call or an `ppt_add_shape` call,
  prepared again after another writer took its slide, table or host out (or moved the table), found it as it was
  when the call read the deck. It now finds it again each time it is prepared, before it draws an id. Where it is
  gone the call is refused as `not_found` with nothing drawn, where before it was an `internal` error that kept the
  slide or shape id it had drawn.

- More deck tools now depend only on the shapes they read, not on the whole slide: `ppt_set_shape`; `ppt_arrange` front, back, forward, backward, align, group and ungroup; `ppt_format_text` and `ppt_set_text` with paragraphs or a frame (not the notes); `ppt_add_shape` with paragraphs, a frame or a fitted height; `ppt_add_table` and every `ppt_edit_table` action; `edit_chart`'s changes and its `add`. A writer of another shape of the slide no longer makes them prepare again, undo takes the other writer's step out from under them, and another editor's change of another shape no longer hands them back. Moving or sizing a shape that has a connector glued to it, and recolouring an SVG picture, still read the whole slide.
- Fitting text, aligning, grouping and naming a table style now also depend on the deck's table styles, and a link or a chart's frame on the slide's relationships: a change there committed meanwhile is no longer missed.
- `ppt_format_text` on a whole table, a row or a column now formats the cells the table has when the edit runs. Before, where another writer added a row meanwhile, the new row was left out.

- A cold start reads whole only the font files a document's faces resolve to. The font folders are scanned once
  for both the layout and the drawing index, and that scan's header tables now also give the drawing names and
  the rasteriser's drawing plan. Before, every face in the folders was read whole up to three times: with a
  70-face folder that was about 144 MB per cold page, and with this Mac's system folders 2.9 GB. The output is
  unchanged.

- Blurred shadows and other blurs of a shape's alpha alone render faster: resvg (vendored, patched) blurs only the
  alpha channel where the colour is not read, so a drop shadow or a `SourceAlpha` blur does a quarter of the work.
  The output is unchanged, equal pixel for pixel over the corpus.

- A workbook's cells are read straight from the sheet's XML, row by row, without building an element tree for
  each row; the shared strings likewise. The first read of a workbook table (a document's or deck's `from`, one
  of its values, a check of numbers) is about a quarter faster: 10,000 rows in 146 ms instead of 192 ms, 2,571
  rows in 76 ms instead of 104 ms. What is read is unchanged.

- Workbooks: each sheet's cells are held in a compact store built once per saved version and shared by
  every read. The sheet part is read in one scan, only as far as a read needs, and the rows read are kept
  decoded: a later read takes up where the last one stopped, and repeated reads of a sheet no longer parse
  it again. The chart and Word `from` reads use the same store. A malformed sheet part is refused by the
  same reads as before.

- A workbook's cells and shared strings are scanned rather than pulled: the XML reader hands out names, values and
  text borrowed from the part, nothing interned and no element built, with the tree parser's own rules, limits and
  errors (one reading core for both). The first read of a workbook table is about a third faster: 2,571 rows in
  58 ms instead of 78 ms, its first 100 rows in 27 ms instead of 47 ms, 10,000 rows in 102 ms instead of 147 ms.
  What is read is unchanged.

- A declared column's patterns (`clean`'s `strip` and `extract`) are compiled in linear time
  (decisions regex-without-lookaround-2026-12-02 and regex-linear-2026-12-02). Lookaround
  (`(?=`, `(?!`, `(?<=`, `(?<!`) is refused as `bad_pattern`; backreferences and conditional
  groups stay refused. Patterns xlsx-agent 0.1 refused for their cost (a repeat inside a repeat,
  repeats that give characters back, many alternations) are now accepted.

  Instead: write a pattern without lookaround, keeping what is wanted in its capture group
  (`Status:\s*(\S.*)$` rather than `(?<=Status:\s*)\S.*$`).

- `xlsx_trace` builds its index of a workbook's table rows once per workbook version and keeps it with the
  version's sources, as xlsx-agent 0.1 kept one per workbook state: a repeat call on an unchanged workbook no
  longer reads every table again (20,000-row table: about 0.3 ms instead of about 300 ms).

- A JPEG drawn much smaller than its pixels is now decoded at the reduced size it is drawn from (its scaled IDCT,
  1/2 to 1/8, then box averages past 1/8) instead of decoded whole and halved. That holds less memory, and PowerPoint's
  screen shows it as close as before (`observations/jpeg-scaling.json`). Its pixels change slightly; other pictures
  draw as before.

- A slide's pictures are decoded faster: the levels a drawing needs are made on up to four threads before it is drawn,
  within the same decode budgets, and a picture drawn whole keeps its decoded pixels for the next drawing instead of
  being decoded again. The output and the picture notes are unchanged.

- A deck's edits cost what they change, not the deck's size. An open deck keeps its embedded faces' measure tables
  across versions, by the font parts' contents, so an edit that writes no font part decodes no face again (EOT and
  MicroType were decoded on every edit). Its validation keeps each part's problems by the part's and its
  relationships part's contents, and the package's by its relationships parts, so a version is validated again only
  where it was written. A part's relationships are read once per relationships part's content, shared by the
  versions. The output is unchanged.
- An open deck keeps the decks read of its last versions (at most 8) within `Limits.version_cache_bytes` (Rust
  `ooxml_base::Limits`; 32 MiB where unset), oldest let go first, so one call stops reading the same version again
  for its edit, its checks and what it touched.

- An open deck keeps its text bodies laid out across versions (`ooxml_slides_layout::laid::LayoutMemo`, within the
  session's cache budget), each with the body as the layout reads it, its frame and what it is measured with. A text
  edit lays out again only the bodies it changed, not every body on its slide, for the edit's own fit, its checks
  and its reads; a layout's or a master's edit lays out again the bodies it changed on every slide that shows it.
  The output is unchanged.

- A package of up to 200 MB opens by default (`max_package_bytes`, was 50 MB, which was never measured; user
  decision 2026-12-08). The session totals stay as they were: open documents together at most 200 MB, blobs at
  most 100 MB, one blob at most 50 MB.
- A size refusal now carries its numbers in `error.details`, as other limit refusals do: `limit` (the bound),
  `given` (what was given) and `setting` (the `HostSettings` key that sets it, such as `max_package_bytes`). This
  covers a package's bytes, parts, expanded bytes and compression ratio, the open documents' count and bytes,
  and an asset's bytes and pixels. A wrong declared type or an unreadable ZIP has no numbers.

- Big packages can be sent as blobs: one blob may be up to 200 MB (`max_blob_bytes`, was 50 MB), the session's
  blobs together 400 MB (`max_total_blob_bytes`, was 100 MB) and its open documents together 400 MB
  (`max_total_document_bytes`, was 200 MB), so two packages at the 200 MB package limit fit. User decision
  2026-12-09.
- A blob or an open the application makes that breaks a limit now reaches Python with that limit's numbers
  (`limit`, `given`, `setting`), as the tool's refusal has them.

- `Host` holds decks itself: its formats are Word's, the deck format and the package format of
  workbooks; `Host.held_kinds()` is `["xlsx"]`, and `settings.held` names `xlsx` only. `Host(...)`
  takes `deck_min_text_size` (JSON text: points, or points by `body`, `table`, `chart`) and
  `asset_kinds` (the kinds whose format offers the asset catalogue; `None`: every format) and
  `kinds` (the kinds whose tools the toolbox offers; a format of another kind holds its documents
  as packages, with no tools, so a toolbox of one kind's tools hears of no other kind's).

- The core's `Host` holds workbooks itself (`workbook=`: xlsx-agent's `format(...)` settings as
  JSON, checked for their form), and a session takes its own workbook settings
  (`HostSession.set_workbook_settings`: declared tables and write policies). `check_workbook_settings`
  checks either for its form. The application's own host's documents are gone from the core:
  `Host.held_kinds`, `HostSession.hold` and `held_moved`, the `held` and `format_tools` settings, and
  `HostSession.call`'s `held`, `holding` and `merges` keywords are removed.
- A call that reads a workbook's table -- its rows (`from`), one of its values (`{{t:...}}`), or the
  tables a check of numbers compares with -- is refused as not supported until workbook sources are
  served; a table that cannot be read for another reason is noted as before. A table or name the
  workbook does not have is `not_found`, naming the ones it has, so a call naming its own document's
  table is told so as before.
- A source refused because its document takes no such address (`from: "d1/t:Stock"` of a Word
  document) offers the sources there are -- the session's datasets and the open documents' tables --
  in place of no option at all.

- `open_document` of a blob no format opens offers the kinds the toolbox offers only, not a kind the
  host keeps as packages with no tools.
- A check of numbers on a deck is refused as not supported (`"check numbers on a deck"`) until the
  deck's facts are ported, in place of saying decks give no texts.
- A workbook's table the call misspells is `not_found` with the nearest names as its options, as
  xlsx-agent 0.1 gave them; a source refusal's options keep a table that waits for its port.
- An application's open that a format refuses as not supported raises the tool's refusal
  (`ooxml_core.OpenRefused` carries its JSON).

- Undoing a step from under later ones (a slide's change, or your own change past someone else's) now leaves the later steps as if it had never been made, as 0.1 did: undoing them next brings back the states they were made on, with those states' numbers, instead of new ones.

An opened deck reports the problems it opened with, as pptx-agent 0.1 found them: `open_document`'s
`baseline_problems` counts them, and `describe` lists them. These problems are content types, dangling or unknown
relationships, orphaned parts, child order in slides, layouts and masters, table grids, the slide list and its
sections, and undeclared `mc:Ignorable` prefixes. Before, a deck reported none.

- `describe` on a deck answers as pptx-agent 0.1.27's: its size; each slide's id, title, layout, shape count, content area and notes; its theme (colours, fonts, roles, tints, table styles); its masters and layouts with their placeholders and own text; its properties; the problems it opened with; and its comment threads. A layout placeholder without a frame of its own takes its master placeholder's frame as PowerPoint matches it (decision `describe-placeholder-box-2026-12-02`; no deck of the corpus differs from 0.1).

- `ppt_read_slides` with `detail: "outline"` and `find_text` on a deck answer as pptx-agent 0.1.27's: the slides as Markdown under their shape ids (titles, text with lists by the bullets the paragraphs show, pictures, tables, charts, SmartArt, groups and speaker notes), and every match of a text or a Python regular expression on the slides, layouts or masters. `ppt_read_slides` with `compact` or `geometry` still answers not supported yet, and `svg` until the agent view is served.

- `ppt_read_slides` with `detail: "compact"` or `"geometry"` on a deck answers as pptx-agent 0.1.27's, from the slides resolver: per shape its box, the fill drawn (a solid fill's colour as written with the colour it resolves to), its text with its sizes and colours and where the drawn colour comes from, its text frame's settings as they apply, its outline, connections, picture pixels and table cells; `geometry` adds where each shape is drawn on the slide (`drawn`, a table's rows grown to fit their text). Where PowerPoint draws a fill or text colour differently from 0.1 (a theme fill style's colour transforms, `fillRef` 1000 and the background styles, a placeholder's inherited shape style, a non-solid text fill), the answer follows PowerPoint. The outline's list markers now come from the resolver. `svg` still answers not supported until the agent view is served.

- `ppt_design_facts` on a deck answers as pptx-agent 0.1.27's: the palette by hue family with the colours that are not theme colours, sets of like shapes with their fills and the legend that shows them, the largest empty regions of the content area (or a region) with the panels in it, alignment lines and near-misses, the shape vocabulary, the text sizes, and the lines that cross text with their stacking order. Shapes are measured from the slides resolver and the slide's text layout, so where text is laid out differently from 0.1 the empty regions and crossings follow the layout PowerPoint measures.
- The shape PowerPoint draws for an `mc:AlternateContent` (its choice, else its fallback) is a shape of the deck: it has an id and is listed by `describe`, `ppt_read_slides` and `find_text` like any other, and counts in the design facts. pptx-agent 0.1 skipped these shapes. No other shape's id changes.

- One home for records of placed values and the parts an edit releases: a text's facts and labels follow
  an edit by `ooxml_provenance::facts` for every format (moved from the Word model), and relationships an
  edit stopped using are released with the parts only they led to by `ooxml_opc::release` (moved from
  Word's editing crate); a part copied beside itself (`ooxml_opc::write::with_copy`). A deck keeps its
  records in its shapes' tags parts as pptx-agent 0.1 does (`ooxml_slides::provenance`), and a deck edit
  settles: the relationships the parts it changed stopped using are released.

- One colour specification parser (`ooxml_colour::spec`): `accent1 lumMod=75%`, `Text 2`, `#1F4E79` read as
  pptx-agent 0.1's `Color.parse` and ooxml-edit 0.1's `color_element` read them, the theme colours the
  caller's (a deck's with `phClr`, a chart's without). Charts use it in place of their own; a colour's
  element is written by `ooxml_drawingml::text_format::colour_element` for both. Its refusals are one set of
  words: a blank specification and a bad modifier value (`x%`, `nan%`, `inf%`) say what a colour takes
  instead of Python's own errors.

- `Host` takes `deck_font_dirs` (a list of folders): the application's own font folders, which a deck's text is
  measured with (its checks' fit facts, fitted heights, a table's rows). A deck's SVG pictures' PNG fallbacks are
  drawn with them and then the font bundle (ooxml-fonts), the system's fonts after them only without a bundle.
  The faces are read once per process for each set, each family's measure table built when first asked for.

- **ooxml-core depends on ooxml-fonts**, the open fonts (OFL) slides are drawn with: pptx2svg-fonts' files under a
  new name. The module finds its files folder when it is imported (`ooxml_core.FONT_BUNDLE`, `None` where it is not
  installed as files), and every `Host` draws decks with it after the application's own folders: a host no longer
  needs to be handed the bundle.

- `xlsx_read` of a wide range reads only the rows its page shows. A page's rows are read, typed and given one
  at a time, and reading stops at the row where the page's character budget runs out. Before, every row up to the
  row limit (50 by default) was read and typed, and most of them were then dropped. On a 226-column used range,
  50 rows were typed for a page that showed 2. A sheet whose rows or cells are out of order is still read whole
  first. The reply is unchanged.

### Fixed

- A deck call's or batch's reply checks on a version that cannot be read as a deck now say the check could not
  run: `validate` carries one new problem `unreadable_part` naming the part, as the save gate does. Before, the
  reply carried no checks, which read as nothing found.

- A caller's own undo and redo among many writers no longer depend on thread timing: an own undo taken out from under
  later steps stays redoable across new steps (as ooxml-edit keeps it; only plain ones go, in commit order), and an undo
  whose step became the newest meanwhile is a plain undo. An own redo entangled with later changes is refused as
  `entangled` ("... cannot come back: <parts> changed since the undo"), and an own undo whose step was handed back or
  whose later steps changed meanwhile no longer answers `internal`.
- A deck refresh that takes the other editor's presentation part whole keeps its slides on their own relationships: a
  slide added on one side while a comment was added on the other no longer points at `authors.xml`.

- A copy now depends on every part it is made from. This covers a slide duplicated with `ppt_manage_slides duplicate`, a shape duplicated with `ppt_arrange`, a piece `ppt_follow_sample` brings from a slide of the same deck, and a layout duplicated with `ppt_edit_master`. The parts are the slide or shape's relationships, its notes page, and the charts, embedded workbooks, diagrams and other parts copied with it. Before, a copy made while another writer changed one of those parts (for example, a chart's legend moved by `edit_chart`) could commit beside that change without preparing again, so the copy kept the part as it was before the change.

- Concurrent deck edits prepare again when another writer changes what they decided on: a picture delete that
  drops an image kind's `Default` content type, beside a picture of that kind added; a record or fact written to a
  shape's tags part, beside a change to that part or its relationships; slide numbers kept current, beside a slide
  number written; a layout delete, beside what related to the parts it removed.

- **A deck's embedded faces draw its text again** (lane ph4-wf): `render` draws a family the deck
  embeds with the deck's own face, ahead of the host's font folders, as PowerPoint and pptx2svg 0.3.10
  draw it. Since the move to Rust such text was measured with the embedded face but drawn in the
  bundle's default (Arimo). A slide loads only the embedded families its text names; the faces it
  draws with are kept within the document's cache budget, and drawn without keeping where the
  budget cannot hold them.

- When another editor's version comes in, the steps a deck hands back no longer depend on timing. Before, what our steps changed in the comments and the presentation part was read before the store closed its gate for the refresh. A step committed in that gap was missing from what was read, and it was handed back as though it had changed the same comment as theirs. Now what each step changed is read with the gate closed, from the step's own versions.

- When a deck removes a part that nothing uses any more, the removal now depends on every relationship to that part. This covers deleting a slide with `ppt_manage_slides delete`, and any edit that drops a picture, chart, diagram or hyperlink. Before, a removal prepared while another writer was dropping their last use of a shared image could commit next to that writer's change without preparing again, so the image stayed in the deck when nothing used it. The reverse could happen too: a removal could commit beside a new use of the part. Now a write that relates a part to another part, or stops doing so, makes such a removal prepare again. Writers that touch other parts are not affected.

- Fixed: more deck edits, prepared again after another writer changed the deck, worked on what the call had read.
  This could write to a slide, layout or chart that was gone, or fail with an `internal` error after drawing ids.
  Each now finds its target again every time it is prepared, before it draws an id. Where the target is gone, the
  call is refused as `not_found` with nothing drawn. This covers `ppt_manage_slides` `set_layout` and `import`,
  `ppt_add_slide`, `ppt_draft_slides`, `ppt_add_table` (with `continue` too), `edit_chart` (`add` and edits),
  `edit_smartart`, `ppt_set_theme` and `ppt_follow_sample`. It also covers `ppt_edit_master`'s `set_prompt`,
  `add_placeholder` and layout actions.
- Fixed: a place in the slide list (`at`, `to`) that the list no longer reaches is refused as `invalid_arguments`
  before an id is drawn. Before, it failed after the draw.
- Fixed: `ppt_edit_master` `delete_layout` checks again which slides use the layout. A slide another writer put
  on it meanwhile now moves with the others to `reassign_to`, or the delete is refused. Before, the layout was
  deleted from under that slide.
- Fixed: `ppt_set_theme` maps `bg1`, `tx1`, `bg2` and `tx2` through the master's colour map as the deck has it
  when the step is made.
- Fixed: `ppt_manage_slides` `import` now draws the new slide's id after the slide is copied, as pptx-agent 0.1
  does. A slide that cannot be copied is refused with nothing drawn.
- Fixed: speaker notes of a slide another writer deleted (`ppt_set_text`, `ppt_format_text`) and
  `delete_empty_placeholders` on such a slide are refused as `not_found`, not as an `internal` error.

- A deck version that cannot be read as a deck is now refused by the save gate with a new problem
  `unreadable_part` naming the part it could not read, in the same shape as a workbook's. Before, the deck's
  validation was skipped and the save went through unchecked.

- A call of a workbook or deck tool naming a dataset that is not there (`d:nothing`) with `doc` given answers that
  document and its version, as xlsx-agent 0.1 and pptx-agent 0.1 did, in place of no document. Word's tools answer
  as before.

- Taking in another editor's version (a co-authoring refresh) no longer fails with `Entangled` when what it changes
  grows while it is prepared (a part it then takes whole). The second round of take-backs now counts the first
  round's as its own, so a step whose undo cannot be moved past them is taken back exactly. Before, that step's
  take-back was refused and the refresh failed.

- Taking in another editor's version takes this session's steps back strictly newest first. Before, a step taken
  back exactly (to its own "before") could bring back an older step that had just been handed back. The version
  that step's hand-back made then held content it shouldn't, and that version's write stamps missed the change, so
  an edit prepared on it could commit over it without a conflict. The take-backs are now worked out first and
  published together with the other editor's version.
- An undo or redo asked for while another editor's version is being taken in now waits for it instead of running
  between its take-backs. Asked for from inside the take-in itself, it is refused (`InReceive`).

- A workbook written cell by cell by the Rust workbook writer (a chart's embedded workbook too) now saves its
  shared strings as Excel saves them: the items no cell uses any more are dropped, the others kept as they are
  (rich text and phonetic runs with them) in their order, every sheet's indices renumbered, written or not, and
  `count` and `uniqueCount` brought up to date. Before, a text blanked or written over stayed in
  `xl/sharedStrings.xml`. A workbook nothing was written to still saves as the bytes it was opened from. The
  items are only recounted where a cell could be misread (a macro sheet, shared-workbook revisions, a strict or
  non-UTF-8 worksheet).

- `Store::undo_step` under later steps: the later states it rewrites draw from the document's ledger as it stands, so a
  later take-out restoring one never repeats an id the document holds (a Word textId, say).

- `check`'s `validate` always has `warnings`, an empty list when there are none, beside `problems`
  (whole and scoped), as the release page describes. Before, it was left out when empty.

- Fixed: `edit_chart` `set_legend` on a chart whose legend is shown now moves it to the position asked, as
  PowerPoint and Word move one: its position written, its layout (a manual one too) taken away, set not to overlap
  the plot, its look kept. Before, as in pptx-agent and docx-agent 0.1, the legend stayed where it was while the
  reply said the chart changed.
- Fixed: an `edit_chart` action that finds the chart as asked already (the same legend position, title, values,
  labels, look) makes no version and says so: `changed` is empty, the summary starts "Nothing to change" and a
  warning says nothing was changed. Before, the reply named the chart as changed.

- A CMYK or YCCK JPEG is drawn in its colours instead of nearly transparent. It is decoded by the raster itself, as
  Office reads one (a CMYK file without Adobe's marker inverted all the same), and its inks are converted plainly,
  (255 - ink)(255 - key). Office draws them through a CMYK profile, so colours still differ from it until Windows
  PowerPoint's default is measured (`observations/cmyk-jpeg.json`).

- A deck's changes feed follows each call's date and language: its token names the field key a client's drawing was
  made under (`<nonce>-<seq>~<key>`), and where a call's date or language makes the date fields show something else,
  the answer adds the groups of the slides that may show one that differ from the client's drawing. A clock that
  moved without changing what they show sends nothing more; clients in different languages each get their own; a
  token of no key gets those slides whole. Word's tokens are unchanged.

- The host takes `Limits.image_cache_bytes` (it was ignored): `HostSettings` reads it and each session's context
  (`ooxml_base::Limits::image_cache_bytes`) gives it to every document's `ImageStore`, Word's pages and a deck's
  slides alike. The bound is per document, not one budget for the host as in 0.1 (sessions can live in separate
  worker processes); each image counts its PNG and 256 bytes, as 0.1 did, least recently used let go first. An image
  larger than the whole bound is still drawn and returned, but not kept, as 0.1's toolbox store did.
- `Package` shares its limits instead of copying them into every version and change.

- A deck's changes feed writes date and time fields as `render` draws them: at the call's date, else the session's
  clock (it took the epoch), and in the call's locale's language, else the session's (it took none, so en-US).
  Two views of one slide no longer differ.

- A deck's text and table edits no longer cost a walk of the whole package. Two versions of a package are compared by
  the parts they do not share (`Package::changed_parts`, `same_parts`), so a version's validation, its change list
  and a version read for an edit look again only at what the edit wrote; a version that wrote no relationships nor
  the presentation, content types or core properties part is read as a deck by the version before it
  (`Deck::read_from`). The output is unchanged.
- A deck's changes feed paints with the embedded faces the open deck keeps for its tools, instead of decoding them
  again for every version it paints. The answers are unchanged.

- `xlsx_read`, `xlsx_query` and `xlsx_derive` called without `doc` and naming no `d:` dataset are refused
  `invalid_arguments` at `doc` ("doc names the workbook (only a dataset, d:, needs none)"), as xlsx-agent 0.1
  refused them, with the call and a `doc` to fill as the way out. Before, they were refused as not supported
  (`"<tool> on a dataset"`).

- xlsx-agent: header detection reads the cells of a column a declared table hides as blank, as 0.1 did, so a
  block beside such a column no longer starts in it (`describe`, `xlsx_read` of a detected region).

- xlsx-agent: a workbook is read in the session's locale from the moment it opens, as 0.1 did (numbers and
  dates stored as text are recognised by its separators and date order), in place of always en-US.

- A file that is not a ZIP archive at all is refused as "File is not a zip file", in 0.1's words.

- A regular expression that Python refuses (a repeat with its minimum past its maximum, a group name
  that is not an identifier, a look-behind of no fixed width...) is refused on every format, where a
  few were matched as another engine read them.

- A number in a tool's arguments, or in a dataset the application keeps, reads as the number written: JSON
  text is read with `serde_json`'s `float_roundtrip`, so a float's shortest text (`0.09930555555555555`)
  is no longer read one unit in the last place off.

- A workbook profile's mean of a column holding only negative zeros is `0.0`, as xlsx-agent 0.1 gives it, not
  `-0.0`: sums are read as CPython's `math.fsum` reads its partials, which keeps no zero. The exact sums, rationals
  and `round` that `xlsx_derive` will use are in place (E3-3a).

- A float is written as Python's `repr` writes it where two shortest digit strings are equally near it: the even one
  (`860439047531113.2`, not `860439047531113.3`). Rust's own formatting broke those ties upward; about 1 double in
  1,400 of a broad sweep was written otherwise than CPython writes it, in messages, Markdown and `round`'s digits.

`xlsx_set_cells` no longer gives a cell that is already there, with no format of its own, its row's or column's format: only a new cell takes it, as in 0.1.

- A workbook whose `t="s"` cells name no shared-string item (its table missing or not related) is written:
  `xlsx_set_cells` no longer fails with an internal error there. Such a cell reads as no value, as the reader
  reads it, and a write over it replaces it. A part the save's structure check cannot read is reported as a new
  problem, `unreadable_part`, naming the part, and the save is refused; the check is never skipped.

Writing many rows of a workbook (xlsx_set_cells) no longer slows down with the size of the sheet: the rows written are put into the sheet once per call, and new shared strings appended once, instead of copying the sheet for every cell. The workbooks written are byte-for-byte the same.

Repeated xlsx_set_cells calls on a large sheet no longer pass over every row of the sheet per call: what the next call needs (merged areas, array blocks, protection, the used area, the writer's row index and measured dimension) is carried from the version a call wrote, and read afresh after any other edit or an undo. The workbooks written are byte-for-byte the same.

- Workbooks: `xlsx_set_cells` and `xlsx_write_table` answer as xlsx-agent 0.1 does where they answered `internal`. A cell reference in the file that cannot be read (`B03x`, `XFE3`) is `invalid_arguments`, worded as 0.1 words it. A strict workbook is refused (`strict`), after a block's own problems. A table whose `ref` is not a range no longer stops a write to its sheet. A write that needs a cell format a workbook without `cellXfs` lacks is `not_found`.
- Workbooks: a write no longer renames a table's column after its header cell. 0.1 refuses a write to a header cell, so a name already apart from its header stays as the file has it.

- Workbooks and chart workbooks: a table whose `ref` has junk after its area (`A1:C4'`, as some generators write it) is read as xlsx-agent 0.1 read it, the area it starts with, and written back clean when the sheet is written; a chart's values on such a workbook are edited instead of refused not supported.

- **Justified slide text** (lane ph4-jt): paragraphs aligned `just`, `justLow`, `dist` or `thaiDist` are drawn
  justified, as PowerPoint draws them, instead of ragged from the left. A line's spaces after its last tab share the
  extra width; a line with no space that holds East Asian text spreads it between its characters; `dist` also
  stretches the last line, its spaces up to half an em and then every gap between characters. The SVG carries
  `word-spacing` and `letter-spacing`, so its text stays whole. A body anchored `just` or `dist` stands at the
  bottom, as in PowerPoint. Thai text under `dist` and `thaiDist`, and right-to-left paragraphs, are not covered yet.

- A picture too large to draw safely no longer takes the process's memory: before it is decoded, each slide's and
  page's pictures are charged against a decode budget read from their headers (64 Mpx or 256 MiB a picture, 128 Mpx
  or 512 MiB a slide or page). One over its budget is drawn from fewer pixels: a PNG read row by row however large, a
  JPEG by its scaled decode, an interlaced PNG or a WebP decoded whole up to 128 Mpx and then halved. One that cannot
  be (a side over 65,535 pixels, a GIF over 64 Mpx, an interlaced PNG or WebP over 128 Mpx, a progressive JPEG needing
  over 512 MiB) is left out of the PNG; its outline still draws, and the SVG is unchanged. Word's `render` says each
  with a `picture-reduced` or `picture-refused` warning naming the page and the picture's media parts; a slide's
  drawing carries the same notes (`SlideRaster::drawn`). Pictures within their budgets draw as before.

- A picture PowerPoint cannot display now draws PowerPoint's placeholder in its frame, in the SVG and the PNG: the
  frame white inside a thin grey border, a small icon and "The picture can't be displayed." (in Dutch where the
  caller's language is Dutch; in English for any other), with the picture's outline. This covers a picture whose media
  part is missing (it drew nothing before, its outline included) and one whose header says a side over 65,535 pixels or
  a GIF over 64 Mpx (left out of the PNG before). A picture refused only when drawn still leaves the PNG with its note.

- A slide's PNG drawn at a width or height (`SlideRaster` with `Fit::Width` or `Fit::Height`) is the size its SVG
  states at that width, the other side in proportion and rounded: an A4 slide 1240 px wide is 1240 x 1755 px. A slide
  whose size is not a whole number of points is drawn on its size in whole points, halves up, as PowerPoint pages it
  (decision slide-page-whole-points-2026-12-10); the changes feed's frames state the same page.

- Slides: charts follow more of PowerPoint's measured layout. Horizontal bars whose category axis crosses inside the plot (all or some values negative) put their category labels beside that axis and take no label band at the left; a horizontal value axis' first and last labels overhang the plot's ends by half their widths, beside a right legend too. A legend placed by hand (`c:legend/c:layout/c:manualLayout`) is drawn in its box. Under a plot area placed by hand, a side legend stays where the automatic layout puts it, axis titles stand just off the plot's labels, and an outer layout keeps only the end labels' room at its other edges. Word's charts are unchanged.

- Slides: charts follow PowerPoint's measured rules. A plot area placed by hand (`c:manualLayout`, inner or outer) is drawn where it is placed; a chart's own colour map (`c:clrMapOvr`) is honoured; the grid and axis lines of a chart in Office's chart style (`c14:style`) are grey (`#898989`); a negative horizontal bar's outside-end label stands at the bar's left; an empty `c:title` reads "Chart Title", a chart with `autoTitleDeleted="0"` and one series shows the series' name, and an automatic title is 10 pt (18 pt in the chart style). Word's charts are unchanged.

- A slide's SmartArt is drawn again, from the drawing PowerPoint cached for it, as pptx2svg 0.3 drew it: its shapes
  in the slide's theme and text styles, each label in its own text box. A diagram whose drawing is missing draws as
  an empty frame. Word's SmartArt reads the cached drawing through the same reader and draws as before.

- A SmartArt drawing made without a cached one now sets text sized by hand (`custT`) as PowerPoint 16.106 does: its
  text box insets and bullet indents follow the hand-set size rather than the layout's fitted size, its runs keep
  the size they state (none where they state none), and an empty child keeps its empty paragraph in place.

- An atomic batch that is refused keeps the ids its ops drew, as a refused call does, so an id is never given twice. A co-authoring refresh takes a step back exactly even when refused calls' draws came after it.

- Decks: a call's checks lay a slide's date fields out at the call's date (one for the whole call), not at the
  session's clock.
- Decks: `ppt_set_text`'s `data.fits` gives a fit for a shape whatever it holds, as pptx-agent 0.1 does: an
  emptied shape needs nothing, and an emptied placeholder has no lines. A growing box's (`spAutoFit`) fit says
  `autofit: "shape"`.
- Decks: a table's or chart's graphic frame that is a placeholder counts as one in the collision checks, as in
  0.1.

- A host batch says what each op that changed its document touched again (`touched_by_op`, keyed by op,
  as ooxml-edit 0.1's batch says it): each op's touched from the state it was applied to through the
  version it made, by the same reading a call alone gets; an op that touched nothing is not named. A Word
  batch says none, as 0.1's did (`FormatDoc::touched_by_op`).

- In a batch, an op refused before it ran (its arguments refused as planned, or its document not open) now
  claims the refs it asked for, like an op that ran and failed: a later op that names one is refused with
  "$name was to be made by ops[N], which failed: fix that op and resend both", not "no ref $name".

- Word pages draw automatic text as Word 16.106 does (probe C1): white where the topmost shading behind it is dark,
  30 R + 59 G + 11 B below 6000 -- the run's, else the paragraph's, else the cell's, else the text box's fill.
  Before, a text box turned it white below a Rec. 601 luma of 74, a cell below 60 with Rec. 601's weights,
  paragraph and run shading never did, and a highlight kept it black; a highlight now never changes it.

- Concurrent Word edits: a tracked removal that reaps a picture (of one's own insertion, a comment, note, control
  or table) prepares again when another writer adds a picture of the same image or kind beside it, so no
  relationship points at a removed part and no picture is left without a content type.

- A file saved as another kind of its format -- a deck saved as a template or the other way round, a workbook saved as
  `.xltx` or made from a template -- writes `[Content_Types].xml` with Office's declaration
  (`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` and CR LF), as ooxml-edit's `content_types_with` wrote it,
  in place of the generic writer's single-quoted one. Word's saves wrote it so already and are unchanged.

- **A picture fill draws its picture's effects** (lane ph4-wf): a slide background or a shape
  filled with a picture draws its `a:blip`'s effects as a picture does, as PowerPoint draws
  them. At `a:alphaModFix` 50 % it shows half over what is beneath it (a background over the
  slide's white base), where it was drawn opaque; `a:grayscl`, `a:duotone`, `a:lum`,
  `a:biLevel`, `a:clrChange` and `a:blur` are no longer dropped. `check`'s contrast judges text
  over a see-through background against that background over the white base, as PowerPoint
  shows it (336699 at 50 % is 99B2CC, where it counted as 336699).

- serde_json goes from 1.0.154 to 1.0.157 for two advisories: RUSTSEC-2026-0649 (a RawValue deserialized from a
  Map skipped JSON validation) and RUSTSEC-2026-0650 (parsing a Value from untrusted input could overflow the
  stack). The output is unchanged.

- **A slide is drawn on white, and with no background on its `bg1`** (lane ph4-wf): a slide whose
  background lets anything through (alpha below 100 %, a gradient with a see-through stop, a
  picture that may hold transparent pixels) is drawn over opaque white in its SVG and PNG, as
  PowerPoint composites it, whatever the theme or colour map. Its PNG has no transparent pixel
  any more; a viewer showed those black (a master background of alpha 0 rendered black slides).
  A slide that states no background anywhere is filled with its colour map's `bg1`, which is
  black under a dark map, as PowerPoint shows it. Before, that slide was white.

- **SmartArt text sized by hand without a size** (lane ph4-r3, R3c-4d): a run of a diagram's
  drawing that states no size is drawn at 18 pt, as PowerPoint draws it, not at the first size
  another run states; the deck's default text style does not reach diagram text. A point marked
  as sized by hand whose runs state no size is set at 36 pt in a drawing made from the layout.

- A Word document version that cannot be read is no longer skipped by the save gate or left out of a reply's checks:
  the save is refused and `validate` carries one new problem `unreadable_part` naming the part (the main document
  part as opened where the error names none), as decks and workbooks do. Before, the reply carried no checks, which
  read as nothing found.

- A workbook's open no longer reads its calculation chain for the structure baseline, which checks no sheet's
  cells; the save gate streams the chain once per workbook (again when an edit writes it) instead of building it
  as a tree. Same issues; a calculation chain that is not well-formed no longer fails the open (decision
  xlsx-calc-chain-at-open-2026-12-10).

## 0.13.0 -- v2026.12.01

### Changed

- Internal (decision D6): `Host(..., assets=(folder, index))` reads an application's asset catalogue
  for its Word documents, and `tool_specs(kind, assets=True)` gives the definitions with one.

### Removed

- **The module is internal** (decision D6, Phase 3 E2): only ooxml-edit's facade and docx2svg import
  it; applications and the format libraries use `ooxml_edit.tools` and `ooxml_edit.chunks`.
  Removed with the Python host of Word documents: `Session` (and `open_group`), `StepGroup`,
  `GroupMark`, `CallOptions`, `CallDocuments`, `CallLayout`, `CallWriting`, `CallContext`,
  `CancelToken` and `Limits`, the Python callbacks they carried (blobs, a placer, a host's
  tables), and the host's names for documents. `HostSession.view` and `page_svg` take the document,
  `since`, the page, the token and the text mode only: the document's own engine lays it out,
  within the host's limits.
  Instead: `ooxml_edit.tools` (the `Toolbox` and its sessions; `HostedSession.live_view` and
  `page_svg`), `ooxml_edit.tools.hosted` for a format library, and `ooxml_edit.chunks`.

## 0.12.2 -- v2026.11.27

### Added

- The Word tools behind docx-agent 0.2.4's forms (round 60): `replace_text`'s `range` and `regex` (R139),
  `word_insert_markdown`'s `at: "replace:..."` and `like` for list levels (R141), and `like` under a
  one-level list moving as Word's list indent moves it (F-2c). docx-agent's CHANGELOG has the detail.

### Fixed

- The first edit of a large Word document whose paragraphs, rows and drawings had no ids (Word stamps none)
  is linear in its blocks, not quadratic: a part's ids are drawn in one draw per seed, and the id map's
  repeat check, renames, aliases and rewrite no longer walk everything per block. An 80,922-block document's
  first edit: over 20 minutes before, 3.8 s now; 7,101 blocks: 12.4 s before, 0.42 s now. Every part's bytes
  and renames are the same as one draw per block gave (272 fixtures and corpus documents compared).

## 0.12.1 -- v2026.11.26

### Added

A saved file's MS-FSSHTTPD 2.4.1 chunks for a co-authoring host (the design page "CyberAI as an Office Client",
request 4; lane coauth-2): `ooxml_core.chunk_file(data)` cuts and signs a file as Office does (an entry of at most
4,096 bytes one chunk signed SHA-1(header) XOR (CRC-32, sizes); a larger one a header and a data chunk; the central
directory the final chunk; a chunk over 1 MiB with random 1 MiB subchunks; a file Office does not analyse as ZIP in
1 MiB pieces) and gives `FileChunks`: its `chunks` (`FileChunk`: kind, entry name, offset, size, signature, random,
subchunks), `leaves()` as `(signature, size)`, the `root` and `delta(previous)`, a `ChunkDelta` naming the chunks a
host holding the previous version's leaves must be sent (`new`, `held`, `repeated`, `new_bytes`; an unchanged large
entry is reused through its parent leaf). The chunking is the shared Rust package layer's (`ooxml_zip::chunks`), so
docx, pptx and xlsx saves are signed in one place; written from the probe side's clean-room description and held to
its four test vectors byte for byte.

### Changed

- `Session.edit`'s fifth value is now the version the call's first edit was applied to, held (an
  `ooxml_core.Version`; its `state` the number it was), instead of that number: a host reads what
  the step changed from it, however many steps other writers commit meanwhile. The number alone
  could name a state the session's undo history had let go by then.

Word's part of the session is its own crate, `ooxml-session-word` (architecture review Phase 3, lane ph3-format, PR
A2): Word documents' opening, state, tool calls, checks, save gate, live view and page engines. `ooxml-session` is
format-generic and depends on no Word crate; a session is made with its formats (Word's, and the kinds Rust does not
own yet as packages). Tool results and the Python API unchanged.

- The Rust host's core (phase 3, D1a; crate `ooxml-host`): one call's pipeline from a tool's name to its
  reply -- a namespace stripped and another spelling of one tool read as it (with a note), a withdrawn tool
  refused with what to call instead, an unknown name answered with the tools and actions it most likely
  means; the roles a tool, an action or a call needs, refused in today's words; one acceptance (the tool's
  own, rule 1); `$name` refs on the declared paths, a changing call's ref names folded and owned first; a
  retry key's repeat; the handler run by the document's format on the version the call reads, what it
  leaves (`OpEffects`: refs, datasets, files, images) applied only once its change is published; the
  format's checks of a changing call; each call's record (its arguments' digest and shape). Problems in one
  shape (`code`, `part`, `element`, `message`, `severity`). Blobs are a format-neutral value the session's
  store stands behind. Nothing dispatches through the host yet: tool output is unchanged.

- Block identity in the Word layout (phase 3, LK1): every paragraph and table the layout reads from the body,
  the headers and footers and the notes now carries its block key beside its path, and a version holds its
  story parts' names. Painted lines, spans, paragraph rules, inline pictures and drawings, and the layout's
  line facts carry the key (a span its run's place), and the page SVG names them through the version's names.
  A note's blocks are named from their note by id, as the layout writes them. Output is unchanged.

- Block identity in the Word layout (phase 3, LK1b): table borders and cell shading are anchored on their table's
  cell at its place as written (kept beside the final view's rows), line numbers on their line's paragraph, column
  separators on the block holding their section's `w:sectPr`, and a text box's items are named below their
  drawing's name. A page's facts list the blocks it draws something of by anchor beside their paths. Every line
  and rule but a separator the layout makes itself is now named through the version's names. Output is unchanged.

- Block identity at the Word layout's output edges (phase 3, LK1c): the python layout rows' line ids and page
  blocks, a range's counted lines, the placeholders the coverage and the check list, and the live view's
  paragraph ids are now named through the version's names from block keys (each asserted against its old path
  in debug builds). The facts read from the page tier stay under paths until LK2. Output is unchanged.

- Refs and text facts as Rust session services (phase 3, C1): a document's refs by state number with their
  owners (undo, redo and scoped undo bring back each state's refs; refs outlive a close), their resolution on a
  tool's declared paths (`$name/rest`, a span's ends, the camelCase fold and its note, the misspelt suggestion,
  "was to be made by ops[N], which failed", the refusal to point another caller's ref elsewhere), the ref-name
  rule in words, and `{{d:...}}`/`{{t:...}}` references parsed and written in the locale (at most 50 per
  text, braces that look like a reference refused). A source's values (`Cell`, `SourceRows`, a cell's label, a
  date pattern) move from the Word tools to the shared tool contract. Nothing dispatches through them yet: tool
  output is unchanged.

- Datasets, sources and the session's stores as Rust session services (phase 3, C2): a dataset as a typed
  value in the shared tool contract (columns, rows of values, each value's sources, keys, type labels, the
  formula caches it was read from, number formats, Markdown worked out when first asked for, `from_records`, a
  run of its rows `d:x/#9:#16`); the session's dataset store in the order defined, within its limits of 50
  datasets and 50,000 cells, with staleness against each source's version now (undo makes a dataset current
  again, a scoped undo leaves it stale, a close keeps it as it was, a join's other sources count too) and the
  stale warning on every use; a dataset kept only when its call succeeds. A source qualified with its document
  (`t:x` as `d2/t:x`, with today's three refusals), read through the document's format (`FormatDoc::source`;
  docx takes none), and refused with only the sources that resolve. Blobs (checked by their bytes, images by
  their header, packages by their central directory), outputs and the image budgets. Nothing dispatches
  through them yet: tool output is unchanged.

### Fixed

- A font whose `cmap` or `kern` tables lay the same ranges over each other no longer stalls the Word layout
  or render (a document's embedded face or a font folder; found by the fuzzer, 246 s before, 1.9 ms now).
  A `cmap` subtable that claims more than its codespace (0x110000 for formats 12 and 13, 0x10000 for format 4)
  is refused whole, its characters unmapped; a `kern` table reads no more pairs than its bytes hold and stops
  at an Apple subtable shorter than its header. Fonts within the spec read as before (1,412 macOS and Office
  faces compared).

## 0.12.0 -- v2026.11.25.1

### Changed

The session is format-generic underneath (architecture review Phase 3, lane ph3-format, PR A1): each open document
is a format's `FormatDoc` over one generic history (`Stored`: undo and redo, a caller's own undo, step owners, state
numbers, step groups), and a version is held erased (`AnyVersion`). The tools register through
`ooxml_tools::Registrar` of their format's types and run as `ooxml_tools::Tool` in a `CallEnv`. Tool results
unchanged.

- Block identity, typed (phase 3, ID1): a block id is read into its story, kind (paragraph, table, row) and
  name (a durable paraId, a repeat `#k`, an invalid paraId, an ordinal `@n`, a table's row `/rK`), and written
  back exactly as before. Inside a document a block now also has a compact key (12 bytes) that the part's
  index makes and resolves in O(log n), and a version names a key's `data-docx-path` and id from the index.
  Nothing uses them yet: tool output is unchanged.

### Removed

`ooxml_core.tool_hosting` is gone (lane ph3-format, PR A1), with the Rust tools' `Hosting` flags (`blobs`,
`layout`, `keeps_written`): the Rust host hands every call what it reads, so no tool declares it. docx-agent lists
the few tools that read blobs, pages or values written by reference itself until its Python host goes.
Instead: nothing replaces it; every Word tool is the session's (read `served` as true for every tool
`ooxml_core.tool_specs("docx")` lists).

## 0.11.0 -- v2026.11.25

### Added

docx2svg's thin layer (lane svg-thin): `LaidPages.svg(page, width=None, height=None)` sizes a page;
`LaidPages.pngs(pages, raster, width=None, height=None, system=None)` draws pages as PNG with the faces
they draw, as the `render` tool draws them; `LaidPages.raster_files(pages)` gives the files a rasteriser is
handed for them; `LaidPages.coverage_summary()` gives the version's coverage. `WordFonts.face(family)`
says which installed file a face is laid out with, and `WordFonts.default_substitutes()` gives Word's
measured substitutes. `drawing_plan(svg, font_files, font_dirs)` gives the passes a text is drawn in where
two faces answer to one name, and `element_path(xml, path)` gives where a layout path's element is in a
part. A `PageRaster`'s own files are now handed over, after a document's faces, to the raster made for
its pages.

### Changed

- **A part saved with the bytes it was read with keeps its entry** (co-authoring request 1).
  The Rust package's save copied untouched entries raw already; a part touched but written
  again unchanged (a tree that writes the bytes read, bytes put back) was written with a
  new local header and central record ("version needed" 2.0, "version made by" 2.0, the
  external attributes `rw-------` where none), so its MS-FSSHTTPD chunk changed. Now its
  entry is copied as read wherever the header holds its sizes (no data descriptor, no
  needless ZIP64: `ooxml_zip::Archive::header_copyable`), as ooxml-edit's save does.

- A document's commit lock is now held only to publish (architecture review Phase 2, lane ph2-commit, PR 1). A
  commit checks what was written since its snapshot, and rebases and replays its changes onto the head, outside the
  lock. A command that keeps conflicting (a field update, a TOC, a list or comment edit that reads the whole
  document) now prepares behind a per-document gate instead of under the lock: other writers prepare meanwhile and
  publish after it, and reads, undo, redo and the history never wait for it. Results unchanged. The Rust session's `lock_times`
  reports how long the lock and the gate were held and waited for.

- A Word document's batch is now one transaction (architecture review Phase 2, lane ph2-commit, PR 3). Its ops run in
  it, each at a savepoint, and it commits once when `StepGroup.close` runs; until then only the thread that opened
  the group reads the ops' versions, and every other caller reads the head. The batch holds the document's gate from
  `Session.open_group` to its close, so other writers publish after it (as before). A second group opened by the same
  thread is refused; one from another thread waits. A `StepGroup` dropped unclosed takes back what it did and lets the
  document go. Handlers read the version their edits run on. Tool results unchanged.

- Step groups are gone from the store (architecture review Phase 2, lane ph2-commit, PR 4): every document's batch,
  of any kind, is one transaction its thread holds open (`Session.open_group`), as a Word document's has been since
  PR 3. Writers that waited for a batch's gate now publish before the next batch (or a command behind the gate) closes
  it again, so a host's batches sent back to back no longer delay the other writers past more than one batch. Tool
  results unchanged.

### Fixed

- Every version a writing tool makes has a valid, unique `w14:paraId` and textId on every paragraph and
  table row of every story, and its ids on every drawing, however the tool wrote it: stamped at commit
  after the command, from the id pool (never a retired id). Before, tools that do not stamp first
  (`word_fields` update among them) could leave a fixture's unstamped row, and Word then dropped every
  paraId of the document on saving it (paraid-durability.json, factors "row"; the new "tools" group
  measures the tools' outputs kept whole).

Architecture review phase 1 (lane ph1-seams, R2 #11): a document's page engine that a panic
left mid-layout is no longer reused. The next call that takes the engine finds it made
again from its seed (the same fonts, options and budgets; nothing laid out, so the next
version is laid out whole), instead of an engine whose memos may be half made.

Architecture review phase 1 (lane ph1-seams, R2 #6): an edit reads the document's tracking
mode for its whole call, so a `word_set_tracking` that commits beside it waits for it: an
edit is never written under one mode and committed after the mode changed. `describe`
answers `tracking` (`{"author": ...}`, or `null` when untracked) from the session's mode.
Undo leaves the mode as it is (as before; Word's Undo does not switch Track Changes).

- **A pending tracked row deletion no longer blocks the reads (round 60, R137).** Deleting a
  table row with tracking on, where the row held text the file had when opened, left its
  cells' paragraph marks deleted, and `word_inspect` of any target and `word_read`'s final
  view were refused ("Accept All's cell ends") from then on, after a save and reopen too and
  for files arriving with a reviewer's pending row deletion; `word_edit_table` refused the
  table's next edit the same way. Word 16.106's Accept All removes such a row whole (the
  last row, every row: then the table goes, the paragraphs around it stay), so its cells'
  ends take nothing in: the reads answer, and the final view is Accept All's. Where the row
  holding a vertical merge's first cell goes, the merge starts at its first kept cell (empty:
  the text went with its row), or that cell stands alone where nothing continues it; a row
  going inside a merge whose cell there is no part of it (as a tracked merge across a
  pending row deletion writes it) leaves the merge whole -- in
  `word_read`'s final view and the render model alike (`ooxml_word_model::docx::tables::
  merge_heads`). Measured: `crates/ooxml-session/tests/integration/row-deletions-word.json`.

### Removed

- `ooxml_core.LayoutFallback` is gone: nothing lays a version out another way. `WordPages.lay_out` and
  `update` raise `NotImplementedError` (naming why and where) for a version the layout does not lay out yet.

  Instead: catch `NotImplementedError`; the tools refuse such a version as not supported yet, with a way out.

Architecture review phase 1 (lane ph1-seams): the host seams the port left are gone.
`Session.set_last_check` (a check the host made itself: every check is the session's),
`Version.ids_since` and `Version.changed_since` (what a Python view of the document followed) and the `updates` count in
`Session.stats()` (commits of parts through the bridge). `Session.last_check` and
`Session.last_laid` give the version they saw as a number, never `None`. `tool_hosting(kind)`
no longer says `served` for each tool: every Word tool is the session's; it says what a tool's
calls read from the host (`blobs`, `layout`, `keeps_written`).
Instead: nothing replaces `set_last_check`, `ids_since` and `changed_since` (`parts_changed_since` names the parts) (no host check or view is left to
use them); read `served` as true for every tool `tool_specs` lists.

## 0.10.0 -- v2026.11.23

- **A call names documents as its host does (lane P2c17).** `Session.call` and
  `Session.edit` take `names` (`{the host's name: the session's id}`; `CallContext.names`,
  `ooxml_session::DocNames`): the arguments name documents by these, the session finds them
  by them (only by them, where a host gives any), and the reply names them so -- its `doc`,
  its undo and way-out calls, its summary, a not-open refusal's way out. One session serves
  every host session of a process and numbers documents across them, so a host's `d1` was
  the session's `d3` from the second host session on, and a served reply named the
  session's id.

- **Charts and SmartArt in Word's reads (lane R1).** `word_read` writes a chart's or
  SmartArt diagram's one-line summary in its drawing's comment (` [chart: column; title:
  ...; series: ...; categories: ...]`, ` [smartart: Goals [Faster edits], Risks]`, a group's
  each ` [d:G/m chart: ...]`) and `word_inspect` gives a drawing's or group member's
  `chart` JSON (types, titles, legend, format, categories, series, dates kept as serials) or
  `diagram` JSON (layout, nodes with level and text) as docx-agent does, from Rust:
  `ooxml_chart::data` reads a chart part as ooxml-edit's `chart_model` does (integers and
  floats as written, `c:ptCount` counts, a series' name its reference's first point),
  beside the render model and sharing its format-code walk; `ooxml_drawingml::diagram`
  walks a diagram's data model as ooxml-edit's `DiagramModel` does;
  `ooxml_word_model::docx::graphics` finds a drawing's parts. These reads no longer fall
  back to Python (`unported` no longer names graphics; only Accept All's cell ends).

- **Compact lengths in the layout's structures (phase PL, lane L4f).** One compact form
  for every exact length kept in quantity: `ooxml_base::Compact<L>` (16 bytes, numerator
  and denominator inline, the exact value boxed where they do not fit; `ExactLength` for
  a length type). `ooxml_text::CompactUnits` is `Compact<Units>`, and
  `ooxml_word_layout::CompactPx` is `Compact<Px>`; arithmetic stays exact on `Units` and
  `Px`. A line's height (`LineHeight`, 192 -> 96 bytes) and a cell's stacked line
  (`StackedLine`, 176 -> 96 bytes, its stack with no spare room) keep their lengths so and
  read them through methods; a cell block's pitches too. Equal geometries are kept once
  (`Measurer::share`, swept with the measures): a document breaks its paragraphs at a
  handful. A measured cell shares the model's resolved cell (`ResolvedRow.cells` holds
  `Arc<ResolvedCell>`) instead of copying 880 bytes. A painted span's pens
  (`Span.xs`) are `CompactPx` too, read through `x()` and `pens()`, with no spare room.
  Answers are unchanged (the text and page differentials).
  Measures kept by a layout, counting allocator: 311 -> 192 MB on a 2,988-page document,
  149 -> 121 MB on a made-up 350-page report; the first layout's live bytes 471 -> 341 MB
  and 178 -> 149 MB; its time is unchanged (8.4 -> 7.6 s, 1.60 -> 1.54 s best of 3). All
  350 pages painted: 109 -> 77 MB.

- **Smaller text pieces (phase PL, lane L4e).** The text engine keeps a piece per
  character in every measure; a piece is 104 bytes, was 208. Its lengths (advance, kern
  pair, hyphen) are kept as `ooxml_text::CompactUnits` -- numerator and denominator inline
  where they fit an `i64` and a `u32`, the exact value boxed otherwise, so arithmetic stays
  exact -- its format is shared by the pieces of a run, and what a pair kerns under is
  derived from its run and format when kerning instead of kept. A measure keeps no spare
  room. Measures and lines are unchanged (the text differential).
  Measures kept by a layout, counting allocator: 353 -> 149 MB on a made-up 350-page
  report, 483 -> 311 MB on a 2,988-page document (where line heights, geometries and
  tables' cell flows are most of the rest); the first layout's time is unchanged
  (1.56 -> 1.50 s, 8.2 -> 7.7 s).

- **A chart's axis intervals no longer overflow on a vast plot band** (the `chart_layout`
  fuzz target's find). How many rungs a value axis has room for is floored to a whole count
  held to what an axis can use (none to `AXIS_MAX_INTERVALS` plus the end labels' lines)
  where it is made, for the side, radial and bottom axes alike, so a finite count past `i64`
  no longer saturates and overflows taking the end labels' lines; a decade is asked only of a
  finite positive value. Every in-range count is the same as before.

- **Layout answers by id, made per page (lane L4b, after review).** A version knows its
  body blocks' ids as docx-agent names them in its bytes (`LaidPages.ids_of`, and each body
  line's id in `body_lines`); its layout summary is made and compared in Rust
  (`LaidPages.summary()`, `LayoutSummary.compare(before, aliases)`), each page's taken from
  the version before where the relayout kept that page; its warnings likewise (a page the
  relayout kept is said again, not walked again: 16 s a version at 3,000 pages before, now
  only the pages an edit reached), its page counts once per section, a field's page found
  through an index; `LaidPages.line_texts(page)` gives a page's lines' text facts (inked
  characters, text sizes, ink, widest word) without reading a span into Python, and
  `page(page, lines=False)` its rules, pictures and drawings alone.

- **The layout's memory (phase PL, lane L4b).** A version kept no longer holds the
  document's parsed text parts (its pictures keep the package without the main part and
  its headers, footers and notes: those are the version's model); a version laid out from
  the one before shares every measure, page and block it did not change, and its `weight`
  is what it alone holds now. The engine's memos are swept once a version is laid out
  (what no version in use holds goes), so they stay at what the newest version needs
  however many versions follow; the machine's faces are read once per process and shared
  by every document. `MemoryBudget(limit)` (with `BudgetAccount`): what a process's
  engines keep that can be made again -- their pages' paint, now kept in Rust, least
  recently used let go first -- and its host's kept layouts, within one limit, each
  document counted apart, and beside it the memos the versions in use hold (`held`);
  `WordPages(..., budget=)`. `WordPages.stats()` adds `swept`, `paint_hits`, `memo_bytes`
  and `paint_bytes`.

- **Glyph outlines and pair kerning bounded on untrusted fonts** (the `glyph_ink` fuzz target's
  timeout and slow unit). `GPOS` coverage and class ranges are kept as ranges instead of spread
  out glyph by glyph (a malformed table's ranges claimed every glyph thousands of times); a
  feature table is read once however many records point at it, and a table stating more lookup
  references than it has pairs of bytes is refused. A TrueType glyph is read within its own
  bytes, contours must end in increasing order, and a glyph's outline -- composites and Type 2
  subroutines followed -- may follow at most 65,535 points, components or operators (the
  format's own 16-bit counts); past that it is refused, never cut short. Real fonts' boxes and
  kerning are unchanged.

- **docx-agent's reads served by Rust (phase P1, lane P1c).** `Session.commit(doc, parts)` hands
  a version's touched parts over as `update` does and returns the version it made, held
  (`ooxml_core.Version`: `doc`, `number`); `Session.head(doc)` holds the head. A call given
  `at=[version]` reads that version whatever was committed since, and `placer` answers
  `word_inspect`'s `layout` (called with the blocks asked, it answers where each is placed).
  `Session.call` now returns a third item: what only the application reads, as JSON text
  (`unported`: what of the answer is not yet given as the Python tool gives it).
- A part handed over is diffed with its tree in the version before and shares every subtree
  that did not change; a story part's lookups (controls, revision records, drawings, link
  anchors) are found in one walk and kept per block, so a new version reads only what changed.
- `find_text`'s `regex` takes Python's regular expressions (`fancy-regex`): matched as
  `re.finditer` matches them where the meaning is certainly the same, refused with why
  (and the call that finds the text as written) where it could differ or the pattern can
  match nothing.

- **Text boxes, text beside drawings, drawings in table cells, floating tables, frames and
  text effects laid out and drawn in Rust (lane L3g).** A text box's text is laid out as a
  story of its own in its text area and drawn in its drawing; a cell is laid out around the
  floating drawings anchored in it (beside or below them, held inside the cell, its row
  reaching down to them, aligned with its lines); a run's `w14:textFill` and
  `w14:textOutline` are painted. The fallbacks `floating table`, `drawing in a table cell`
  and `drawing text wraps around in a table cell` are gone; `text beside a drawing` and
  `frame` remain only in headers, footers and notes, `text box` only for a text box holding
  a drawing text wraps around or an inline drawing that is not a picture.

- **SmartArt, VML shapes and text paths painted in Rust; charts in any locale (lane L4d).**
  `ooxml_word_pages::drawings` draws a SmartArt diagram's cached drawing (`dsp:drawing`,
  found from its data model as ooxml-common's `diagram_drawing_part` finds it, its shapes
  resolved through the document's theme, colour map and font scheme as docx2svg's
  `diagram.py` resolves them), a VML rectangle, rounded rectangle, oval or text box as the
  DrawingML preset it is, and a VML text path (a watermark) stretched to its box by its
  face's outlines at its kerned pens, as docx2svg's `drawing.text_path_markup`; the
  fallbacks `SmartArt`, `VML shape` and `chart in another locale` are gone. `WordPages`
  takes the number locale a chart's numbers and dates are written in (`thousands`,
  `date_order`, `list_separator` beside `decimal` and `locale`). A page view's drawing
  slots say the faces their text is drawn in (`faces`). `ooxml-fonts` reads glyph outlines'
  exact boxes (TrueType `glyf`, CFF Type 2) and `GPOS` pair kerning (`Face::ink`,
  `Face::pair_kern`), as docx2svg's `outlines.py`.

- **Drawings painted in Rust (phase PL/P3, lane L4c).** `ooxml_word_pages::drawings` paints a
  page's pictures, shapes, groups and charts as docx2svg does (through `ooxml-render` and
  `ooxml-chart`, with Word's colours, theme style references and chart rules) and says what
  docx2svg says of them; the `drawing` fallback is gone. `LaidPages.svg(page)` takes no
  painter: nothing calls back into Python to draw.

- **The Word layout in Rust (phase PL, lane L4).** `WordFonts` (a machine's fonts, scanned
  once), `WordPages` (one document's page engine: each version laid out from the one
  before, given as its package's bytes -- only the parts whose stored bytes changed read
  again -- or as its touched parts, `update`) and `LaidPages` (one version: its pages'
  frames, its body's lines and blocks, keeps, page-number fields, coverage, each page's
  view and SVG, and digests of what every page paints), over the new crate
  `ooxml-word-pages`; `LayoutFallback` for a version it does not lay out as docx2svg does
  yet, with its reason. The interpreter lock is let go for every layout and paint.

- **Word reads in Rust (phase P1, lane P1a).** The session's `describe` gives every field of
  docx-agent's but `pages`, `problems` and `revisions.changes` (headings, sections, styles in
  use, revisions, fields, tables, drawings and named content controls added), and it serves
  `word_read`: the document as Markdown with ids, in the final, markup and original views,
  by range and with every story, its definition docx-agent's byte for byte. Both are read
  from the Word model (`ooxml-word-model`'s `docx` and `markdown` modules), whose `ids`
  module holds the block ids, the id ledger and the `docx-ids.1.` state as docx-agent does.
- **Word reads in Rust, part 2 (lane P1b).** The session serves `word_inspect` (without
  `layout`), `find_text` (a regular expression only where it is plain text) and `read_batch`
  (each op answered as alone, the answers within the batch's budget), and `describe` gives
  `revisions.changes`; every address form docx-agent's tools take is read by one resolver
  (`ooxml-word-model`'s `address`: bookmarks, content controls and text ranges added). A
  document's readings are kept for its latest versions: a read of a version read before
  reads nothing again, a block or span is read alone, and a new version reads only the story
  parts that changed; formatting is resolved once per style and property set.

### Added

`check` in Rust (lane CL1): a body paragraph holding a drawing the layout does not model (a
VML shape it cannot read, an embedded object) is laid out as a placeholder of its estimated
lines, as docx2svg does with `CARRY_ON`, and the layout carries on after it: `reflow`'s
coverage is `partial`, lists the placeholder (page, reason, `at`, message) and leaves its
block out of `blocks_laid_out`, `layout_warnings` say `layout-placeholder:drawing`, and
`layout`'s `uncertain` names the page. Before, the whole document fell back to the host
(`check: the layout falls back`). The page is not painted in Rust (docx2svg's marked box is
not what Word draws): its SVG says so. `pages` holding none of a range's blocks read no
page's facts and say so in a warning, as docx-agent does (before: `check: pages outside the
ranges`, answered by the host). `LaidPages` gives `placeholders()` and `blocks_laid_out`.

**New ids drawn where the change lands (lane D1, part a).** Writers that each make new
paragraphs or rows from one version (`word_insert_markdown`, new paragraphs, rows,
sections, notes) no longer conflict over the ids they draw: an edit's new ids are
stand-ins drawn again where its commit lands (`Change::Draw`, `ooxml_word_edit::Drawn`),
so each gets the ids the commit order gives, byte for byte as docx-agent in that order.
The store keeps keys created under stand-ins apart and resolves them at commit
(`DocModel::created`, `resolve`, `begin`); replies name the ids as drawn
(`ooxml_tools_word::resolve_drawn`). A stand-in written where no draw reaches is pinned
(its sequence read: a conflict, as before).

Lane E1b: the Rust `word_edit_table` runs `sync` (a table kept in step with a source's rows by
key, the host handing the rows over as for `set_cells` `from`); `PlaceRows` adds rows beside any
row, deletes rows and keeps or drops the table's record in the same step.

Lane E1: `CallDocuments(sources=...)`: the rows of the sources a call names, as the host
resolved them (JSON text: ooxml-edit's `Rows` per value as the call gives it). The Rust
`word_edit_table` writes `set_cells` from them: the block placed from `index`, rows grown
after the last with `grow`, the table's record of the source kept, the refusals of a block
that does not fit as docx-agent words them.

Lane E1c: `KeepingRecord` runs an `EditTable` or `SetCells` keeping the table's record of its source
true in the same step; `tracked_row_fates` says how a tracked deletion would treat each row.

Lane E1d: `word_edit_table` keeps values written by reference (`Hosting::keeps_written`); a
source the host refused may name the argument it refused (`field`, with its `code`), for a cell's
one value.

Lane E2: `keep_together` is the Rust session's in `word_format` and `word_format_table`. A span,
table or section `word_format` keeps on one page that the version before the change is drawn
taller than a page in -- where the document's last check laid that very version out -- is said
so ("cannot be kept on one page"); nothing is laid out for it. `word_format_table` takes the
document's page engine (its hosting declares the layout) and lays the version it made out for
the "taller than a page" warning; where no layout is handed, or laying out stops or is not
done, the keep is made and the warning says its pages are not known, as docx-agent says it.
`Session.block_pages(doc, blocks, options)`: the pages the head version draws each body block on,
numbered from 1 as the session's other page reads number them, laid out by the options' page
engine within the call's limit on laying out (`("pages", numbers, None)`, `("outside", ...)`,
`("unknown", None, why)`, or no blocks and why nothing was laid out). Inside a step group
`word_format_table` leaves a table kept together unmeasured, for the host to ask after its batch.

Lane G8: `ooxml_core.tool_hosting(kind)`: how a host hands each tool its calls, as JSON
(`{name: {"served", "blobs", "layout", "keeps_written"}}`), each Rust tool's
`ooxml_tools_word::Hosting`. The tools register themselves where they are defined
(`ooxml_tools_word::Registrar`, `register`); `Registry::standard` no longer lists them, and
`Call` and the handlers are in modules of their own (`call.rs`, `handlers.rs`). The
definitions (`tool_specs`) are unchanged, byte for byte.

Lane H1: step groups. `Session.open_group(doc)` gives a `StepGroup`. The commits made until
`StepGroup.close(context=...)` are one undo step of the context's caller. `mark()` and
`revert(mark)` take back what was committed after a mark (by default since the group
opened), as a new version that no redo brings back, with the tracking mode as it was then.
Plain redo is held while the group is open and given back when it commits nothing. Undo
and redo are refused while a group is open. This is built on `ooxml_store::Store`'s
`open_group`, `group_mark`, `revert_group` and `close_group`.

Lane H3: `ooxml_core.CallContext(max_result_chars=, max_list_items=)`, the host's limits on a
call's reply (24,000 characters and 50 items unless given; 0 is refused), carried in the
session's `CallContext` as `ooxml_tools::Limits`: reading tools are handed them with
`Version::with_limits`, editing tools with `Editing::with_limits`. `find_text`, `word_read`,
`word_design_facts`, `word_changes` (list, preview), `word_comments` (list) and `read_batch`
page by them where they paged by the defaults. `ooxml_tools_word::Version` is made with
`Version::new` and `with_*` setters (`non_exhaustive`).

Lane H7a: `Version.problems()` gives the version's validation problems as `(code, part, detail)`.
`Version.summary()` gives what `open_document` says of a Word document (JSON). Both read the
version in Rust. `Version.id_state(number, last, gone=, drawings_gone=, earlier=, said=)` gives
the version's id state from the ids the session holds, with the host's numbers. Its record is
docx-agent's `Document.id_state` record; the deflate bytes may differ, and either side opens the
other's state.

The session keeps each Word document's page engine itself (lane H7b). `ooxml_core.PageSetup(fonts,
*, locale, decimal, glyph_size, numbers, budget)` is what it lays documents out with (a
`WordFonts`, the engines' options as `WordPages` takes them, a `MemoryBudget`);
`Session(pages=...)` sets it for every document, `Session.set_pages(doc, pages)` for one (other
font folders or another locale), and `Session.pages(doc)` gives the document's engine as a
`WordPages`, made on first use. A call whose host gives no layout is laid out by that engine where
the session has one (the reflow after an edit is still measured only with the host's layout), and
`word_inspect`'s `layout: true` places the blocks from the session's own layout of the version
where the host gives no placer: each block's pages, tops, bottoms, lines, story and column, as
docx-agent read them from a Rust layout.

Lane H7c: `Session.open_state(data, state, *, name)` opens a Word document's bytes with the id state saved beside them. The ids are read against the parts as they are parsed, once. No retired id is given again, and the ids the state retired are the session's record (`retired`). It returns the document's id and the state's `version` and `last`. `Version.file_kind()` gives the package's Word kind (`docx`, `docm`, `dotx`, `dotm`). Two new exceptions: `StateRefused`, raised for a state that is not these bytes' (docx-agent's words, with the way out), and `NotWordPackage`, raised for a package without a Word main part. Both are `ValueError`s.

Lane H7d: `Version.block_kind(id)` says what kind of block an id names in a Word version:
`"paragraph"`, `"table"` or `"content control"` (a block-level one). A renamed id is followed.
It gives `None` when the id names none of the blocks. `Version.has_drawing(id)` says whether the
version has the drawing `d:N`.

`Version.number_texts(doc, request, pages=None)` and `Version.scale_values(doc, request,
pages=None)` (lane H7e): what a check of numbers and a scale read in a Word version -- the
body's and the cells' texts with their spans written by reference, a scale's targets' values
with the step each is styled as now -- within a check's range and on its pages, placed by a
`WordPages` engine where one is given (JSON in, JSON out; a refusal as `{"error": ...}`).

Lane L1: `set_properties` is a Rust tool (`tool_specs("docx")` lists it, its definition
docx-agent's byte for byte; `tool_hosting` serves it).

Lane LC1: `ooxml_core.new_document(page=(size, landscape), language=, separators=(decimal,
list), properties=(title, author, created))` makes a new blank document's package in Rust,
entry for entry and byte for byte the package docx-agent's `edit/blank.py` writes (Word
16.106's new blank document: its styles, settings, font table and theme, generated from
docx-agent's measured values by `crates/ooxml-tools-word/data/word_new.py`).

Lane LC1: `save_document` is a Rust tool (`tool_specs("docx")` lists it, its definition
docx-agent's byte for byte). It writes the version as a .docx or .dotx (a .docm or .dotm kept
when the document is one and the name says so) -- refused when it holds macros the kind cannot
carry, the main part retyped, `app.xml`'s statistics refreshed when the main part changed
since the document was opened -- cleaned when asked (orphaned parts, rsids, web divisions, an
external template link), or as Markdown. `Session.call` returns the files a call gives the
application in its second slot (bytes), each one's `name` and `format` in the application's
JSON (`files`); `CallContext(writing=CallWriting(layout_counts=(pages, lines)))` hands a call the
host's layout statistics.

- **The Word live view on the session (lane LV2).** `Session.view(doc, since=None, *, layout,
  context=None)` gives the head version's pages (each `(number, blocks, width, height)`: the
  ids of the body's top-level blocks it draws, in document order, its size in points), the
  pages whose drawing changed since an earlier view's token (every page without one; those
  the earlier version did not have too), and a token, `<session nonce>-<doc>-<state
  number>` (the nonce hashed with the session's own random keys: two sessions made at the
  same moment tell their tokens apart); `stale` with a `note` where `since` names no version
  kept (another session's, older than the last four, or one whose layout the memory budget
  had no room for). `Session.page_svg(doc, page, token, *, layout, text="text",
  context=None)` draws one page of the version a token names as SVG, its paragraph groups
  tagged with that version's ids (`data-docx-agent-id`, a header's, footer's or note's
  paragraph's from its part), even after the document moved on: a version the engine no
  longer paints is laid out again on a spare engine once, that layout kept with it for its
  other pages, never becoming the engine's last.
  Both lay out with `layout`'s page engine (`CallLayout(pages=)`) within the context's
  limit on laying out, with the interpreter lock released; a version the engine does not
  lay out yet, and `text="outlines"`, raise `ooxml_core.ViewRefused` (as `render` refuses);
  an unknown token `ooxml_core.UnknownToken`. In Rust: `ooxml_session::Session::view` and
  `page_svg` (`live_view`, the kept versions counted in the session's memory budget by
  their layouts' weight: a layout that does not fit lets the least recently used go, and
  where it still does not fit is not kept, its pages laid out on demand), `ooxml_tools_word::laid_to_draw` (render's laying out within the
  call's limit, shared), `ooxml_word_pages::LaidVersion::top_blocks`.

- **A refusal of a removed id in docx-agent's words (lane P2e1).** A call refused `not_found`
  that names an id a version removed says which change removed it, from the document's
  retired-id record (a block one block replaced: "replaced with <id>", "or use <id>");
  `Session.number_version(doc, version, number)` takes the host's number
  of a version.
- **A call's date from the host (lane P2e1).** `CallContext(writing=CallWriting(date=...))`: the moment the call's
  writes are dated by, UTC to the second; without one, the session's clock, now to the second
  too (was: to the minute).
- **A call's typography from the host (lane P2e7).** `CallWriting(typography=False)`: the text
  the call writes is written as given, none of the spacing its language wants (docx-agent's
  `docx_format(typography=False)`); by default it is spaced, and the reply says how many spaces
  it wrote as no-break spaces. A served `insert_markdown` names a `table_cell` style whose
  indents do not fit its cells (round 21, T4).
- **`ooxml_core.CallWriting` (lane P2e8).** How a call writes, its date, typography and the host's
  layout statistics a save writes (`layout_counts`), grouped in one `CallContext` setting
  beside main's reply limits.
- **Other documents' tables in a refusal (lane P2e8).** `CallDocuments(tables=callable)`: the
  tables of the open documents the host holds itself (`[(name, doc, kind)]`, a workbook's
  `t:stock`), asked only where `word_edit_table` refuses a table not in its document, which
  it then names as one of them with the `sync` call that keeps a table in step with its rows.

**The pages a check of the layout alone laid out are kept (lane P5r).** The session keeps,
beside what its last check with `reflow` saw (`since_last_check`, as before), what its last
check that laid the document out saw, with `reflow` or not (`LastCheck::laid`; a check of
`layout` or of ranges sets only that one). `Session.last_laid(doc)` reads it: `(version,
summary)` or `None`.

Lane P5m: `Session.edit` measures the reflow a changing call's checks report, after the call's
edits, where the options' page engine laid out the version its first edit was applied to (or the
document's last check saw it): docx-agent's `reflow_json` form, `"stale: call check"` past 20
pages, or a `timeout: …` where laying the new version out passed the call's `layout_timeout`. It
is the fifth item of what the call made (JSON text, `None` where none was measured).
Lane P5o: the measure never waits for the page engine and is never dropped for it: where another
call holds the engine, the version before and the version after are laid out on a spare engine of
its kind (`WordPages`' seed: the same fonts, options and budgets, nothing laid out) and compared
there; what the engine laid out last is read from that seed without its lock.

**A call's locale (lane P5q).** `CallWriting(locale=...)` (a `CallContext`'s `writing`) and `Session(locale=...)` take
ooxml-common's `Locale` (or a BCP 47 tag, read as `Locale(language=tag)`): a table of
contents' `\t` styles are split on its list separator and found in its language, in
docx-agent's order -- the call's locale, then the session's where the host set one, then
the document's own language (`w:themeFontLang`, then the default run language).
`Session()` without a locale is en-US as before and sets none for its calls. One locale type
across the crates: `ooxml_numfmt::Locale`, from which a context's tag
(`ooxml_base::Locale`) is derived.

The Rust page engine lays out and paints a text box holding an inline drawing that is not
a picture (a chart, a shape, SmartArt), as docx2svg does: the drawing is painted inside the
text box's drawing, after the box's pictures and before its text, and what its painter says
is said with the box's warnings. Such a document fell back to the Python layout before
(`support::TEXT_BOX`). A text box holding a drawing with text of its own, or a floating
drawing text wraps around, still falls back.

Lane RD1: `ooxml_core.CallLayout(pages, *, raster=None, image_budgets=None, placer=None)` is
what a call reads of the document's layout. It goes to `CallOptions(layout=...)` in place of
the `placer=` and `layout=` keywords. `render` is a Rust tool (`tool_specs("docx")` lists it,
and its definition is docx-agent's byte for byte). It draws pages and sheets of pages from
the host's `WordPages`, with a document raster made from `raster` (the system's fonts and the
font folders) for the faces the pages draw. Images are kept per document within the session's
memory budget. `image_budgets` are the host's session and round budgets of
images as they stand (`[("session", limit, used), ("round", limit, used)]`); `render` refuses
images past them, worded as docx-agent words it. `tool_hosting("docx")` says `render` is
served with the host's page engine: a reading tool now declares its hosting too.

Lane U1: the store numbers a document's states as the tool layer numbers them
(`ooxml_store::Version::number`): the state opened 0, a step one more than the highest number
given, a plain undo or redo the number of the state it brings back; given in publish order in the
store's commit section. `Store::numbered(n)` finds the head-most kept state with a number. The
session's `Opened::number` reads it.
A step group is one step and one number (lane U2): its commits carry one more than the highest
number given when it opened, given for good only when it closes having made a step; a revert of
all its commits brings back the number it opened on.
Lane U3: `Version.state` (the state number; `number` stays the session's count of versions);
`Session.numbered(doc, n)`, `Session.highest(doc)`, `Session.numbers(doc)` (the highest number,
the steps undo can reach and redo can bring back, each `(before, after, seq, caller)`) and
`Session.continue_numbers(doc, state, highest)` for a document opened again. `Session.edit`'s
made tuple ends with the state number the call's step went from. A changing call's
`result.version` and `Session.undo`/`redo`'s version are state numbers (`Store::listed`,
`Store::highest`, `Store::continue_numbers`; `StepInfo::number`/`from_number`).

Lane U4: `undo` is a tool of the session's own (beside `read_batch`): the session's undo or redo
of a document's latest steps, or with a named caller that caller's own, in today's words -- the
later step and who made it when a caller's latest change is not the latest (`entangled`), and a
caller's own redo refused as `entangled` while another caller's undo is the next to redo. The
session keeps who made each step (tool and caller, by state number) as a call, a bridged step or
a step group's close is numbered; `CallContext(context=...)` gives the caller's context in the
order the host gave it (the replies name it so), `StepGroup.close(tool=...)` the batch's tool.
A caller's own undo or redo checks and moves the history in one step of the store's
(`Store::undo_newest`, `Store::redo_next`), so no commit lands between them.
Lane U5: "nothing (of yours) to undo/redo" is refused with its way out (tool rule 2), a deliberate
change from docx-agent's reply: `valid_options` lists the document's steps, newest first, each with
who made it (`version`, `tool`, `context`; `yours`, `undone`), then the oldest state kept
(`{"version": n, "oldest": true}`), at most 10 on each side of the head (`details.left_out` counts
the rest); `try_call` is the undo or redo the other way where that one would work. The way-out-less
`ToolError::nothing_to_offer` is gone.

### Changed

Lane CUT1: a form a Word tool does not support yet is one refusal, said one way
(`ooxml_tools::ToolError::not_supported`): code `refused`, "<form> is not supported yet", the
form's stable id in `details.not_supported` and a way out (a call of a supported form). The
reply's application-only `unported` reasons are gone (`Done::unported`,
`ToolResult::unported`, `Session.call`/`edit`'s `app["unported"]`): no call is handed back to
the host any more. `ToolResult::not_supported_form` names a refusal's form.

- **`ooxml_core.CallOptions` (lane P2d3).** `Session.call(name, arguments, options)` and
  `Session.edit(name, arguments, options)` take what one call runs with as one
  `CallOptions(context=, limit=, documents=, placer=, layout=, blobs=, written=)` in place of
  their growing keyword arguments (the `too_many_arguments` allowances gone); `edit`
  refuses options with a `limit`. What a call needs about the other open documents it names
  is one `CallDocuments(at=, names=)` (the versions it reads, the host's names for them; lane
  P2c17's `names=` keyword moved here). docx-agent's callers moved to it.

Lane P5e: a served `check`'s `reflow` keeps the version it saw, not its page summary. A
first check paints no page for a summary (it has nothing to compare with); the next check
compares the two versions page by page in the document's page engine
(`PageEngine::compare`): a page both versions lay out the same, in the same page context,
is the same page and is not painted, every other page is digested in both, and each page's
digests are kept across versions (bounded per document, dropped with the engine's
generation). A page's context is its own (its number, its section's and the document's
page counts, its section's properties, its header's `STYLEREF` texts, its line numbers):
one page more no longer makes every page digested again. A version a later check may still
compare with is digested whole before a change of styles, numbering, settings, theme or
fonts makes it unpaintable. `Session.last_check()`'s `LayoutSummary` is that version,
summarised when Python reads its pages or compares it. Answers are unchanged.

Lanes TB and RD2: a call's reply limits are one `ooxml_core.Limits(result_chars=, list_items=,
images_per_call=, image_edge=)` (the session's `Limits`; 24,000 characters, 50 items, 4 images
of at most 2,576 pixels unless given, 0 refused; `render` draws within the last two), passed as
`CallContext(limits=...)` in place of `CallContext(max_result_chars=, max_list_items=)`.

**A panic is the session's own reply (lane Z1).** `ooxml_session::Session::call` and
`Session::edit` (and each of a batch's ops, and `undo` and `read_batch`) catch a panic in a
tool themselves, so every host gets it the same way -- the oracles' binaries as well as this
module: an `internal` failure, "the call failed inside the library; nothing changed" (or that
what it changed before it failed stays, as its step), the same call as its `try_call` (retry,
else report), and `details.trace` = `panic:<tool>:<n>: <what it said>`. The panic's message
is the application part's `panic` (`Session.call`'s and `Session.edit`'s app JSON; `null` for
every other call), and the calls that panicked are counted by tool: `SessionStats::panics`,
`Session.panics()` and `Session.stats()`'s `panics`. The module no longer catches panics
itself.

### Fixed

Lane CUT1: `check` of a document given a deck's arguments answers as docx-agent did instead of
refusing them as not supported yet: `slides` read as the document's pages (warned "slides read as
pages: a document has pages", or ignored beside `pages`; a slide id refused naming `pages`), and
`boxes`, `spacing`, `contrast` and a deck's facts in `include` refused as `invalid_arguments`
naming what a document takes.

Lane D3: setting a long text to a wholly different one no longer spins for minutes. The text
diff behind set_text, tracked replacements and paragraph pairing finds each longest match with
a suffix automaton (the same opcodes as Python's `difflib`, autojunk off), and a diff that
would examine more than four million elements keeps only the common start and end, with one
change between.

Lane LT1: `LaidPages.page` gives each drawing its text boxes' `lines` (rows as the page's
`lines`, in page coordinates; none with `lines=False`), from the page's paint
(`PageView.text_box_lines` in ooxml-word-pages).

A document owner logs each pass before readers see the snapshot it made: a reader woken by a
new snapshot, or one reading the latest at once, finds that pass in the owner's statistics
(`stats`). Before, the pass was logged after the snapshot was published, and a reader could
read the log one pass behind (the flaky test `owner::commits_in_version_order_and_coalesced`).

- `Session.bridge(..., ids=HostIds(drawn={seed: index}, aliases={old: new}))`: what the bridged tool's id
  ledger holds beside the parts. An id it drew and did not write is not drawn again (the session's
  next edit draws the id docx-agent's own next draw gives), and a block it stamped is found by its
  old id in the session's reads and edits (lane P2e6).

Lane P2e3: where the Rust core reads a character as Python does, it reads Python's own
predicate (`ooxml_base::pystr`, tables generated from CPython 3.12 by
`tools/pystr_tables.py`): automatic hyphenation's letters (`str.isalpha`, not Unicode's
Alphabetic: combining vowel signs and letter numbers are no letters) and the digits beside a
word (`str.isdigit`); a number format's `[ColorN]` (`isdigit`: a vulgar fraction is no
colour number); the bookmark-name check (`re`'s `\w` and `\d`); and which paragraphs' records
the Rust export makes (a paragraph with a non-ASCII digit stays Python's, one with another
numeric character no longer does).

Lane P4f8/P4f9: `copy_from` reads what its destination's paragraphs use (`Key::StyleUse`: each
paragraph's style, list and whether it is blank) for the body style `unmapped: body` maps to
and the list `lists: continue` joins. A concurrent `set_text` that gave a blank paragraph text,
or a list edit that took the items before the place out of their list, wrote block keys only,
so a copy prepared before it could commit a body style or list a serial run would not give; it
is now prepared again.
The style uses are a derived key (`DocModel::derived`, new in the store): a copy that read them
is prepared again (or a step that read them keeps an earlier one from undoing), but two edits that
both alter them (two insertions from one version, two paragraphs given text) commit without a
conflict and undo past each other.

Lane P5l: an edit that lays the document out (a field update, a page cross-reference, a table's
keep_together pages, word_template's reflow) keeps the call's `layout_timeout`: past it, the call is a `timeout` that
changes nothing ("laying the document out did not finish within N s"), as docx-agent says it.

A page engine given each version as its package (`PageEngine::lay_out`, a session's
path) now finds the parts that version changed from the one given before, by identity,
else by bytes (`ooxml_opc::Package::changed_parts`). Before, it kept the list from the last version given
as bytes or touched parts: after a session's edit of a part beside the document part (a
diagram's, a chart's, the relationships), the pages the edit did not reach were said again
with the warnings of the version before, and a version laid out whole for its styles did
not name the styles part as its cause.

`check`'s `reflow.coverage.approximations` from a Rust layout now lists each entry as
docx-agent does: a glyph a face lacks with its text as the `reason` and an empty `message`
(docx2svg's `coverage_of` records it so), any other by the part of its code after the colon
(the whole code where it has none). Before, a glyph's entry said `reason: "glyph"` and put its
text in `message`.

`check`'s keep trials measure the blank at a page's foot as docx-agent does: up to the
page's footnotes (their separator's line) and below the lines its body's text boxes draw,
which the layout's facts leave out. The Rust check said a page with footnotes was blank
down to its text area's bottom.

A `PAGE`, `NUMPAGES` or `SECTIONPAGES` field (and a `PAGEREF` to a bookmark) in a paragraph of
a body text box gets its result from the page the box draws that paragraph on, as docx-agent
and Word do; the Rust update left it empty and warned that the layout cannot say, the body's
lines not drawing the box's paragraphs.

Lane PG1: a version laid out before a style edit (its styles, numbering, settings or theme)
is painted and measured in its own styles, by the page engine itself: its pages' SVG, lines,
headers, footers, notes and text boxes were drawn with the edit's styles (a pinned render
of an older version, a reflow measured from the version before a style edit). A comparison
across a style edit reports its change without the version before being digested first,
and a trial from a version before one is not laid out (nothing of it read in the current
version).

Lane RD3: `render` refuses in docx-agent's order. A sheet of named pages too tall even at the
narrowest tile, at the shortest page the sections declare (`w:pgSz`), is refused as `limit`
before whether the document has those pages (`not_found`), and before anything is laid out;
so are the image limits, and a `range` that does not resolve. The version is laid out only
when a call needs its pages.

Lane U2: a call is one commit, so one undo step and one state number. `word_drawings
insert_picture` (its own paragraph, the alignment, the picture, the float) and the calls that keep
values written by reference (`word_set_text`, `word_insert_text`, `word_replace_text`,
`word_insert_markdown`) now run their commands in one transaction. Before this they committed
several times, and a part that refused late left the earlier parts in the document. Debug builds
check that a call commits at most once.
`word_edit_table`'s rows written (`set_cells`, `insert_row`, `copy_row`): the text written into
an empty cell given its column's formatting now runs in the transaction of the call's command, so
the call is one commit, one undo step and one state number; the rows are kept in the session's
record only once the call is committed, by the ids it drew.

### Removed

P4e (lane CUT-B, part 2): the bridge's bindings are gone with the Python view they served --
`Session.update`, `commit`, `bridge`, `bridge_calls`, `seed_retired`, `rows_written`,
`note_rows_written` and `HostIds`. A host changes a Word document through the session's tools
(`Session.edit`). New: `Session.new_from_template` (a new document's bytes from a template's),
`StepGroup.reflow` (a step group's reflow, measured once before it closes; its ops measure none
of their own) and numeric chart categories.

Lane CUT2: the module is the Rust session's API alone. The prototype's functions and classes
are gone with the crates behind them (`crates/core`, `crates/word`): `Snap`, `Owner`,
`SnapshotE`, `Parser`, `open_document`, `commit`, `call`, `close_document`, `check`,
`field_pages`, `documents`, `spin`, `spin_held`, `noop`, `opcodes`, the tree and body digests
(`tree_digests`, `unit_starts`, `index_walk`, `index_walks`, `body_others`, `BodySpans`,
`body_blocks`, `common_ends`, `common_prefix_of`, `common_suffix_of`, `Starts`, `write_plan`,
`write_assemble`). `Session.number_version` is gone too: the session numbers each step it
ends (a call, a step group, an undo or redo, a revert) in its record of retired ids itself.

## 0.9.0 -- released in v2026.11.17.1

- **`ooxml_core.Session`**: the architecture's Rust session (lane P0d), beside the
  prototype's functions in the same module. `open(data, kind=, name=)` gives a document id
  (`d1`); `call(name, arguments_json, context=, limit=)` runs a tool on the document's head
  snapshot and returns `(reply_json, images)` -- refusals are replies, with their way out;
  `update(doc, {part: bytes or None}, context=)` commits a version's touched parts as one
  step, `(version, changed, attempts)`; `save`, `close`, `version`, `documents`,
  `tool_specs(kind)`, `stats`, `store_stats`, `shutdown`. Every method releases the
  interpreter lock for its Rust work; any number of threads may share a session, on a GIL
  or a free-threaded build. The one tool so far is `describe` over package parts (its
  name, compatibility mode, core properties, comments, notes and content controls).
- **`ooxml_core.CallContext(caller=, cancel=, deadline=)`** and **`ooxml_core.CancelToken`**:
  who calls, and how a call is stopped: at its next safe point, with `timeout`, changing
  nothing.
- **`ooxml_core.tool_specs(kind)`**: the tools' definitions as JSON, for the Python
  adapters.

## 0.8.1 -- unreleased

- The Word parse says a table cell's conditional formats as docx2svg 0.13.0 does (round 58,
  measured in Word): row band before column band, the bands as positions (`hBand:<n>`,
  `vBand:<n>`) named against the style's band sizes by the resolver, every leading header
  row (`w:tblHeader`) the header row, no `wholeTable`.

## 0.8.0 -- unreleased

- **`ooxml_core.BodySpans`**: a Word body's top-level blocks (`w:p`, `w:tbl`, `w:sdt`,
  `w:customXml`) found in its part's bytes by their tags (`scan`), and the next version's
  found from them (`advance`: the bytes alike at the start and the end, the blocks kept on
  either side, only the stretch between read again) -- docx-agent's `_scan`, `_blocks`,
  `_rescan` and `_kept_counts`, step for step. A step is kept by the version it starts
  from (weakly: a version's reading keeps no later version alive), so every pass of the
  next version takes the same one. Each block's paragraph,
  table and row counts (`counts`, `count_sum`, `stretch_counts`), and whether two
  versions' bytes outside the blocks are the same (`same_gaps`). The work is done with the
  interpreter lock let go; no Python object is made per block.
- **`common_ends`, `common_prefix_of`, `common_suffix_of`**: how many bytes two byte
  strings share at the start and the end, the lock let go.
- **`write_plan`, `write_assemble`, `Starts`**: a part written from its last bytes -- the
  body's children whose digests are not among the last write's named, and the new bytes
  and the children's places put together from the last bytes and the children written
  again (filled with the lock let go).
- **`index_walks(root)`**: `index_walk`'s digest and each top-level block's own walk
  digest and place among the body's children, and whether anything outside the blocks has
  a paragraph, row or table. **`body_others(body)`**: the places of a body's children that
  are not blocks.
- The tree walks (`tree_digests`, `index_walk`) read a namespace's prefix and URI once per
  namespace and walk, not once per element.
- The Word parser's change set (`Parser.splice`) counts list labels from the change on
  (the counters before each unit kept, the count stopping where they are as they were),
  keeps its units' keys and `REF` targets counted per change, and takes a unit kept within
  the change whole where the fields open before it are those it was read with. With
  `DOCX_AGENT_FULL_VALIDATE=1` each is compared with the whole reading. Its statistics give
  each step's time (`phases`).

## 0.7.0 -- unreleased

- **`ooxml_core.tree_digests(root, body)`**: digests of an lxml tree read from libxml2's
  nodes (lxml's public `struct LxmlElement`, libxml2's `xmlNode`), of everything libxml2's
  serializer writes: one per child of `body` as lxml counts children (the child, its subtree
  and its tail), one for the rest of the part; 128 bits each (two foldhash hashes seeded at
  random per process), the children read side by side on two threads of the core's own
  (made again in a forked process), the interpreter lock let go.
  `None` where a node is of a kind it does not read. docx-agent 0.1.120 writes again only
  the blocks whose digests changed.
- **`ooxml_core.unit_starts(data, start, end)`**: where each child of a body begins in the
  bytes libxml2 wrote (its tail runs to the next).
- **`ooxml_core.index_walk(root)`**: a digest of what docx-agent's index of a story reads --
  every paragraph, row and table not under `mc:Fallback`, by node, kind, `w14:paraId` and
  a row's table -- for telling the index unchanged without a walk in Python.
- **`Parser.faces_first(names)`**: of `names`, the faces the units' text is measured in, in
  the order the units first name them -- what a check says of the substituted faces, kept
  per state by docx-agent 0.1.120 without making the exporter's tables whole; and
  **`Parser.glyph_reads(pairs)`**: per `(face, character)`, whether the body holds the
  character and the face draws it (the exporter's `chars` and `drawn`).

## 0.6.0 -- unreleased

- **`ooxml_core.Parser`: a Word document's body read in Rust** (`ooxml_word::parse`, the
  XML reader in `ooxml_core::xml`). `Parser.open(document_xml, resolver)` reads the body --
  paragraphs, tables, runs, the complex fields threaded through the body, bookmarks, `REF`
  fields replaced by their bookmarks' text, list labels counted -- and makes the owner's
  first input as docx-agent's mirror exports it, byte for byte; `splice(lo, hi, elements,
  version, more, resolver)` makes each change set from the elements an edit changed (the
  fields threaded through them again, `REF` fields computed again where a bookmark they
  show changed, the list labels counted again, the neighbours made again), as the mirror's
  `splice` does. What a block's formatting resolves to (the style cascade, a run's
  character formats, geometry, borders, a table's grid) and what the parser does not read
  itself are asked of `resolver(kind, argument)` once per distinct input. A cell
  paragraph's autofit extent is measured with the core's own kernel. Anything the parser
  does not read refuses the document whole (`None`, and why).

## 0.5.0 -- unreleased

- **`ooxml_core.opcodes(a, b, width)`**: Python's
  `difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()` over two sequences
  of `width`-byte keys given joined, ported step for step (`ooxml_core::seqmatch`: the same
  longest matches in the same order, joined the same way) -- the same opcodes, in
  milliseconds for 30,000 keys where difflib takes a tenth of a second or more; the
  interpreter lock let go. docx-agent 0.1.118 compares a version's blocks with the
  version before here (the touched heading sections of a call's result). Tested against
  difflib on random sequences with many repeated keys.

## 0.4.0 -- unreleased

- **`ooxml_core.field_pages(doc, version, keys, info=False)`**: what a fields update reads
  of one laid-out state of a document opened with `open_document`, at exactly that version
  (a commit's sequence number; the interpreter lock let go throughout): the first page
  (1-based, blank pages counted) each paragraph or table key is drawn on, `null` for one
  not drawn, the page count, and with `info` every page's `[number, section, story kind
  (0 default, 1 first, 2 even), blank]` (`ooxml_word::fieldpages`). `None` where that
  version's snapshot is no longer kept. docx-agent 0.1.117's `word_fields` update reads
  its pages here.

## 0.3.0 -- unreleased

- **A snapshot no longer the latest lets go of what a check made of it.** The owner tells
  the format when it publishes a newer snapshot (`Format::retire`); a Word snapshot then
  drops its blocks' and paragraphs' key maps (made again if a check of that version comes),
  so the 64 kept snapshots no longer each hold their own (several MB each at ~3,000 pages).

## 0.2.0 -- unreleased

- **`ooxml_core.check(doc, version, request, seen=None)`**: docx-agent's check of some
  ranges, answered on the snapshot of exactly that version of a document opened with
  `open_document` (the interpreter lock let go throughout): the ranges' pages, extent,
  breaks and keeps, `since_last_check` against the snapshot `seen`, the layout facts
  (`ooxml_word::facts`: docx-agent's `layout_facts` rules, ported one for one, reading the
  range's pages and the records docx-agent made of each block), the fields facts, and the
  pages of some blocks. Returns the answer (JSON) and the snapshot, or `(None, None)` where
  that version's snapshot is no longer kept. What it does not port answers
  `{"fallback": why}` and docx-agent checks its own way.
- **Each version is laid out and published on its own** (a Word document's owner): a
  check reads exactly the version it asks for; the latest 64 snapshots are kept.
- The export and change sets carry each block's record (`rec`), what a paragraph, a run and
  a table draw (`draw`, for `since_last_check`) and the document's constants; a change set
  may carry new constants and sections.
- `open_document` reports a document it cannot read or lay out as an error rather than
  stopping the process.
- JSON keeps the order docx-agent writes its results in (serde_json's `preserve_order`).

## 0.1.0

- The first version: Word's layout (measure, paginate, the page-number fields) behind a
  document's owner, as moved in from the performance lanes' prototype.
