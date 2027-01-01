# Changelog

pptx-agent has not been released to PyPI. Each version that reaches `main` is tagged
`v<version>`, from 0.1.0, the first tagged. The public repository starts from a single
snapshot commit; the development history before it is summarised here.
[`ROADMAP.md`](ROADMAP.md) has the detail.

## 0.2.26 -- v2027.01.01.1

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

## 0.2.25 -- v2027.01.01

### Added

- **`check` tells what departs from the template** (`include: ["template"]`): tables in another style than the deck's default, cells with a
  fill or borders of their own, and shapes that have none of the deck's looks, grouped, with the slides. A deck without looks gets its
  commonest formats in the words `ppt_set_theme` takes.

- **`ppt_set_theme` takes `default_shape`**: the name of the look new shapes get (`none` removes it). `ppt_add_shape` and `ppt_tiles` give it to a shape that
  names no `look`, and a shape a person draws in PowerPoint has it too, but for its corner. `describe` says which it is in `theme.default_shape`.

- A drawing (`ppt_add_svg`) places tables, charts, pictures and other shapes the slide has already: `<use href="$gaps"/>` in a `g` with
  `display:flex` or `grid`, also for a table added earlier in the same batch. The shape itself is moved and sized; a table is as tall as its
  text at its new width, and what stands below it moves down. Outside such a `g` the `use` takes `x`, `y` and `width`.
- `ppt_add_table` works without a `box`: the table is put in the slide's content area, the empty placeholders there are deleted, and the
  reply says where it is.
- `overflow` names the `largest` part of a group that is too small, and of a table its tallest row.

- **A look gives an icon its colour, size and tile.** With the look `fill accent2; corner 4; icon bg1 20 tile 30` an SVG that `ppt_add_picture`
  adds with `look` is 20 points in `bg1` on a tile of 30 points, also in a table's cell; a photo has the look's line, corner and shadow. An SVG
  `<image>` in a group with a look in `ppt_add_svg` takes the icon's colour and size. A look changed later changes them all, images too.

- **A fill on which a look's text reads poorly is told**: `ppt_add_shape`, `ppt_set_shape` and `ppt_add_svg` warn, in one line for all shapes
  of the call, where the fill or gradient the call gives leaves the text in its look's colour below the application's `min_contrast`, else
  4.5:1 (large text 3:1). The look's color stays. Not where the call's `contrast` check names the shape already.

- **`ppt_set_shape` takes `look`**: one of the deck's named looks for shapes that are there, drawn by a person or older than the look. They get
  its fill, line, corner, shadow and text, and follow it from then on; what the call states goes over it, one bold word or coloured number
  stays, and `none` ends the following. `check` with `template` names it in `fix`, also for a corner.
- `ppt_set_shape` shows `flip` (`horizontal`, `vertical`, `both`, `none`) in the place of `flip_h` and `flip_v`, which it still takes.

- **A changed look changes the shapes that have it.** `ppt_set_theme` with a look's name again reaches every shape made with it, on slides, layouts
  and masters, piece by piece; what a call or a person made a shape's own stays, and the reply names such shapes. `"look": "remove"` drops a look
  and leaves its shapes as they are.

- **A shape from another deck takes this deck's look of the same name.** A `card` on a slide that `ppt_manage_slides import` brings in, or that follows
  a sample of another deck (`ppt_follow_sample`), is put in this deck's `card`, piece by piece; what is its own stays. Where this deck has no look of
  that name, or the slide keeps its own master, the formatting stays as it was. The reply counts them in `looks`.
- A shape with a look keeps its corner in points when `ppt_set_shape` or `ppt_arrange` resizes it or its group.

- **A drawing and tiles take the deck's named looks.** In `ppt_add_svg` `look="card"` on a shape, a text or a `g` gives it that look under what the
  element says itself: a `g` with `display:flex` becomes a card in it, and its texts have the look's size, weight and colour, which their heights
  count. `ppt_tiles` has `look` for its new shapes. A look changed later with `ppt_set_theme` changes them all.

- **`ppt_set_theme` keeps named looks for shapes** (`looks`): `{"card": "fill bg1; line #DDE5DF 0.75; corner 6; text tx1 14"}`. The same
  name again changes what it says and keeps the rest. They are in the file, and `describe` lists them in `theme.looks`.

- **`ppt_add_shape` gives a new shape one of the deck's looks** (`"look": "card"`): its fill, line, shadow, corner in points and text.
  What the call states goes over it, and text put in the shape later has the look's too. The shape remembers which look it has.

- **`ppt_set_theme` makes a table style of the deck's own** (`table_style`): fill, text colour, bold, italic and borders for the whole
  table, its header, total, first and last column and its bands. The same name again changes it, and every table in it follows.
  `default: true` gives it to new tables, those a person adds in PowerPoint too. PowerPoint's own styles can be the default, but are not changed.

### Changed

- **A new shape follows the template's own look for new shapes.** Where the deck's theme defines how a new shape, text box or line looks
  (PowerPoint's "Set as Default Shape", "Text Box" or "Line"), `ppt_add_shape`, `ppt_add_connector`, `ppt_tiles` without `like` and the text
  boxes of `ppt_draft_slides` start from it: fill, outline, effects, insets, anchor and text format, as PowerPoint for Windows does. What a
  call states goes over it, piece by piece, and the box keeps the size the call gives. Before, only the text's size and font were followed.
  Decks whose theme defines nothing get the shapes they got, but for the next.
- **New lines and connectors are thinner in a deck whose theme defines no look for them**: the theme's first line and no effect, as in
  PowerPoint for Windows, where they had its second line and first effect. For a heavier line, give its width in the call
  (`line: {"width": 1.5}`). An arc, brace or bracket with a fill keeps the line's look.
- `ppt_add_connector` and `ppt_add_shape` warn when the template's default line is one that is not drawn and the call gives no colour.

- **`describe` says what the deck's own table styles look like**: `theme.table_styles.own` holds `{"style", "look"}` in place of names,
  such as `header: fill accent2; text bg1 bold`, the default first, at most 8, and `more` for how many are left out.

### Fixed

- Text on a slide in PT Serif, PT Sans, PT Sans Narrow, PT Sans Caption, PT Serif Caption, Papyrus, Cordia New and CordiaUPC is measured with
  the widths of its own bold, italic or regular, as Windows has them, where neither your fonts nor the deck bring the typeface.
  Some had another style's widths: Papyrus was a third too narrow, bold PT Serif 7 % too narrow, its italic 4 % too wide. Lines in
  these typefaces may break elsewhere.

- **Text laid out in one cut of a font is no longer drawn in another.** With fonts of your own (`font_dirs`, `OOXML_FONT_DIRS`) that hold a
  family's regular and its Display, Text or Small cut, a slide's picture used whichever file came first for both: text in the wrong cut, too
  narrow or too wide, with odd gaps inside words. Line breaks and `check` were already right. Each cut is now drawn as itself, also where the
  deck writes the name in other capitals.
- A Display cut of your own no longer takes the place of the regular of the same family in the `ooxml-fonts` package.
- Letters stand closer to where they are laid out in a font of your own, or one a deck embeds, whose newer and older kerning tables differ or
  are both there.

- Symbols a slide's font lacks take the width PowerPoint for Windows gives them where it draws them in Cambria Math or MS Gothic: ①-⑳ and
  ❶-❿ (were a quarter to a third too narrow), ⇔ ⟶ ℃ ℉ ↻ ◆ ◇ ▸ △ and their like, and the box lines │ ┌ ┼ ━ (were half as wide). Pictures
  draw the commonest of them as large as PowerPoint does. Lines with them may break elsewhere.
- A narrow no-break space (U+202F, in French before ; : ! ? and between thousands) is 0.2 em wide on a slide in every font, as in
  PowerPoint for Windows. In Open Sans it took more than half an em, so lines broke too early.

- A part of a drawing (`ppt_add_svg`) whose transform flattens it, such as `scale(0 2)`, is left out and said, with what is in it. It was
  made with an outline 0 wide.

- A table on a slide imported from another deck (`ppt_manage_slides import`), or one that follows a
  sample of another deck (`ppt_follow_sample`), takes the deck's default table style. It kept the id
  of a style the deck does not have, and was drawn without one. A style both decks have stays, and
  so does a built-in style that is not the source's default; where the source's master comes along,
  the style's definition does too. The reply tells `table_styles` and `own_format_cells`.

- Bold and italic text on a slide stands as high on its line as PowerPoint for Windows stands it, in the 37 typefaces whose bold
  or italic has heights of its own (NanumGothic, Cordia New, Century Gothic, Goudy Old Style), also where a line mixes them; a
  supplied or embedded typeface goes by each of its files. The upright's heights counted for all: bold NanumGothic of 40 pt stood
  3.2 pt off. No text gets higher or lower as a whole.
- Helvetica Neue on a slide is measured and drawn in Arial, as PowerPoint for Windows draws it, where neither your font folders
  nor the deck have it. It was Calibri, which is narrower: lines may break elsewhere.

- A reference to a value (`{{d:x/#1/y}}`) works in the text of a drawing (`ppt_add_svg`), in the title, body and notes of
  `ppt_add_slide`, and in alternative texts, table headers, comments, footers and a copied slide's notes. In a drawing the
  value is put in before the text is measured and stays linked to its text box; characters such as `&` and `<` in it are
  text. A reference in an attribute or a style that is read is refused, with what to do instead.
- `checks` and `check` list a reference that is still text on a slide, in a table or in the notes: `unresolved_references`,
  each with its place and its code.
- A reference in the Markdown of `ppt_draft_slides` is filled in: titles, lists, tables, notes and a picture's alternative
  text. The value is text whatever it holds, a new line in it a line break, and each shape and table cell keeps its
  source. Codes that name no value are refused in one reply, with nothing made; so is a code in the address of a link or
  a picture.
- `edit_chart` (`text`, `labels`, a rename's `text`), `edit_smartart` (`text`) and `set_properties` (`title`) take
  references.

- A table in a style of the deck's own that has no look for the header row (or first column) is drawn as PowerPoint draws it: its bands
  start at the first row (or column), and the total row or last column takes part where the style has no look for it.

- **A table without a table style is drawn as PowerPoint draws it**: a thin black grid, no fill, no bold header. It was drawn in the deck's
  default style, and one with a style nobody has without any lines, so a picture and `check` showed another table than people see. Common in
  decks made by other programs. New tables still get the deck's default style. `ppt_set_theme` no longer counts such tables among those that
  follow the default.
- **"No Style" and "Light Style" tables are readable on a dark master, as in PowerPoint**: their text, lines and fills follow the master's
  text and background colours. They were drawn, and judged by `check`, dark on dark.
- A table whose style id is empty or no GUID, with which PowerPoint does not open the file, is reported as a problem (`table-style`).

- A part over the text of a table's cells is told in `collisions`, by the call that makes it so (a batch too), `check` and a save: a band
  on a table that grew past its box was never told. `other` is the first cell (`256.7/cell1,0`), `cells` how many there are.
  A line between two rows is no longer told; a text half on and half off a table still is, with the table as `other`.

- A filled shape or a picture that hides another shape's text is told in `collisions`, by the call that makes it so, `check` and a save:
  `detail` `text`, `area` of the letters hidden; one shape over more than three texts is one entry with `others`. A card under its text, a
  highlight, a frame and what an animation brings in or takes away are not told. A picture counts where its pixels are at least half opaque,
  over a table's cells and a layout's text too: a see-through logo's empty corner is no longer told there.

## 0.2.24 -- v2026.12.30.2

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

## 0.2.23 -- v2026.12.30.1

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

## 0.2.22 -- v2026.12.30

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

- **`ppt_set_text` and `ppt_add_shape` are no longer sent in strict mode.** If you send a small set of tools to Claude, `ppt_set_text`
  was strict until now; on OpenAI both tools were. They now take formats by names of the model's own choosing, and a map of free names
  cannot be strict. The library checks every call instead, as it always did: it reads as meant what it can (a number given as text, the
  formats as a list, a run's format on its paragraph) and refuses the rest with the names, the fields or the call that works. Claude's
  strict places go to the next tool: with `ppt_set_text`, `ppt_format_text`, `ppt_add_shape`, `ppt_set_shape`, `ppt_edit_table` and
  `batch` alone, that is `ppt_set_shape`, whose 24 optional arguments are all that strict mode allows. With every tool sent, Claude's
  strict tools stay as they were.
- **Formats named once.** A call gives its formats in `styles`, and a paragraph or a run names one:
  `{"styles": {"head": {"bold": true, "size": 13, "space_after": 3}}, "items": [{"target": "256.7/cell1,0", "paragraphs": [{"style":
  "head", "text": "Late vans."}]}]}`. What a run or a paragraph says itself goes first. Styles last for one call, and nothing of them
  is written into the deck. A paragraph of one format takes `text` instead of `runs`.
- **A symbol repeated.** `{"symbol": "Wingdings F06E", "repeat": 14}` writes fourteen squares in one run; `repeat` works for text too
  (0 to 200 times, up to 20 characters).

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

- **Fill a page like a finished one in one call.** `ppt_read_slides` with `detail: "write"` gives a page's texts with their formats as
  `ppt_set_text` takes them: `styles` and `items`, for slides, shapes, tables, cells and notes. An agent changes the words and sends them to
  a copy of the page, in one batch with the `duplicate`. Until now no read said which words of a cell are bold, how large each line is and
  what colour each square has. The system prompt says so in one sentence where `ppt_read_slides`, `ppt_manage_slides`, `ppt_set_text` and
  `batch` are all sent: applications that cache the prompt cache it anew.
- What such an item cannot say is named beside it (`kept`: raised, in capitals, a field). `ppt_set_text` writes nothing for an item that
  states what is there already, so none of it is lost.

### Changed

- **Your own fonts now go first.** A font in a folder you name (`font_dirs`, else `OOXML_FONT_DIRS`) is used before the same font in the
  `ooxml-fonts` package, for line breaks and for pictures. Until now the two could disagree: with a Raleway of your own a line was
  measured 284 pt wide and drawn 371 pt wide. It goes by face: with only the regular in your folder, the bold is still the package's. Your
  own Calibri or Aptos is measured from your file too. Nothing changes where you name no folder, or where your files are the same versions.
- Chart text is now measured with the fonts in your folders. It was drawn in them, but measured without them, so labels, legends and titles of
  charts can move for those who supply fonts.
- Of two copies of a font in your folders, the same one is now measured and drawn.

- An agent that gets only some of the tools is no longer sent to the others. `toolbox.system_prompt(tools=[...])` (or `groups=`) prints
  a sentence only when its tools are among those you send. For an agent with `ppt_set_text`, `ppt_format_text`, `ppt_add_shape`,
  `ppt_set_shape`, `ppt_edit_table` and `batch` the text goes from 998 to 769 tokens. It named twelve tools this agent does not have,
  and now names none.

  - Without a tool that reads a deck, one line says that its state is in the task and in the replies.
  - Without `save_document`, an agent that edits and has `check` is told to run it before it finishes.
  - Nothing tells an agent that only reads to change or save.
  - A toolbox made of some of `TOOLS` follows the tools it has.

  With all the tools the text is the one you have, byte for byte, and so is a reviewer's given by `roles=["review"]` alone. If your model
  searches for tools, pass the definitions (`tools=toolbox.definitions(...)`), not their names: with names the line about searching is
  left out.

- `ppt_set_text` says what it changed. An item whose text is there already is no longer listed in `changed` nor counted: "Set the text of 2
  target(s); 6 already had what was given", with those six under `unchanged`. Where all are so, the call succeeds, says that nothing changed
  and makes no version and no undo step; the slide is checked all the same. `ppt_set_shape` and `ppt_format_text` said so before.

- A `batch` of deck calls answers short: only what its calls did not say. An agent reads its whole conversation again on every
  turn, and the reply said each table, chart, box and slide order again for every op. In made-up decks, 16 new tables of 5 by 3
  now answer in 1,055 characters (11,763 before), one flag changed on each in 158 (8,400 before) and one value in each of 16
  charts in 158 (7,223 before). New ids, computed sizes, rows that grew, what does not fit, failures, warnings and every fault
  the checks find are all there, and the summary says that an op not listed did as asked. The tools README, "What a batch
  tells", lists what each tool tells. Calls on their own answer as before.

  **If your own code reads a batch's reply**, add `"detail": "full"` to the arguments it dispatches: the reply is then the one
  you know, byte for byte. Without it these are gone:

  - `changed`, `created`, `removed`, `renamed`, `warnings` and `next_cursor` where there is nothing in them; from
    `changed` and `removed` the ids a call named; from `created` the ids a ref names, which `refs` has.
  - In `checks`, every field with nothing in it (`overflows`, `off_slide`, `collisions`, `validate`), and the ids of `slides`,
    which is a count now. New are `found: 0`, the slides were checked and nothing was found, and `told_by_ops`, the ops of a
    `check` later in the batch that tell facts which are not told twice. A batch that changed no slide has no `checks`.
  - In `data.ops`, the ops with nothing to tell, so find an op by its `op`, never by its place. Of the others `tool`, `summary`
    and `created`, but for a failed op and one of any other tool. New are `data.unchanged`, the ops that changed nothing, and
    `data.layouts`, what new slides of a layout share.
  - A table's address, style, flags, labels, cells and size, its rows' heights where an edit did not change them, and where each
    cell came from; `fits` of `ppt_set_text`. A new slide's place and its placeholders' boxes, and with a ref its placeholders
    (`$page/title` reaches them). The boxes of shapes and pictures that did not move or are where the call put them, `moved`,
    a picture's `svg`. Of several pictures in one call those with nothing to tell, and the `address` of the others: find one by
    its `item`. The slide order. The list of layouts, a prompt and its note. A diagram's nodes after a text was set. A deck's
    title, author and language. The chart after each `edit_chart`: its type, title, categories, series, legend, number
    formats, gap width, axes and looks, but for what the library chose, and where each value of a source came from.

  `result.summary`, `created`, `changed`, `removed` and `checks` stay whole for your code, whichever reply the model reads.

### Fixed

- `check`'s `misaligned` no longer lists the edges of shapes that are centred on each other, such as an icon and the title beside it or a
  dot and its label. Following such an entry moved the title off the middle. In our test decks these were three of every ten entries,
  and they hid real ones: of three cards with an icon and a title, the third 2 pt low, only the offset between icon and title was told.
  Boxes of nearly the same size on one middle, such as 100 and 94 pt high, are still listed, and so is a text whose letters are not at
  the middle of its frame.
- Where one title of three or more is off its icon's middle, `misaligned` says so (`edge: middle`, `off: 2.0`) and gives the `fix` that
  puts it back. It named the top edge before, off by what the two heights differ as well.

- A chart's negative values are drawn as PowerPoint draws them. A bar under the axis is white with a thin black line where the file does not say
  `c:invertIfNegative`, or says yes, for the series and for each point of its own (a file by Office 2007 or older means no by saying nothing);
  its gradient runs the other way, its pattern swaps its colours, and a colour named for it is used. The names stand beside the axis line on
  the side of the lower values, at the right of lying bars too, and take room only where they stand outside the plot. A value's label follows
  the way its bar runs.
- An axis crossed at a stated value (`c:crossesAt`) is drawn at that value, and bars and areas start from it, in charts of positive values too.
  Before, it was drawn at zero. Scatter charts still do not read the value.
- Bars in three dimensions start where their axis crosses, and the names under a plot crossed at its minimum are no longer cut off.
- A bar's label is moved in where it would pass the chart's edge, and one by the end or in the middle of a bar shorter than it starts at the
  bar's foot. This also moves labels of positive values.
- Turning a line back into columns (`edit_chart`, `set_series_type`) no longer leaves out `c:invertIfNegative` on the points that were
  formatted one by one. A negative one of those columns was white in Office, whatever colour it had been given.

- `check` with `contrast` no longer reports a coloured square or a check mark as text that is hard to read. A run of symbols alone is a
  graphic, held to 3:1 instead of 4.5:1. Its entry names the symbol (`"symbol": "Wingdings F06E", "as": "■"`) and the words `beside` it,
  and alike ones on a slide are one entry (`more: 17`), so a page with 18 squares no longer fills the list. Where the symbol is all its
  shape or cell holds, there is no `beside`: there it is the message. Emoji have their own colours and are no longer weighed. The same
  holds for the `contrast` a changing call reports and for a render's facts.
- A `contrast` entry quotes the words that are hard to read. It quoted the first words of the shape, cell or chart label, whatever
  colour they had, so an orange word at the end of a black sentence was reported with the black words.

- Pictures and charts in a deck edited here and in PowerPoint at once, when the version saved in PowerPoint came in: one shown there
  from a file taken away here had no file; one taken away here left a link to a missing file; and one shown there could silently show
  another, added here since under the same file name. Each keeps its own file now. A slide put on another layout here also stays on it
  when only something else of that slide's files changed there.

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

- `ppt_set_text` writes nothing for `paragraphs` that state the text that is there with its formats, so nothing of it is lost that they have no
  word for: a figure raised, a gradient, space in percent of a line.
- A link to another slide stays on its words when `ppt_set_text` writes `paragraphs` beside them. It went when another run stated a link.

- Greek and Cyrillic text, and symbols such as ★ and ⇒, in a font PowerPoint does not have (Inter, for example) were measured too narrow, so on
  the slide's picture they ran into the text after them. They are now measured as PowerPoint draws them, in Calibri. Lines with such text can
  break at another word than before.

## 0.2.21 -- v2026.12.28.2

### Changed

- `ppt_add_svg` tells a text that does not fit once in its reply. `overflow` names a group that is too small; the text past that
  group's own background is then not also in `edges` and `checks.collisions`, nor is a text beside the group that a larger
  group would move away. Where there is no such group, `edges` tells it and `checks.collisions` does not repeat it. A second,
  different fault stays, and a later `check` tells every collision as before.

### Fixed

- A text that runs out of a very pale card (#FAFAFA, #F8FAFC, #FFFBEB on white, or a dark card on a dark page) is told too:
  `{"detail": "edge", "shape", "other", "past"}` needed more contrast before. It is also told where the text runs across the
  gap onto the next card; a label over the panels of a matrix is not.
- A turned arrow in the empty part of a content placeholder is no longer told as lying over it.

## 0.2.20 -- v2026.12.28.1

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

- A chart's automatic value axis leaves zero where PowerPoint does. Columns of 90 and 95 stand on an axis from 87 to 96, not from 0 to 100, so their
  difference shows. It is so for every chart type where the values lie within a sixth of the farthest one. State a minimum of 0 to keep
  zero. With only a maximum stated the steps are counted down from it, and values that are all 0 have an axis from 0 to 1 by 0.1.

- The names along a chart's axis and in its legend end their lines where PowerPoint (measured on a Mac) draws them ending, and
  keep their spaces. Two spaces stay two. A narrow no-break space (U+202F, as in French numbers: 10 000) and a figure space hold a
  name together, where they broke it. A long name may break after a dash (2019-/2020). A name with its own line break is cut at that
  break. In a legend, a word wider than the legend is broken, where it ran on.

- A chart's value axis is drawn as PowerPoint draws it where its minimum, maximum or major unit is stated. The numbers, tick marks and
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

## 0.2.19 -- v2026.12.28

### Added

- `collisions` (every changing call, `check`, `save_document`'s `unresolved`) now tell text that lies
  across any drawn form, not only a straight line or a connector: `line` for the outline of a shape
  without a fill (curve, polyline, ring, arc, frame), `edge` for a text half on and half off a
  filled shape (a ring segment, a chevron, a circle, a bar), each with `crossing`. Text wholly
  inside a shape, a label with a fill of its own and pale panels are not told.
- One shape through more than 3 texts is one entry, straight lines too: `others` (at most 12; `more`
  counts the rest) in place of `other`, with the longest `crossing`.
- `ppt_add_svg`'s description says how to turn a shape about a point and keep its text level.

### Fixed

- Charts write their numbers as PowerPoint does: `General` in full in labels (1234.5678, not 1234.57) and in nine characters along an
  axis, dates in labels as dates, and an axis of shares in its own number format where it has one.

- A long session on one deck keeps its memory: editing a slide again and again no longer leaves a
  parsed copy of it for every edit until the deck is closed. Undo, answers and files are the same.

- A line that a filled shape hides behind a text is no longer told as a collision; one half hidden is
  told by the part that shows.

- A character a slide's face does not have, such as an arrow (`→`) in Open Sans, no longer changes
  the face of the whole line in rendered pictures. Only that character comes from another face,
  upright and in the line's weight (slanted in an italic line), and the letters around it keep
  their own. This holds for several such characters in one line and for text from right to left,
  and does not depend on the order fonts are found on disk.
- Such a character is now drawn in the face it is measured in, at the place the measured widths
  give it. In Open Sans, in fonts of your own folders and in embedded fonts it used to be measured
  at the font's average letter width; an arrow is now one em wide, so a line that holds one can
  break or fit differently, in `check` too. Arrows, squares, triangles, circles and box lines are
  taken from Times New Roman, as PowerPoint for the Mac does; PowerPoint for Windows is not measured
  for them.

- Large slide tables: `ppt_edit_table` `set_cells` and `ppt_add_table` with data find, open and
  write the table once per call instead of once per cell, and read its row and column labels and its
  values by reference once. Answers and files are the same.

## 0.2.18 -- v2026.12.26.1

### Added

- `broken_word`: a word too wide for its line, which PowerPoint cuts in two ("stakeholde / r map"), is now told
  with its shape or table cell and `over`, the points the box or column must be wider to keep it whole. In
  `check`, in changing calls (for what they wrote), in a measured reply and among what a save lists. A line that
  ends inside a word no longer sets `near_wrap`.

- `ppt_follow_sample` says which text formats a copy kept and why (`not_followed`, kind `text`), and counts
  such copies as `text_kept`; `take` gives every copy the sample's text formats too.

- `ppt_add_shape`, `ppt_add_picture` and `ppt_add_table` take `alt_text`, so it needs no second call.
- `ppt_add_table` takes `rows` and `columns` from `data` when they are left out.
- `ppt_add_connector` takes a group as an end: the line is glued to the member that faces the other end and
  follows it when the group moves. `data.joined` names that member, or says that the end is a free point at the
  group's edge, where no member can be joined.
- A row named by a key that differs from the record's by leading zeros or a letter prefix alone (`7` for `007`,
  `12` for `R-12`) is found, in `{{...}}` and in `from`, where exactly one record matches; a warning names the key
  asked for and the key used, and the slide keeps the key used. Several matches are refused with their keys or rows.

- `style_by_value` colours a chart's bars, slices, bubbles and markers by their values: name the chart, or one
  series of it (`256.7/series0`), as a target; `check` with the same `scale` lists the points new data left wrong.
- `edit_chart add` takes a colour per value in `colors` where the chart has one series, and `renames` shows
  categories by other labels (`rename_category` takes several in it too).
- `edit_chart format_point` takes several points at once (`categories`), and `series` and `category` take a number.

- `checks` and `check` tell when the names or numbers along a chart's axis do not fit (`chart_labels`):
  how many PowerPoint turns, cuts, leaves out or lays over each other, and the size of the chart at
  which all stand level and whole (`needs_width`, `needs_height`). A changing call tells it once.

- `ppt_compare_slides` takes `$ref` for its reference's slide too.

- `ppt_set_theme(default_text={"font": "theme", "size": 12})`: the size and font new text boxes and shapes get where a
  call, or a person in PowerPoint, states none. It is written for every slide master; `font: "none"` and `size: 0`
  take it away. Nothing already on a slide changes. `check` no longer lists text in that font under `non_theme_fonts`.
- `describe` gives `theme.default_text`: the size and font a new text box and shape really get, where they are not
  18 pt and the theme's body font. `from: "presentation"` marks a template whose own text style makes new text boxes
  come out light or tiny.

- `edit_chart add` draws a dot chart lying down (`orientation: "horizontal"`: category names down the side, values along
  the bottom), a native chart a person can edit in PowerPoint. Reads, edits, `style_by_value`, copies and `check` see a
  dot chart.
- `connector` draws a line to a dot chart's dots, upright or lying: `axis` from the axis to each dot, `range` from a
  category's lowest dot to its highest.

- `deck_format(min_contrast=4.5)`: every changing call now reports text it left hard to read as `contrast` in its
  checks, as it reports overflow: text it wrote and text whose background it changed, in shapes and table cells,
  once. `min_contrast_large` is what large text is held to (18 pt, or 14 pt bold); left out, two thirds of
  `min_contrast`: 3 for 4.5. `check` without `contrast`, `render`'s facts and `save_document` report against it
  too. Without the setting nothing changes.

- `no_bold`: bold text in a face that has no bold (Calibri Light, for example), which PowerPoint draws as the
  face's own letters a little thicker, is told with its shapes by changing calls, by `check` and by a render.

- `ppt_add_svg` names in `data.edges` each text that runs past the edge of the shape it stands on, or nearly to
  that edge or the slide's, with the points over or to spare.

- Text that does not fit says how much of it does: `room` (`characters`, `lines`, `at` a size) and `cut`, the
  characters to lose, in `checks`, `check` and `ppt_set_text`'s `fits`. The text cut there fits. Where no number
  can be told, `no_room` says why.
- `set_cells`, and `ppt_set_text` on table cells, tell the rows whose height the text changed (`row_changes`): the
  height PowerPoint draws, what it was, the cell that sets it, the height without that cell, and the characters
  to lose for the old height.
- `ppt_edit_table` `set_cells` takes `fit_rows: true`: the written rows fitted to their text in the same call and
  undo step, answered without the whole table.
- `ppt_read_slides` `detail: "room"` with `targets` (shapes, cells, table columns) and `size` tells about how much
  text fits before anything is written.

- `ppt_read_slides` `geometry` says whether a shape's text is `bold` and `italic`: `true`, `mixed`, or left out
  where none of it is.

### Changed

- `ppt_add_svg` makes `letter-spacing` PowerPoint's own character spacing and no longer lists it as left
  out.

- `ppt_add_table` refuses `data` with more rows or columns than `rows` and `columns` say, with the call that
  works. Until now the extra rows and columns were dropped without a word.

- `ppt_find_asset` takes several searches in one call: `queries`, at most 12, each answered under its own
  query. `query` stays as it was.
- `ppt_find_asset` takes a `style`, such as `line` or `solid`, read from the catalogue's folder names, or from ids, file
  names and keywords. A style the catalogue does not have is said, and the search goes on without it.
- `ppt_find_asset` lists assets that match only some of the words after those that match all, with the words that
  matched, and counts the matches its limit left out (`more`). Words such as icon, outline or logo no longer
  have to match. An empty answer names the closest words in the catalogue.

- `check` with `contrast`, `render`'s facts, and every changing call where the application sets `min_contrast`, measure
  the text of charts too: title, axis titles, axis labels, data labels and legend, each against the bar, slice or area
  drawn behind it (`"shape": "258.9", "part": "label:0/3"`). Alike texts of one chart are one entry with `count`, and
  `fix` is the `edit_chart` call that makes them read. A SmartArt's text is measured against its stored drawing. A chart
  that cannot be laid out, or a SmartArt without a drawing, is listed once under `contrast_unknown`, by `check` too. They
  were left out without a word.

- `check` with `contrast`, and `render`'s facts, measure the text of table cells too, against the cell's fill, its
  table style's, or what is beneath the table (`"shape": "258.7/cell1,0"`). They were left out without a word.

- New shapes follow the template: where its theme states a default size or font for text boxes or shapes (PowerPoint's
  "Set as Default"), `ppt_add_shape` and the plain tiles of `ppt_tiles` now give it to text without its own, as
  PowerPoint does, and `ppt_add_svg` gives its font to text that names no family. Before, they left it out.

- `ppt_compare_slides` tells a difference that several shapes have alike once: one entry with the shapes, `more` for
  those past twelve, and one fix call a tool that repairs them all. Twelve tiles in another look take about 420
  tokens, not 3,600. A shape with text against one without (or with other paragraph levels) is one line, not one for
  every text property.
- `check`'s `misaligned` and the `layout` facts of changing calls tell an offset three or more alike shapes share
  once (`more` counts the others), as the design it usually is; the shape that departs from it is told first, with the
  fix that gives it the shared offset.

- `ppt_add_svg` lists every shape it made in `data.made`, one short row each: its `$ref` or the start of its
  text, its id, what it is, its box, and its text's size, weight and lines. Until now most shapes came back as
  a bare id, so the slide was read again after each drawing. At most 60 rows; `made_left_out` counts the rest.
- `ppt_add_svg` no longer gives `data.wrapped`. For a text that wraps, `lines` is in the last column of its row
  in `data.made` (`"14, 2 lines"`), `box` is the row's box, and `fits: false` is `does not fit` in that column;
  `fits: true` is no longer said: a row without `does not fit` fits. A text moved into its shape is told in that
  shape's row, with the shape's box and not its own.

### Fixed

- Slide text in capitals (`All Caps` or `Small Caps` in PowerPoint's Font window, often set by a layout for
  its titles and footers) is laid out and drawn in capitals, small ones at four fifths of the size. Until now
  it was measured and drawn in the letters typed, which are narrower, so lines can now break elsewhere, a
  title can take a line more, and `check` can report an overflow it missed. Tools still read, find and
  return the text as typed. Slides without such text stay as they were. Limits: charts keep the
  letters typed; a diagram that has no stored drawing gets its text size for the letters typed, so its
  capitals can be too wide; a letter whose capital is several letters (`ß`, `ﬁ`) stays as typed, as
  PowerPoint does with `ß`; measured in PowerPoint for Mac only.

- `ppt_follow_sample` compares a copy's capitals (`All Caps`, `Small Caps`) with the sample's as they are
  shown, inherited or stated, as it does size and bold; a copy that keeps its own is reported as `capitals`.

- `ppt_follow_sample` follows a changed text format of the sample: a font size, bold, italic, underline or
  face that a copy's text stated was left as it was, and the copy was said to follow already.
- `ppt_follow_sample` keeps the alignment, line spacing, bullet, margins, anchor and autofit a copy set
  itself; following laid the sample's over them whenever anything in the text differed.
- `ppt_follow_sample` no longer gives a whole level of a copy's text the format of the sample's first
  paragraph there: a change reaches the text that had the value it replaced, or is named.

- Character spacing is drawn and counts in the layout, as in PowerPoint: a run's own, or what its
  paragraph, list style, layout, master or the presentation's defaults state. Line breaks, shrunk text,
  centred and right-aligned lines, underlines, highlights and what is said to overflow follow it. Until
  now such text was measured and drawn without it, so slides whose template spaces its letters change.
  Text without character spacing stays as it was. Arabic and Hindi letters are drawn joined, though
  PowerPoint pulls them apart.
- In a browser, the line under or through distributed text ends at its last letter, as in the PNG and in
  PowerPoint; it ran on past it.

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

- `style_by_value` and `check` read a `$ref` of the batch in the scale's `targets`; it was skipped as a malformed
  shape id.
- `edit_chart format_series` and `format_point` give `fill` to the markers of a series that shows only markers, and
  where a line is drawn the refusal carries the call that colours it; it carried a read.
- `edit_chart format_point` writes a marker's fill and outline together and keeps the symbol and size its series
  shows, for a point that had a look of its own before too.
- `edit_chart` says so when a number given as `category` is one category's label and another's position.

- The legend of a chart with one series lists its categories, each in its point's colour and marker, where
  a point has a look of its own or the colours vary, as in PowerPoint. Until now it named the series.
- A chart with plots on two pairs of axes is drawn whole: a scatter over bars, lines or areas too, with
  the second pair's axes where they cross the plot, and on one scale where a value axis is deleted.
- Error bars are drawn: fixed, percentage, standard deviation, standard error and their own numbers, one
  side or both, with and without caps. An automatic axis reaches their ends.
- The x in a scatter point's label is written in the label's own number format.

- The names along a chart's axis are drawn as PowerPoint draws them where they do not fit: wrapped,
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

## 0.2.17 -- v2026.12.26

### Changed

- An address given before another editor's version came in (`refresh`) is never acted on for that
  editor's shape, slide or layout. Where their version brought something new under an address this
  session had given (two editors each drew `256.7`), a change sent to it is refused (`ambiguous`)
  with the address of each: `256.8` for the one it was given for, `256.7!` for theirs. The same for a
  slide (`s:257!`, `257!.2` for a shape on it) and a layout (`L12!`), and for a slide numbered in a text
  (`{{slide:s:257}}`). It counts too where the first one is gone, and for a call that was running as their
  version came in. Before, the call changed or deleted theirs. Reads still answer for what the deck
  has under the address, with a warning that says whose it is.
- A deck that such a version came in to has a `state` when it is saved. Keep it beside the bytes and
  pass it as `state=` when you open the deck again, as for a Word document; without it, the addresses
  given before the save reach whatever the file has under them, as they did. A deck without such
  addresses still has no state (`None`).
- Shapes that PowerPoint adds do not clash: they have ids of their own. Its slides do, as it gives a new
  slide the next number.

- `edit_chart` `set_values`: a series whose every value is the same as the chart's to 15 significant digits (those Excel shows) is not changed; where one value is another, all are written exactly as given.

- A table or chart filled from a workbook takes a formula's calculated value where the workbook has no saved value Excel would keep, without a warning. One that is not calculated is placed with its saved value, or blank, as before; the warning now also says why.

- **Python 3.11 or later and, on Linux, glibc 2.28 or later are required** (they were 3.10 and
  2.17; glibc for ooxml-core's wheels, which this package installs).

### Fixed

- A chart on a slide writes its dates as PowerPoint does for a Dutch or French reader: 3-4-2026
  for the code `m/d/yyyy` in nl-NL, 04-mrt-26 and 04-mars-26 for the built-in `d-mmm-yy`. Other
  regions, and charts in Word documents, are as before.

- After another editor's version came in (`refresh`), two shapes of one slide could have the same id where
  both sides had added shapes inside groups, and two shapes of a layout or a master wherever both had added
  one. Every id is now once in its part: theirs keep their ids, yours get new ones, and what named yours
  by its id follows (a connector glued to it at any level, an animation, a comment, which used to jump to
  the other editor's shape). Members of groups and shapes on layouts and masters are now in `renumbered`,
  and a change sent to an old address is refused with both named, as for any other shape.
- `undo` by the scope of a slide that got a new id in a refresh is refused (`ambiguous`) with the address of
  each: `s:258` for yours, `s:257!` for theirs.
- An import (`ppt_manage_slides`, `source_doc`) of a slide by an address that names another editor's slide in
  the deck it is in is refused the same way. Before, it copied theirs.

- `ppt_comments`: a new comment names its slide by the id PowerPoint gives the slide. In a deck
  PowerPoint had saved it named none (0). Comments written before stay found, here and in
  PowerPoint, which fills the id in when it saves.

- A regular expression with a back reference now ignores case where the search does, as in Python: `(?i)(\w+) \1`
  finds "The the".

- `ppt_follow_sample` without `copies` finds a copy by the record it keeps of its sample, also
  where its shapes have default names and sizes of their own, or it is on another layout. A
  slide with fewer than half of those shapes left is listed under `near`, not changed.

- Slides are drawn with a line's corners as PowerPoint draws them: round where the line states no
  join (before: pointed), pointed on arrows, stars and the other shapes PowerPoint always points,
  and cut off only past the limit the line states.
- A line in a scaled group keeps the width it states, with its dashes, arrowheads, shadow, bevel and
  pattern; before, they grew or shrank with the group.
- A dashed line with round or square ends has dashes and gaps of the right length.

- `undo` with no caller named, refused because another editor's version came in on the same slide, replies `entangled` and says what to do next. So does a redo of what changed since. Before, both replied `internal`. A named caller's undo through the session's own call (`session.view(context=...).undo(doc)`) changes its error code the same way, from `internal` to `entangled`.

## 0.2.16 -- v2026.12.25.2

### Added

- `ppt_follow_sample` `was`: the slide the copies were made from, where the sample is a later
  version that does not know (PowerPoint's Duplicate Slide, copies of an earlier release). One
  the copies were not made from is refused, with the copies and their slides.

### Changed

- `ppt_add_shape`, `ppt_set_shape`, `ppt_add_connector`: `line.color` takes several colours,
  `accent1 > accent1 alpha=0%`: a gradient along a line from its start to its end, down an outline.
  `ppt_read_slides` gives a line's gradient the same way.

- `ppt_add_svg`: text with a width (`style="inline-size:300px"`, or as an attribute) wraps there in a
  text box as wide, its first baseline where the SVG has it, on the side `text-anchor` says and with
  its `line-height`. The reply's `wrapped` gives each one's lines and box in slide points, and, over a
  shape, whether it fits there.
- `ppt_add_svg`: the `title` and `desc` of an element or a group are its alternative text, both kept
  where both are given (PowerPoint's description and title).
- `ppt_add_svg` names all that it leaves out: every attribute and CSS property nothing reads, a value
  it cannot read, CSS rules that match nothing. Each is said once, with its five largest elements and
  how many more.

### Fixed

- Bold text in a font that has no bold of its own is drawn bold again, as PowerPoint draws it: Open
  Sans Light, Calibri Light, Segoe UI Light, Poppins Medium, Impact, MS Gothic and the like keep their
  own letters, thickened by a line of the text's colour round them (0.12 pt and 2 % of the size). Since
  0.2.14 such text looked like plain text. Widths and line breaks do not change.
- Bold on a font that is semibold or heavier (Open Sans SemiBold) looks the same as without it, as in
  PowerPoint: use the family itself with bold for a heavier heading.

- `ppt_follow_sample` follows a revision that is a duplicate of the slide the copies were made
  from, the old version staying in the deck: a duplicate knows the slides it came from, saved
  with it. Since 0.2.14 nothing moved there, and the reply said nothing records what the sample had.
- `ppt_follow_sample` without `copies` leaves the slides the sample came from, and versions its
  copies followed, as they are, with a warning; it took them for copies.

- `ppt_add_svg`: one dash on a circle or an ellipse (a progress ring) is an arc with the right start,
  end and direction, after a turn or a flip too; other `stroke-dasharray` patterns keep their own
  lengths, where the nearest preset stood in. `stroke-dashoffset` and `pathLength` are read. A dash 0
  long draws nothing, and the reply names the element.
- `ppt_add_svg`: a gradient on an outline is one, where it became its middle colour.
- `ppt_add_svg`: a radial gradient has its own middle, focus and radius, where it always lay in the
  middle of the shape, and gradients of two colours mix as the SVG's.
- `ppt_add_svg`: a blur (`feGaussianBlur` alone, or `blur()`) on a filled shape is a soft edge on a
  shape as much larger, where it was left out.
- Rendered slides: a gradient's circles and rectangles reach the box its `a:tileRect` states, as
  PowerPoint draws them; and a soft edge as wide as a small shape no longer fades nearly all of it.

- `ppt_add_svg`: a `font-family` that is the theme's body font is written as the theme's
  (`+mn-lt`), so it no longer comes out in the text boxes' default face and follows a change of the
  theme. A family the deck has not, with none after it that it has, keeps its name in the file,
  where it became the theme's font; `fonts` in the reply still says so.

## 0.2.15 -- v2026.12.25.1

### Added

- `ppt_add_svg` makes a drawing written as SVG into the slide's own editable shapes, in one call
  and one undo step: rectangles, ellipses, lines, freeforms, groups and text, with gradients,
  dashes, arrowheads and drop shadows. Text centred over a shape goes into it, a hex that is a
  theme colour becomes that colour, and each id is a `$ref` for later calls and ops. The reply
  lists what was not made. `ppt_add_picture` still places an SVG as a picture.

### Fixed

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

## 0.2.14 -- v2026.12.25

### Added

- A new slide's placeholders can be addressed in the batch that makes it: `$page/title`,
  `$page/2` or `$page/Content Placeholder 3` -- read as a type, then an idx, then a name -- and
  `$page.2` for a shape id. None or several of that word is `not_found`, listing the slide's
  placeholders. `ppt_add_slide`'s reply gives `idx` and `name` also where a type repeats.

- `ppt_follow_sample` `take`: shapes of the sample (`["258.4"]`) whose box and colours every copy
  takes, in place of its own; the reply says how many copies lost one of their own.

- `ppt_add_shape` and `ppt_set_shape` take an adjustment's `unit`: `degrees` for the angles of
  arcs, pies, chords, block arcs and circular arrows, clockwise from 0 at the right; `raw`, or no
  `unit`, is the file's own number as before. A warning names an angle left at the preset's
  default, and the value PowerPoint draws where the preset does not take the one given.
- `ppt_read_slides` `geometry` gives the `adjustments` a preset states, as the tools take them.

### Fixed

- A chart on a slide, a layout or a master writes its numbers and dates in the toolbox's or
  session's locale (2,3 for a Dutch reader), as PowerPoint writes them in the computer's: in
  `render`, a template's view and the live view, which keep a drawing for each locale. Text and
  category names the author typed stay; without a locale nothing changes.

- `ppt_find_asset` runs inside `read_batch` and `batch`.

- `ppt_follow_sample` keeps the sizes and places a copy set itself, as it does its colours: a bar
  drawn for the copy's own value, a gauge's angle, a line's ends, a turn, a crop, a table's columns
  and rows. It put the sample's back. Numbers are weighed one by one, so a bar with its own width
  still follows the sample's move. Where the sample changed the same number the copies keep theirs,
  said once per shape with both numbers (`kept_boxes`; `not_followed` kind `boxes`).

- Text on a slide has its letters apart, as PowerPoint draws them: `ti`, `fi` and `ffl` were drawn
  as one glyph in fonts that have one (Calibri's `ti` and `tti`). Each `<text>` of a slide's SVG
  says so (`style="font-variant-ligatures:none"`), so a browser shows the same. Arabic, Indic, Thai
  and other scripts whose letters join keep their forms.
- Text centred in a shape or a table cell is centred between its insets, as in PowerPoint; it stood
  in the middle of the whole shape. Insets that cross leave the text at their middle, also in what
  `check` says of it.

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

- A raw adjustment may be a full turn in 60000ths of a degree (21,600,000): a quarter circle
  (`arc`, `adj2` 5,400,000) was refused, and an atomic batch lost with it.

- A slide pasted into another deck is no longer taken for a copy of the slide that has the
  sample's id there: a copy's record names the slide it is on. The records made before do not, so
  each copy made with 0.2.12 or 0.2.13 keeps its colours, sizes and places the first time it
  follows, listed, and has a new record from then on.
- A slide's `p14:creationId` is read and written where PowerPoint has it (in `p:cSld`), so a
  redline and a copy of a deck saved by PowerPoint use its ids; a slide duplicated or imported
  always has one.

## 0.2.13 -- v2026.12.24.1

### Added

- `ppt_add_shape` and `ppt_set_shape` take `shadow` (`color` with its opacity, `blur`, `distance`,
  `angle`; `none` takes it off, `inherit` gives the theme's back) and `soft_edge` (points);
  `ppt_set_shape` on pictures, connectors and groups too. Every other effect of a shape stays.
- `ppt_add_shape` takes `gradient`, as `ppt_set_shape` does, and both a gradient from the middle
  outwards: `kind` `circle`, `rect` or `shape` beside `linear`.
- `ppt_read_slides` (`geometry`) gives a shape's `gradient`, `shadow`, `soft_edge`,
  `other_effects` and `effects_from`, `describe` a background's `background_gradient`, and
  `ppt_compare_slides` compares `shadow` and `soft_edge`.

- `ppt_add_shape` takes `path` in place of `preset` and `box`: a shape of one's own, as SVG path
  data in slide points (`M 60 200 C 200 200 260 240 400 240 L 400 280 Z`). It is an editable
  freeform with the fill, line and text of any other shape; the reply gives its box. A path
  that stays open is a line, unfilled unless `fill` is given; parts that overlap are holes. A
  `box` stretches the path into it, with a warning where that is uneven.
- `ppt_read_slides` `geometry` gives a freeform's outline as `path`, which `ppt_add_shape`
  takes back; `path_unread` says why where path data cannot say it exactly.

### Changed

- `ppt_set_shape`'s definition shows `targets` (a list; one shape is a list of one) and no longer
  `target`, which is still read. The fixes `ppt_compare_slides` and `ppt_tiles` give name `targets`.

### Fixed

- A brace is drawn with PowerPoint's curls, sized by its shorter side; a tall one's were too tall.

- Pictures of a deck's charts change: the lines of line, scatter and radar series, and the outlines
  of areas, pie and doughnut slices and 3-D faces, are as thick as the chart states (1.5 pt for a
  series that states nothing), as in PowerPoint. They were drawn a third too thick. Axes,
  gridlines, bars and markers were right and stay.
- A freeform has its outline at the stated width, also one stretched unevenly, and a hole where
  two of its parts cover, as in PowerPoint; the outline of one stored in EMU was not visible.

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

- An arc, a bracket or a brace that `ppt_add_shape` makes without a `fill` is a line, as
  PowerPoint inserts it; it took the theme's fill and an arc was drawn as a wedge.

## 0.2.12 -- v2026.12.24

### Added

- `ppt_set_shape` and `ppt_format_text` take `targets`: one change for several shapes, in place of
  an item per shape. `name`, and `x` with `y`, stay one shape's. A list in one string
  (`"256.4,256.5"`) is read as the list, with a note.
- `ppt_arrange` `duplicate` takes `count`: that many copies of each target, each offset from the
  one before, at most 200 a call. `move` shifts its targets by `dx`, `dy`: a group once, with
  its members, and what is glued follows.
- A reply says what did not change: `unchanged` lists the shapes and properties that already had
  the value given. `changed` no longer names a shape left as it was.

- `ppt_tiles` makes a shape per row of a dataset or a workbook's table, in a grid: a heatmap or
  a set of cards in one call and one undo step. Its text is a pattern over the row's columns
  (`"{name}\n{score}"`), each value keeps its source, so `style_by_value` and `check` colour
  and check the tiles; `like` takes a shape's format, `group_by` starts a line per group. It
  returns the shapes' ids in row order and the ones whose text does not fit. With `targets` in
  place of `slide` and `grid` it fills shapes the deck has, row k into the k-th: each keeps its
  place, look and text format, and its old text and that text's sources go.

### Fixed

- `ppt_follow_sample` keeps the colours a copy set itself (a tile's, a table cell's or a text's
  on a scale) where the sample's revision did not change the sample's: outlining the sample's
  tiles no longer paints every copy's values in the sample's colours. Where the sample changed
  a colour and the copies have their own, theirs stay and `not_followed` says so (kind
  `colours`); after a change of palette, one `style_by_value` with the new scale sets them.
  A duplicated or imported slide keeps for this the colours it was made with, in a slide tag
  (`UVRT_SAMPLE`: ids and colours, no text). Slides made before this have none: their colours
  are kept where they differ from the sample's, the reply says so, and from then on they have
  one.
- A text colour the sample changed now follows on runs that state their own colour, too.

- `ppt_format_text` given the format its text already has made a new version and an undo step.
  A call that changes nothing now makes neither, and its summary says so.

- A paragraph or run that is not there is refused with those that are: "256.2 has 1 paragraph, p0; no p1 (paragraphs count from p0)".
- `check` with `include: ["contrast"]` is refused saying that `contrast` is an argument of its own, with an example (4.5), beside the allowed values; so for any argument given as a value of another.

- `check` with `contrast`, and the facts `render` gives, measure text over a picture: a PNG or JPEG placed as a shape, a fill or a background, on the slide, its layout or its master.
  - The text is held to the picture's colours behind its lines, with the picture's crop, turn, tiling, recolouring and transparency. Such an entry carries `sampled` (`"7 of 18 cells below"`): it is an estimate.
  - Black text on a near-white picture is no longer listed.
- Text whose background cannot be told (a chart, a table, an EMF or GIF picture) is no longer among the texts below the ratio. It is listed under `contrast_unknown`, at most 4 a slide, and counted apart: "0 text(s) below 4.5:1 contrast, 1 over a picture, table or chart (not measured)". `render` says "check: no issues found; 1 text(s) over a picture not measured for contrast".
  - Before, it was in `contrast` with `behind: "unknown"` and took places from measured texts. A program that read those entries now finds them under `contrast_unknown`.

- `style_by_value` and `check` with a target such as `{{d:x/*/score}}` read a value that is only
  part of its shape's text (a name, then its score) as that value; the whole text was read, and
  no step matched. A shape holding two values the targets name is skipped with the reason, and
  so is one under `"show": "label"`, whose label would replace the whole text.

## 0.2.11 -- v2026.12.23

### Fixed

- What another editor changed on a slide, such as a shape they added, no longer disappears when one of your edits or undos writes that same slide whole, as an edit that leaves a slide's formatting as it is does. Such an edit, still under way when `session.refresh` brings their version in, is now made again on the slide with their change. `undo` of one after their version came in is now refused; before, it put the slide back without their change and said nothing. The fix is in ooxml-core, which this version requires.

## 0.2.10 -- v2026.12.21

### Changed

- Opening a deck allocates about a twelfth of what it did (3.9 MB against 49.4 MB for a made-up deck of 200 slides). The problems a deck opened with are found by the first call that needs them, not at open. `render` and `check` validate only what changed since the version they checked last, where they validated the whole deck on every call. Adding a slide no longer reads the deck's structure several times per call. Replies and renders are unchanged. Efficiency E10.

## 0.2.9 -- v2026.12.20.3

### Added

- `open_pptx`'s converter has a public `counters()`: what the last reading to its end met and held at most, as a dict, `None` before one (docs/convert.md lists the keys). Round 72.

### Changed

- Cells copied from a workbook show fraction number formats as Excel does (measured): `# ??/??` shows `26/43` for 0.6045, not `55/91`, and `?/10` shows tenths (`5/10`, not `1/2`).

## 0.2.8 -- v2026.12.20.2

### Added

- `markdown()` and `write_markdown()` take `cell_descriptions` (`"inline"`, `"after_table"`, `"auto"`), as docx-agent's; it changes nothing here: no picture is ever in a table cell (see docs/convert.md). Round 72.

- `markdown()` and `write_markdown()` take `before_chars`: a describer callable is then given the request too, with the record as read so far and the Markdown before the marker (see docs/convert.md). Round 72.

### Changed

- Cells copied from a workbook show built-in number format ids as Excel shows them in the locale (en-US, nl-BE, fr-BE measured): a date in built-in format 14 is `1/15/24` in en-US, not `01-15-24`.
- Dates written for the fr-BE locale use Excel's French (Belgium) short day names, without a dot (`lun`, not `lun.`).

- `prepare()` reads a lossless JPEG (grey or RGB, 2 to 16 bits a sample): decoded whole within the 512 MiB whole-decode budget (checked from its header before decoding: about 64 Mpx grey or 14 Mpx RGB at 8 bits), each sample shown at 8 bits as round(v × 255 / (2^bits − 1)), as libjpeg-turbo and Pillow show it. Before, it was a `ValueError`. Arithmetic-coded and 12-bit JPEGs are still refused, and the refusal now names which ("an arithmetic-coded JPEG", "a 12-bit JPEG"). Round 72, r72-r4a.

- `prepare()` reads a TIFF (its first page); before, it was a `ValueError`. It is read one band at a time (a strip, or a row of tiles), so a large one never sits in memory whole: uncompressed, PackBits, LZW and Deflate (with or without the predictor), CCITT fax (Modified Huffman, Group 3 1-D, Group 4, either bit order) and JPEG; 1 to 16 bits a sample, grey, RGB, palette or CMYK, with or without alpha, in strips or tiles, chunky or planar. `format` is `"tiff"`; `notes` says when there is more than one page. A band over 512 MiB, and kinds not read (floating-point samples, CIE L*a*b*, 2-D Group 3, old-style JPEG...), are refused before anything is decoded, naming which. Round 72, r72-r4b.

## 0.2.7 -- v2026.12.20

### Added

- `pptx_agent.convert.open_pptx(source, *, limits=None)`: a deck's slides read as Markdown where the package lies, a slide at a time, as `docx_agent.convert.open_docx` reads a Word document: from a path, a file descriptor or bytes (not copied); `markdown()` in chunks, `write_markdown()`, `picture_text` / `embedded_text` (a mapping, a callable, or a callable returning a future), `pictures()`, `embedded()`, `media()`, `prepare()` and `open_part()`. Each slide is a label line (`Slide 3`, `Slide 3 (hidden)`), its title as a heading, its shapes and its notes; redline copies are left out. The records `Picture` and `Embedded` are ooxml-edit's with the slide they are on (`slide`), `heading` the slide's title. Refusals are the Word library's: `EncryptedDocumentError`, `PackageLimitError`, and `NotAPackageError` (the base of `NotAWordPackageError`). docs/convert.md.

### Fixed

- Opening a deck allocates far less: each XML part's parse sizes its sharing tables to the part, instead of allocating and clearing about 2.5 MB of tables for every part however small. A made-up 200-slide deck (534 small parts) allocated about 1 GB of such tables to open and now about 4 MB; its open took about 0.33 s of CPU and now about 0.10 s. Every parse reads the same.

- Two shapes of the same XML on one slide (duplicate ids, as copy-paste can leave them) are always told apart: an edit, a stamp, a picture placed into a placeholder, a copy put beside a shape in a group, a co-authoring arrival that drops a repeated stamp, a notes page's body, a relationship's users, a sample's restack and the outline's title no longer sometimes act on the other one, or read it twice. A SmartArt drawing made for a diagram gives each shape its own presentation point's `modelId`, and a chart with two value axes of the same XML finds its value axis.

- `ppt_set_shape` fill or line on one of two pictures that show the same SVG no longer sometimes leaves both sharing the recoloured media, or swaps their media: the other picture is always given a copy of the original, whatever the parser shared.

- Rendering decks no longer keeps memory after the session and toolbox are closed. Decoded pictures are kept per toolbox host, within `Limits.picture_cache_bytes` (64 MiB by default). They go once the toolbox is closed and its sessions are shut down or dropped. Before, a process-wide cache kept them, and nothing cleared it. Rendered slides are unchanged. Round 70.

## 0.2.6 -- v2026.12.18

### Added

- A deck opened with `redline="hidden-slides"` is saved with a hidden, marked copy of each slide changed since its base at the end of the deck. `save_document` writes them too, and says nothing of them. The tools never see the copies, and a file's copies are taken out as it opens. See docs/redline.md.

- A co-authoring refresh (`HostedSession.refresh`) can name the deck version another editor's save was made from by that file's bytes (`base_data`) instead of a token: a file this session saved, a version it keeps with new `docProps` stamps, or a version it never had, merged three ways (the answer's `base` and `history_from` say which).

### Changed

- Italic and bold-italic text is laid out with the italic cut's own advances, as PowerPoint lays it out: Calibri, Arial, Times New Roman and Courier New (through their metric-compatible clones), Cambria, Aptos, Garamond, Georgia, Verdana and the other faces PowerPoint has whose italic is installed with Office, Lato and Open Sans from the font bundle, and a deck's embedded faces. Lines of italic text can break at different places, and `check`'s overflow facts can change. Faces with no italic cut are laid out upright and drawn slanted, as before.

### Fixed

- Slides in Open Sans are laid out with Open Sans's own advances and drawn in Open Sans, its italics included, where they were measured as Calibri and drawn in Arimo, so their lines broke in the wrong places. `check`'s layout facts and `ppt_render` follow.

- A slide, layout or master background picture set to tile is drawn tiled in `ppt_render` (SVG and PNG), at the picture's own size and dpi with the tile's scale, offset, alignment and mirroring, where it was stretched over the whole slide. A crop on a tiled picture is still not applied.

## 0.2.5 -- v2026.12.16

### Added

- A slide's, layout's or master's background set through `ppt_set_shape` (target `256`, `L2` or `M0`; `fill` or `gradient`), and shown in `describe` (decision slide-background-tool-2026-12-15).

- `ppt_set_shape` target `all`: Format Background's Apply to All, as PowerPoint writes it (measured): every master takes the `fill` or `gradient` (`none` as no fill; `inherit` leaves the masters), and every layout and slide gives up its own background; Hide Background Graphics is left as it is (decision slide-background-all-2026-12-15).

- `check` (include `facts`) lists text in faces the slide types off the theme per slide (`non_theme_fonts`: where, the face, its source, the face it replaces, and the fix), and a changing call lists those of the shapes it touched; `ppt_format_text` `font: "theme"` takes typed faces out so the text inherits again, and an empty `font` is ignored with a note instead of writing an empty face (decision typed-face-fact-2026-12-15).

- `check` lists runs set in a symbol font (Symbol, Wingdings 1-3, Webdings) as their latin font without a symbol font (`latin_symbols`: where, the face, the characters and the Unicode they stand for, and the fix); a changing call lists those of the shapes it touched. PowerPoint draws them as symbols, so they are listed but not counted as problems. The fix is `ppt_format_text` `symbol_font`, new, which writes them as PowerPoint's Insert Symbol does (their codes under the symbol font), so they read as symbols and survive a font change (decision latin-symbols-2026-12-16).

- `check` and `ppt_render` say when PowerPoint would draw an empty box for a private-use character (U+F0xx, a symbol font's code): `missing_glyphs` lists each shape or table cell, the character and the font that lacks it (the run's symbol font, else its latin font), the summary counts them, and `ppt_render` warns about the same characters (round 66, T2).
- Symbol runs: `ppt_set_text` and `ppt_add_shape` runs take `symbol: "Wingdings 2 F098"` (a symbol font and its hex code, the run's text `""`), and `ppt_edit_table` `set_cells` takes a cell `symbol`. The character is stored as PowerPoint's Insert Symbol stores it. `ppt_read_slides` geometry lists each shape's symbols as `{font, char, as}`, `as` the Unicode it stands for (round 66, T2).

### Changed

- A `batch` or `read_batch` op is admitted as the same call on its own: its refusal is the call's own refusal, at its field in the op (an unknown `action` or `key` is refused in the same words; a `read_batch` op lacking a role is refused at `arguments.action`).
- Case-insensitive matching folds as Python's `str.casefold` everywhere, and a slide id is read as a number only where Python's `int()` reads it; messages quote values as Python writes them.
- The fonts decks draw and measure with are kept within 128 MiB per process: the least recently used set of deck font folders is dropped past it and read again when a later host needs it.

### Fixed

- Slides draw a run's symbol font (`a:sym`) as PowerPoint does: a private-use character such as U+F098 is drawn in the run's symbol font (a circle from Wingdings 2), and where the server has no copy of the font, as the Unicode symbol it stands for at the font's measured widths. `ppt_read_slides` geometry lists the font under `faces.symbol` (round 66, T2).
- Slide text in a face the render lacks but whose PowerPoint widths are measured (Aptos, Trebuchet MS, Tahoma, Verdana, ...) is drawn with each glyph where PowerPoint puts it, so lines no longer end short or run past their box when justified.
- A `batch` op that shows images (a render, or a read after a change) has its images in the batch's reply, in op order; before, a batch dropped them.

## 0.2.4 -- v2026.12.14

### Fixed

- A deck's `refresh` names only shapes, slides, layouts and masters in `blocks` and in each handed-back step's `blocks`, by the changes feed's addresses (`<sldId>.<local>`, `s:<sldId>`, `L<n>`, `M<n>`). A slide or layout taken whole is `s:<sldId>` or `L<n>` where it used to be its part name, and a changed package part (`docProps/app.xml`, a theme) is listed in `parts` only. A deck saved again with no edit gives `changed: false` and `blocks: []` (round 65, P1).

## 0.2.3 -- v2026.12.13

### Added

- Picture fills from an image blob (`ppt_set_shape fill: "b2"`); OLE frames, media, picture fill modes, table cell texts and each shape's faces (installed, substituted, missing) in `ppt_read_slides` geometry; a `render` warning for each missing face (round 63).

### Changed

- A deck's table or chart `from` a workbook region places formula values Excel may recalculate
  instead of refusing them with `stale_saved_values`, warning once with the cells by state, as
  xlsx-agent 0.1 placed them (round 63, R1).

- `ppt_add_picture` with `target` on a plain shape (not a picture, not a placeholder) gives it a picture fill, with a warning, instead of refusing. On a video or sound picture it makes a still picture: its media and timing go, and so do the media parts nothing else uses (round 63).
- Deleting a shape (`ppt_arrange delete`) also removes the slide's animations and media timing that target it, as PowerPoint does (round 63).
- `render`'s cap on slides per call is the session's `Limits.max_pages_per_render` (4 by default), which an application may raise; the refusal carries `limit`, `given` and `setting` (round 63).

## 0.2.2 -- v2026.12.12

### Changed

- `describe`'s `doc` is optional: without it, `describe` lists the session's open documents (id and kind), datasets and exports. With a `doc`, the reply is unchanged.

## 0.2.1 -- v2026.12.11

### Added

- Deck metadata can be cleared and read (round 61): `set_properties clear`, alt text and click links in
  `ppt_read_slides` and `ppt_set_shape`, `replace_text` inside SmartArt, unused comment authors dropped.

### Fixed

- A slide with drop shadows or 3-D bevels is drawn as PNG faster: a filter is worked only as far beyond the slide as
  the slide's pixels read it, and its blurs, lights and pixel-wise steps run on several threads. The pixels are
  unchanged.

## 0.2.0 -- v2026.12.10

### Added

`refresh` takes in another editor's version of an open deck (co-authoring), as for Word documents. Steps here that touched a slide they changed are handed back, named.

- `check` on a deck, as 0.1 checks: the slides asked for (all by default); `include` fit, collisions, validate (the
  default), facts, design and layout, with `boxes` adding text boxes whose frames overlap. A check asked again of
  the same version is answered from what it found, never inside a batch. `spacing` and `contrast` are not supported
  yet, nor a fit check of a deck holding slide numbers written by reference.

- `save_document` on a deck, as 0.1 saves: `pptx`, `potx` (the main part retyped as a template's, a macro-enabled
  deck kept one) or its `outline`, `app.xml` brought up to date with what changed; the reply lists the fit,
  collision and empty-placeholder facts still in the deck (`unresolved`, at most 20 of each). A deck holding slide
  numbers written by reference is not supported yet.

- `check` on a deck measures `spacing` and `contrast` as 0.1 did.
  - `spacing`: the tightest spacings below the threshold, nearest first. It measures the gaps between neighbours,
    the padding inside a filled or outlined shape, and the clearance to footers or past the layout's content area.
    Text is measured as drawn.
  - `contrast`: text below the WCAG 2 ratio with what is behind it. That is its own fill, the shapes beneath it, then
    those the layout and master draw, then the background.
  - Each lists up to 12 entries per slide and counts the rest.

- `check` with `include: ["numbers"]` on a deck reads its texts as 0.1 did, instead of refusing.
  - It reads the slides' shapes and table cells, and leaves out footers, dates and slide numbers.
  - It skips tables placed from a workbook, whose numbers are the source's own.

- `check` on a deck now reports shapes that nearly line up with a sibling (`misaligned`).
  - What counts: an edge or centre that is off its siblings' shared line by more than 0.05 pt and at most 8 pt.
  - Siblings are neighbours under one parent and one container: side by side in a row, or stacked in a column.
    A container is never compared with what it holds.
    Two placeholders that both stand where their layout puts them are skipped (the template's geometry).
  - Each shape is reported once per axis.
  - It is advisory: it adds the summary clause "N shape(s) nearly aligned" and is not counted as a problem.
  - Why: without it, a check said "no issues" for a card shifted a few points, so the agent ignored the
    misalignment it could see in the render.

- `render` on a deck draws single slides again (numbers, ids `s:258` or refs; at most 4 per call), each image labelled
  `slide 3 (s:258)`, with `cached` listing the slides the session's store already held.
  - Without `width`, each slide is drawn as wide as its smallest text needs: capitals at least 7 px tall, between
    0.8 and 1.333 px per point (768 to 1280 px on a 16:9 slide). 0.1 drew 1280 px.
  - An explicit `width` still wins, held to that ceiling (1280 px on a 16:9 slide).
  - The contact sheet (`sheet`) and layout or master views (`L2`, `M0`) are refused as not supported for now.

- `render` with `sheet` tiles a deck's slides into one image again, each tile labelled `3 · s:258`. Without a width,
  tiles are 360 px as in 0.1; a width over the slide's ceiling is narrowed and `sheet.shrunk` says so.
- Every deck render carries the check's facts of the slides it drew (fit, collisions, nearly aligned shapes, new
  validation problems, text below 4.5:1 contrast) in `data.check`, and its summary ends `check: no issues` only when
  the check found none.

- `pptx_agent.liveview`: a deck's live view over the session's changes feed. `changes(session, doc, since=...)`
  gives the feed's answer, and `FeedClient` keeps the latest drawing of every slide, by its `sldId`, applying each
  answer by slide (a slide moved or one deleted before it keeps its drawing); `svg(slide)` writes the slide byte
  for byte as the session does. It replaces 0.1's pptx2svg live view. The protocol is in docs/liveview.md.

- **The deck reads are served by the Rust core**, as 0.1.27 answered them: `describe`, `ppt_read_slides`
  (`outline`, `compact`, `geometry` and the `svg` agent view), `find_text`, `ppt_design_facts`,
  `ppt_compare_slides` (tables too), `style_by_value` and `check`'s `scale`, `render` of layouts and
  masters (`L2`, `M0`), and the deck's changes feed.

- `undo` takes `scope` on a deck again, as 0.1 did: a slide (`256` or `s:256`). It undoes that slide's latest change, taking it out from under later changes to other slides, or with `redo` brings back the slide's latest undone change. A change to a layout or master, which other slides show too, or one that later changes outside the slide also touched, is refused as `entangled` in 0.1's words. A slide the deck doesn't have is refused as `not_found` with the slides to choose from.

- `ppt_set_text` answers a shape's `text` again (on the Rust core), with its checks and `data.fits`;
  `paragraphs`, `frame`, notes, table cells, paragraph and run steps, and slides holding a table or a chart
  are still refused as not supported. A saved deck's `app.xml` lists the slide titles an edit changed.

- The checks of a changing call list `small_text`, `overrides` and `layout` facts again (on the Rust core),
  as 0.1 did, for shapes' text; a table's cells and a chart's text follow when those slides are served.

- `ppt_format_text` runs on the Rust core for a shape's text on a slide, layout or master -- all of it,
  one paragraph (`/p1`) or one run (`/p1/r0`): bold, italic, underline, strike, size (0 removes the
  sizes set), font, alignment, level, bullets (a `•` hung by the amount PowerPoint gives its size),
  spacing, and the frame's insets, anchor, wrap, autofit and stored font scale. A colour, a hyperlink,
  a table's cells, rows and columns, notes and SmartArt nodes still wait.

- Deck text tools on slides with a table or a chart: `ppt_set_text` writes a table cell
  (`256.3/cell1,2`), `ppt_format_text` formats a table (every cell), a row (`/row0`), a column (`/col1`)
  or a cell (a cell's insets and anchor are its margins; a cell always wraps), and `replace_text`
  replaces in table cells. Their checks list `row_slack` (rows stored taller than their text, from the
  measured row heights), `chart_title_font` (a chart title that states no font, with its `edit_chart`
  fix), and `small_text` for table cells (one entry per table) and chart text (one entry per chart,
  each part's smallest size).

- Deck text tools in the speaker notes and with a text spec: `ppt_set_text` writes a slide's notes
  (`256/notes`; a slide without notes gets its notes page, and the deck its notes master and theme, as
  0.1 makes them) and takes `paragraphs` (runs with bold, italic, underline, size and font; each
  paragraph's alignment, level, spacing and bullet) and `frame`; `ppt_format_text` formats the notes
  (`256/notes`) and `replace_text` replaces in them. A run's colour or hyperlink is still refused as
  not supported yet.

- `ppt_set_text` and `replace_text` keep values written by reference (`{{d:...}}`) on their shape or
  table, and follow the values a shape keeps when its text is rewritten; a table's source record drops
  the columns written without a source. Shapes with tags (`custDataLst`) are no longer refused by
  `ppt_set_text`, `ppt_format_text` and `replace_text`.

- `replace_text` answers on a deck again (on the Rust core): the text as written or a Python regular
  expression, on the slides (narrowed by `slides`), the layouts, the masters or all, `expect` one or all,
  each shape's surviving formatting kept, with its checks. A match in a table cell, a SmartArt node or the
  speaker notes, on a slide holding a table or a chart, and values written by reference are still refused as
  not supported. An empty `find` is refused.

- `ppt_set_text` (a run's `color`) and `ppt_format_text` (`color`, on a shape, paragraph, run or the notes)
  write text colours on the Rust core, as 0.1 writes them: a solid fill in the run's properties, a theme
  colour kept a theme colour. A colour that is not one is `invalid_arguments`.

- `ppt_set_text` (a run's `hyperlink`) and `ppt_format_text` (`hyperlink`; empty takes it off) write click
  hyperlinks on the Rust core as 0.1 writes them: an external hyperlink relationship from the part that holds
  the text, one to the same address reused, one no run uses any more let go. A link in the speaker notes is
  related to the notes page (0.1 related it to the slide, leaving the notes' link pointing nowhere).

- `ppt_set_text` and `replace_text` warn, as 0.1 does (`MarkdownEscapeWarning: <address>: the new text has
  Markdown from to_outline ...`), when the text written holds what the outline's escaper writes -- `\*`
  and the other escapes, `\#` or `1\.` at a line's start, `**bold**` -- and the text it replaces did not
  hold it already. Real text passes as in 0.1: a Windows path, `x**a**y`, `__a__`.

- `ppt_format_text` formats one paragraph or one run of a slide's speaker notes (`256/notes/p0`,
  `256/notes/p0/r1`) on the Rust core as 0.1 does. `ppt_set_text` on a paragraph or a run (of a shape, a
  cell or the notes) is refused as 0.1 refuses it, once the address is read with 0.1's words; the message
  names the address and the whole text to write instead of 0.1's Python form (`<Paragraph 256.2/p0 'Plan'>
  holds no text`), and a table's paragraph is refused as a step the table does not know (0.1 failed inside).

- `ppt_add_shape` adds autoshapes and text boxes on the Rust core, byte for byte as 0.1 adds them: on a slide, a
  layout or a master; each with the lowest free id, PowerPoint's name, its text (plain text, or paragraphs and a
  frame), fill, outline and adjustments; refs named. Its `measure` form and `fit_height` still answer not supported.

- `ppt_add_shape`'s `measure` form and `fit_height` on the Rust core, as 0.1 measures: the text built in a shape of
  the item's preset (or a copy of its `like` shape) on a scratch copy of the deck and grown to the least height it
  fits at; lines, text height, box height, widest line, insets and wrap margin in points. A shape whose text needs
  nothing keeps its height under `fit_height` (0.1 shrank it to under half a point).

- `ppt_set_shape` runs on the Rust core. Turning a placeholder that inherits its frame now writes the frame with
  the rotation, as a flip does (0.1 wrote the rotation alone, which PowerPoint draws at the slide's origin); a
  group or table given an outline is refused at `items[i].line`. Recolouring an SVG picture through `fill` or
  `line` waits for the picture port and is refused as not supported.

- `ppt_arrange` front, back, forward, backward, group, ungroup and delete run on the Rust core. Sending the backmost
  shape to the back now leaves it there (0.1 put it in front of everything). A group's refusals and a placeholder's
  that something inherits from name their field (`targets`, `targets[i]`) and a way out (the placeholders that
  inherit). A deleted shape's slide is checked after the call, as 0.1 checks it. Duplicate, align, distribute, grid
  and flow are refused as not supported until their port.
- A shape's id stamp declares pptx-agent's namespace with one prefix, `pa` (0.1 wrote whatever prefix lxml made up:
  `ns0`, `ns1`, ...).

- `ppt_arrange` duplicate, align, distribute, grid and flow run on the Rust core: a copy has its own chart and tags
  parts and shares its pictures; shapes line up and lay out by what they draw, a group as one. Refusals that offered
  no options now name one.

- `ppt_add_connector` runs on the Rust core. An elbow or curved connector to a site inside its shape's box (an
  ellipse's diagonal sites, a turned shape's) now steps out of that site as PowerPoint does; a shape without
  connection sites is refused at that end (`items[i].from.shape`), listing the shapes there that have some.

- `ppt_add_picture` runs on the Rust core: a picture inserted from an image blob or a catalogue asset on a slide,
  a layout or a master, a picture's image replaced (its frame, height or width kept, from an anchor), or an empty
  picture placeholder filled and cropped to its box. An SVG stays vector beside a PNG fallback drawn at its placed
  size and 300 dpi, pixel for pixel as 0.1 drew it; an image already in the deck is stored once.

- `ppt_set_shape` recolours an SVG picture on the Rust core, as PowerPoint's Graphics Fill and Graphics Outline
  do: `fill` and `line` `color`/`width` rewrite the SVG's own colours (a theme colour with PowerPoint's class, a
  transparency from `alpha`, an outline weight in the SVG's units at the picture's size) and its PNG fallback is
  drawn again at the picture's size and 300 dpi, as 0.1 recoloured it. `none`, `inherit`, a dash or arrowheads
  still set the picture's own fill and border.

- `ppt_add_table` runs on the Rust core: a table added to a slide with its data, styled as PowerPoint inserts one
  (a header row, banded rows, the default style or one named by name or id), its columns `widths` wide, its text
  `size`, its rows at their text's height (`fill_box` shares the box among the body rows); and its `measure` form,
  which says each row's height and the pages the rows take. `from`, `continue`, and a table on a layout or master
  are refused as not supported yet.

- `ppt_edit_table` runs on the Rust core for a table's cells and structure: `set_cells` (each cell by position or by
  its row's and column's labels), `insert_row`, `delete_row`, `insert_column`, `delete_column` (a merged region grown
  or shrunk with them, the frame kept in step), `merge` and `split`. `from`, and the sizing, formatting, style and
  flag actions, are refused as not supported yet.
- `ppt_add_table` gives a new table the deck's default table style (`tableStyles.xml`'s `def`), as PowerPoint does,
  instead of always Medium Style 2 - Accent 1.

- `ppt_edit_table` runs on the Rust core for a table's sizes and look too: `set_widths` and `set_heights` (the frame
  follows), `fit_rows` (rows set to their text's height, the rows changed listed), `format_cells` (fill and borders,
  a shared edge styled on both cells), `set_style` and `set_flags`. `from` is still refused as not supported, and so
  is `fit_rows` on a layout's or master's table.

- `ppt_add_table` (its `measure` form included) and `ppt_edit_table`'s `set_cells` take `from` on the Rust core: a
  dataset (`d:`), a run of its rows, or a table of another open document (`t:`), a workbook's saved values among
  them (refused, with what to do, where Excel would recalculate them on open), placed as the Word tools place them
  (`from_columns`, `header`, `date_format`, the table limits), the frame keeping where its values came from.
  `continue` is still refused as not supported yet.

- `ppt_add_slide` on a deck, and `ppt_manage_slides`' `duplicate`, `move`, `delete` and `find_by_title`, as 0.1
  makes them: a new slide copies its layout's placeholders (not the date, footer, slide number or header) and,
  once Header & Footer was applied to all, gets the footers New Slide gives it; a slide's sections follow it; a
  deleted slide's own parts go with it, and its custom-show entries and the links that jumped to it are taken
  out. The other actions are not supported on a deck yet.

- `{{slide:s:262}}` (or `{{slide:$intro}}`) in a deck's text writes that slide's number, as 0.1 writes it, and the
  number is kept current as slides are added, duplicated, moved and deleted, in the same undo step; the call's
  checks list what was renumbered (`slide_numbers`) and `check` lists a number whose slide is gone
  (`missing_slides`).

- `save_document` of a deck holding slide numbers written by reference writes them as the slides are now, as 0.1
  does, in one undo step where any changed, and lists what it renumbered (`slide_numbers`); a host batch's checks
  list the net of what its ops renumbered.

- `ppt_manage_slides delete_empty_placeholders` on a deck deletes a slide's empty placeholders in one step, keeping
  an empty title and a placeholder that draws a fill or an outline, and says what it kept; the slide is checked
  even when nothing was deleted.
- `ppt_add_table` with `continue` places a table over as many slides as it takes, as 0.1 does: each new slide
  right after the one before, on the same layout, with its title, the header row repeated on each page.

- `ppt_manage_slides set_layout` on a deck puts a slide on another layout as PowerPoint's Layout menu does, in one
  step: filled placeholders move to the layout's of their kind (lowest idx first), empty ones go and the layout's
  missing ones are added empty, content with no place stays as an orphan snapped to the nearer side, pictures and
  tables are fitted to their new box; the reply lists what moved where, what was added and removed, the orphans and
  the boxes dropped, with the way back.

- `ppt_manage_slides import` copies a slide of another open deck (`source_doc`) onto this deck's layout of the same
  name, in one step: pictures shared by their bytes, charts, workbooks, diagrams and the notes page copied (the notes
  master added where the deck has none), shape names and ids kept; comments, links to the source's other slides and
  slide numbers written by reference are left behind, and the reply maps each source shape to its copy (`renamed`).

- `ppt_manage_slides import` with `layout: "source"` brings the source's layout in when the deck has none of its name:
  onto the deck's master of the same name, else with the source's master and its theme. The reply lists what was
  brought, and says when the slide now draws with this deck's theme (`theme_differs`) and which of the theme colours it
  uses look different (`theme_changes`, as was and now).

- `ppt_draft_slides` drafts slides from a Markdown outline into the deck's own layouts: `#` starts a slide (its title),
  lists fill the body with their levels, two columns where the outline has two lists or `---` between them, `Notes:`
  the speaker notes, and a layout the outline names (`<!-- layout: Comparison -->`) wins. An outline holding a table or
  a picture is refused as not supported yet.

- `ppt_draft_slides` drafts tables and pictures too: a Markdown table becomes a table (in a table or content
  placeholder where the layout has one, else below the title), and `![alt](b2)` a picture of the session's image blob
  `b2`, fitted to its frame, or cropped to fill a picture placeholder. A source naming no image blob is refused with
  the image blobs there are.

- `ppt_edit_master` sets a layout placeholder's prompt (`set_prompt`), writes Insert > Header & Footer (`set_footer`: the
  footer, the slide number and a fixed or updating date, on all slides, masters and layouts or on the slides given), and
  adds a placeholder to a layout, or a layout placeholder's empty copy to slides already on it (`add_placeholder`). The
  layout actions (add, duplicate, rename and delete a layout) are refused as not supported yet.

- `ppt_edit_master` adds a custom layout (Insert Layout), duplicates, renames and deletes layouts, as PowerPoint's Slide
  Master view does: names stay unique on a master, and a layout in use is deleted only when its slides move to another
  (`reassign_to`). `ppt_set_theme` sets the theme's colours and fonts and replies with the theme and its colour roles.

- `new_document` makes a deck: blank at 16:9 or 4:3 in the session's language, or from a template blob (its masters,
  layouts and theme, without its slides, sections, custom shows or thumbnail). `set_properties` sets a deck's title,
  author and default text language.

- `ppt_follow_sample` takes its sample and copies in 0.1's forms, finds the copies of a sample when none are named,
  and refuses as 0.1 does, naming the slides that could be followed. Following (and its preview) is not supported
  yet.

- `ppt_follow_sample` follows and previews copies whose shapes are text shapes, connectors, frames and placeholders:
  each copy takes its sample's design and keeps its own text, in one undo step. Copies with tables, pictures,
  groups, shapes to add or remove, or a stacking order to change are not supported yet.

- `ppt_follow_sample` follows every copy as 0.1 does: tables, pictures, groups, shapes to add or remove, and the
  stacking order, which it now reports (`order` on each shape it moves).

- `edit_chart` on a deck on the Rust core: `read`, every data and style action on a slide's chart (the embedded
  workbook kept in step, the frame's source record kept true), and `add`: a new chart in a graphic frame on a slide,
  its chart part and embedded workbook, finished with its look in the same step, as 0.1 writes it. The embedded
  workbook drops the shared strings no cell uses any more, as Excel's save does. `from` is still refused as not
  supported yet.

- `edit_chart` `from` on a deck and in a Word document, built once in the chart engine: `add`, `set_values` and
  `add_series` take a dataset's (`d:`) or an open workbook's table's (`t:`) rows, saved values only (a workbook
  Excel would recalculate is refused), date categories written as dates; the chart and its frame keep a record of
  where each series came from, which `read` gives as `from`. A `set_values` that changes nothing makes no new
  version. A deck's table or chart `from` naming one value is refused as rows, in the workbook's words, as 0.1
  refused it.

- `edit_smartart` on a deck: `set_text`, `add_node`, `add_child` and `remove_node`, as 0.1 makes them. A text edit
  patches the cached drawing where it can show the edit exactly, and otherwise drops it (its relationship, part
  and content type), as an added or removed node always does: PowerPoint lays the diagram out again when it opens
  the deck. Refusing to remove the last node carries the call that empties it instead.

- `ppt_comments`: list, add, reply, resolve, reopen, edit and delete PowerPoint's modern comment threads, as 0.1 does.
  `list` also gives the legacy comments PowerPoint shows (`"legacy": true`, with their date as `created`); a call
  that would change one is refused with the `add` that puts a thread beside it.

### Changed

- `edit_chart` `set_legend` moves a shown legend as PowerPoint and Word do: the new position, the legend's
  manual layout dropped, not over the plot. An `edit_chart` that finds the chart as asked makes no version:
  `changed` is `[]`, and the summary starts "Nothing to change". [chart-legend-moves-2026-12-10]

- A text or table edit no longer slows down with the size of the deck or with the fonts it embeds: the embedded
  faces are decoded once per open deck, not on every edit, and an edit's validation checks again only the parts it
  wrote. The replies are unchanged.

- A text edit no longer slows down with the text on its slide: the bodies it did not change are not laid out again
  for its fit and its checks. The replies are unchanged.

- `refresh` takes in another editor's slides, comments, layouts and masters by shape. The reply's `blocks`
  and each handed-back step name a deck's shapes by address (`256.3`), and writers of different shapes no
  longer hand back each other's steps. A stamp on a copy PowerPoint made of one of our shapes is dropped.
  [deck-copied-stamp-dropped-2026-12-09]

### Fixed

- `Limits.image_cache_bytes` bounds the rendered images each open document keeps again (it had no effect), now per
  document rather than one budget for the whole toolbox as in 0.1 (sessions can live in separate worker processes):
  at most that many bytes, each image its PNG and 256 bytes as 0.1 counted, least recently used let go first; an
  image larger than the bound is returned but not kept.

- A deck's text is measured with the application's font folders again (the session's `font_dirs`, else
  `OOXML_FONT_DIRS`, and the folders under them), as 0.1 measured it: `check`'s fit facts, fitted heights and
  table rows use a face found there ahead of the Office tables. Before, such a face was measured as missing.

- A text or table edit no longer slows down with the number of parts in the deck, and the live view's
  `changes(since)` no longer decodes the deck's embedded fonts again for every version. Replies are unchanged.

- A slide whose size is not a whole number of points is rendered, and framed in the live view, on its size in whole
  points, halves up, as PowerPoint pages it: a 595.25 x 841.875 pt slide on a 595 x 842 pt page. 0.1 drew the exact
  size (decision slide-page-whole-points-2026-12-10).

- A character bullet on a paragraph with no run and no end mark hangs by the size its level takes
  (the shape's list style, else the layout's and master's), not a fixed 18 pt.

- `ppt_set_text`'s checks and fits follow pptx-agent 0.1 more closely: date fields are laid out at the call's
  date, an emptied shape still gets its fit, a growing box's fit says `autofit: "shape"`, and a table or chart
  placeholder takes part in the collision checks.

- An id a refused deck call drew stays drawn, as in 0.1: the next new shape takes the id after it. The deck's
  version is unchanged and no undo step is made.

- An SVG picture's PNG fallback draws its text again, with the faces 0.1 drew it with: the session's `font_dirs`
  (else `OOXML_FONT_DIRS`; `font_dirs=[]` reads neither), then the font bundle (ooxml-fonts, which ooxml-core installs),
  and the system's fonts only without one. Before, the fallback drew no text.

- `ppt_manage_slides duplicate` with `notes` no longer fails with an internal error when the slide's notes page
  was copied as it was stored.

### Removed

- **The Python implementation of decks is gone** (Phase 4, S1). Every deck is held by the Rust core
  through ooxml-edit's `Toolbox`: it opens, holds, undoes and saves the deck, and runs every call of a
  deck tool. pptx-agent is `pptx_agent.tools`: `TOOLS`, `FORMAT`, `GROUPS`, `PROMPT`, `STRICT_FIRST`,
  `TOOL_HINTS`, `detect` and `deck_format`. The tools' definitions are unchanged, for every provider.
  - Removed: the `Document` API and everything under it -- `pptx_agent.Document`, `Slide`, `Shape`
    and the rest of the package's top level, `pptx_agent.core`, `pptx_agent.oxml`, `pptx_agent.edit`,
    `pptx_agent.outline`, `pptx_agent.fullstate` and `pptx_agent.validate` -- with the Python tool
    handlers in `pptx_agent.tools`.
  - `deck_format(assets=...)` takes the catalogue as a folder's path or an `ooxml_edit`
    `FolderCatalogue` (the Rust core reads it), no longer any object with `search` and `get`.
  - The `render` and `png` extras, and the dependencies on lxml, markdown-it-py, mdit-py-plugins,
    ooxml-common and pptx2svg, are gone.

  Instead: the tools, through `ooxml_edit.tools.Toolbox` with `pptx_agent.tools`' `TOOLS` and `FORMAT`.

## 0.1.27 -- v2026.12.01

### Changed

- Each tool in `TOOLS` names its library (`Tool.library`, ooxml-edit's `offered_by`), so a toolbox with
  docx-agent's format refuses this format's tool inside a Word batch in its own words; needs ooxml-edit
  0.130.0.

## 0.1.26 -- v2026.11.27

### Fixed

- **The process's model cache stays bounded on picture-heavy decks** (production OOM: a
  worker reached 7.4 GB after about 400 versions of a 30-slide deck on a template with 12
  pictures). With pptx2svg 0.3.10, the resolved slides that edits, checks and renders keep
  hold each picture once and stay within 256 MB. A host logs and sets the cache with
  `pptx_agent.edit.resolved.model_cache_stats()` (entries, bytes held by slides and by
  pictures, hits, misses, the budget), `set_model_cache_budget(bytes)` and
  `clear_model_cache()`; each is a worker task, so `toolbox.pool.broadcast(...)` reaches
  worker processes too (`tests/test_model_cache_memory.py`).

## 0.1.25 -- v2026.11.25

### Changed

- **Saves and results for a co-authoring client** (the design page's requests 1, 2, 3, 6;
  ooxml-edit, ooxml-common). A save without an edit is the bytes opened; a save after one
  rewrites only the parts that changed, each other entry keeping its local header, data and
  central directory record (its MS-FSSHTTPD chunk); entries keep their order, with no data
  descriptors and no needless ZIP64 (tests/test_saved_zip_layout.py checks every fixture
  with ooxml-common's tests/support/zipchunks.py). Every result lists the zip parts the call
  changed in `changed_parts`, beside `touched`.

### Fixed

- **Contrast sees what the layout and master draw** (round 60, R144). `Slide.contrast` (and
  `check`'s `contrast`) measured text against the slide's own shapes and then the
  background, so white text on a band drawn by the layout read as white on white (ratio
  1.0, `over: background`). The shapes a slide shows from its layout and master now count,
  under the slide's (master lowest) and addressed `L<n>.<id>` / `M<n>.<id>` in `over`; none
  from the master under a layout with `showMasterSp="0"`, none from either under a slide
  with it ("Hide background graphics"). Measured first in PowerPoint 16 for Mac (slide
  show captures).
- **A placeholder's inherited fill** (R144). A slide placeholder that states no fill is
  drawn with its layout placeholder's, else that one's master placeholder's (measured);
  `Shape.effective_fill` says so now (it returned `None`), a picture fill naming the
  layout's or master's picture, and `contrast` measures the text against it through
  pptx2svg 0.3.9 (the floor of the `render`, `png` and `dev` extras).
- **A Slide object kept across a new slide** (R144). After a second `add_slide`, an older
  `Slide` object's `add_shape(text=...)` raised `KeyError: 'no shape 256.3'`: the deck
  handed out a second object for the slide with a stale shape index. A listing after a
  change now hands out the same `Slide` (and layout or master) objects, their indexes
  rebuilt.

## 0.1.24 -- unreleased
- **Rows fitted to their text from a tool** (round 54, R114). `ppt_edit_table` `fit_rows`
  sets every row -- or those `rows` names -- to its text's height and the frame to the
  rows' sum (`Table.fit_rows(rows=...)`): `fit_rows on table 256.3: 5 row(s) set to their
  text's height; frame 310 -> 208.8 pt`, `fit` listing each row changed with its heights
  before and after (up to 40, `rows_left_out` the rest), `frame_h`; rows that already fit
  are no change. Measured first in PowerPoint 16.106 for Mac (`tools/table_fit_probe.py`,
  `tests/fixtures/table-fit-probe.json`): replacing a cell's text with shorter or longer
  text never changes the row's stored height (a minimum), and PowerPoint writes the height
  asked for (0 or 10 pt below the text's) while drawing the row at its text's height. So
  `set_cells` leaves heights as they are, and `check` (and a changing call's checks) name
  tables whose rows are stored taller than their text with uneven gaps, `row_slack`, with
  the `fit_rows` call as the fix; rows sharing a box evenly (`fill_box`) are not listed.
- **The frame's height follows the rows as drawn** (R114). PowerPoint writes a table
  frame's `cy` as the rows' drawn sum (rows stored 62 pt, one drawn 72: 320 pt; rows
  stored 0: their text's 208.8 pt). `set_heights` (`Table.set_row_height`, new
  `Table.set_row_heights`), `insert_row`, `delete_row` and `fit_rows` now set it so; rows
  set to 0 no longer leave the frame 0 tall.
- `fit.row_text_heights` (each row's text height, kept on the slide's measurement) and
  `fit.row_slack`; `table_heights` is the stored height or the text's, from it -- one table
  layout for a slide's facts and its row slack.
- Definitions: `ppt_edit_table` (deferred) 1,686 -> 1,699 tokens counted online; the core
  unchanged (5,903); no new parameter (an enum value), the strict set unchanged.

## 0.1.23 -- unreleased
- **`check` lists what saving would refuse** (round 53, R109; needs ooxml-edit 0.111.0).
  Every deck `check` carries ooxml-edit's `validation` -- the problems `save_document` would
  refuse as new, the count the deck opened with -- whatever its `slides` or `include`; the
  deck's `validate` delta is read through the same comparison (`fixed` now in the baseline's
  order rather than sorted). No tool definition changed.

## 0.1.22 -- unreleased
- Golden transcript p11's recorded hashes follow ooxml-edit 0.101.0, whose save copies
  untouched parts as their compressed entries: p11's input deck is built from a fixture
  PowerPoint compressed, whose entries (and their deflate flags) now pass through as they
  are. Tests only; no tool definition changed.

## Unreleased

## 0.1.21 -- unreleased

- **A worker's renders reuse the slides it has parsed** (production round 39): the render
  pipeline's workers convert with the process's model cache (pptx2svg 0.3.8's
  `ModelCache`, kept by `pptx_agent.edit.resolved.model_cache`, bounded), so drawing a deck
  again parses only the slides, layouts, masters and themes the worker has not seen. The
  same SVGs and PNGs, byte for byte (the parallel and subprocess render tests compare them
  with the serial renderer). In-process, four slides after a one-slide edit: 1.59 -> 1.30 s
  of CPU on a first call, 0.22-0.28 -> 0.12-0.14 s after. Rendering also runs in ooxml-edit
  0.92.0's render lane where installed (it yields to other work; past its deadline a worker
  finishes the slides rather than being stopped). `render`'s `fast` is a document's only:
  a slide costs about a fifth of a page to draw, and outlining saved about a fifth of that.

## 0.1.20 -- unreleased

- **A deck's CPU per call: only what an edit changed is measured again** (round 39; pptx2svg
  0.3.8). After every changing call the facts of the slides it touched were measured from a
  conversion of the whole deck -- written as a zip, read back, every slide parsed -- once
  per slide measured, and a save measured every slide the same way: a made-up 25-slide
  build converted its deck 165 times and parsed 3,059 slides. Now:
  - pptx2svg reads the open package's parts in memory (`pptx_agent.edit.resolved`:
    `source_of`, `pptx2svg.open_parts`), only the ones it needs, each serialised when asked
    for; fit facts, `check`, `save_document`, the live view (`Slide.render_svg`),
    `Document.render_svg`/`render_png` and contrast all go this way;
  - resolved slides are kept in one `pptx2svg.ModelCache` per process (`model_cache()`),
    by the bytes they were resolved from, and layouts, masters and themes parsed once per
    their bytes across decks: after an edit, only the slides it changed are resolved;
  - `validate()` (after every changing call, in `check` and at a save) works out each part's
    own problems once per its bytes and its relationships' (kept for every deck of the
    process, at most 8,192 parts), and the problems of the parts together every time, as
    before (`pptx_agent.validate.check`);
  - while facts read a deck (`pptx_agent.edit.document.reading`), the layout and master
    placeholder a placeholder takes its box from is looked up once per slide, not once per
    question; a table's rows are measured on a copy of the path to its empty paragraphs
    instead of a deep copy of the table.
  The same facts, views, renders and validation byte for byte: every tool result, live view
  and the saved deck of the made-up builds (1 and 6 writers, 2 decks each), and per slide
  the facts, live views, agent view and validation of the local corpus (579 decks, 3,040
  slides); `tests/test_resolved.py`.
- Measured (made-up 25-slide builds from a template: duplicate, fill, live view of each slide,
  a check every 4 slides, a check of all, 8 slides rendered, a save; 2 layout workers, half a
  core of other load on a 4-core Mac that other work was loading too, so latencies are
  loose): with 6 writers, 31.5 to 34.4 CPU-seconds per deck before, 8.9 after (1.7 to 1.9
  decks per CPU-minute, 6.7 after); the main process 23 to 25 CPU-s per deck, 5.3 after, and
  no longer bound to one core (0.45 to 0.57 of one); the workers 8.2 to 9.0, 3.6 after; median
  latency 212 to 318 s, 47 to 63 s. With 1 writer, 34.0 CPU-s per deck, 10.6 after. Per
  deck in the main process: 165 conversions, 3,059 slides parsed and 173 zips written before;
  165 conversions, 91 slides parsed and resolved (74 more taken from the cache) and 8 zips
  (the check snapshots and the save) after. Memory: the cache of resolved slides holds about
  56 KB a slide (512 at most, about 30 MB), the validation one a few MB; at 6 writers the
  main process peaked at 172 MB (154 before), a worker at 126 MB (102).
- Tokens: no tool definition changed (offline delta 0).

## 0.1.19 -- unreleased

- **A step's label in place of its value** (production round 38; ooxml-edit 0.87.0): a scale
  with `"show": "label"` makes `style_by_value` write each value's step's label as its shape's
  or cell's text (`High`, not `4.5`), filled and coloured as the step, written as
  `ppt_set_text` writes text; the shape (or the table's frame) keeps the value the label stands
  for and its reference beside its text facts (`UVRT_TEXT_FACTS`, under `labels`:
  `pptx_agent.edit.provenance.keep_label`, `labels_found`), through a save and a reopen. A text
  tool's edit of a label keeps its record (the label is the whole text); rows and columns
  inserted or deleted move it as they move a fact. `check(scale=...)` with such a scale lists
  `labels` that are not their value's -- the value changed at its source, the label edited,
  a value typed over it -- and `unrecorded` labels (no value kept), with the one fix; a value
  written by reference is read again from its source where the session holds it. Exact text
  steps are unchanged.
- Tokens (offline estimate): the scale's `show` +14 in the core (3,890 -> 3,904) and +60 in
  every definition (14,348 -> 14,408, guard 14,410); a reviewer's core 2,705 -> 2,719, all
  4,902 -> 4,916. The strict set unchanged.

## 0.1.18 -- unreleased

- **Values styled by a scale, applied once** (production round 36, R31; ooxml-edit 0.85.0):
  `style_by_value(doc, scale)` fills each value's shape or table cell with its step's colour
  and colours its text -- a shape (`256.5`), a cell (`256.7/cell1,2`), a table's column
  (`256.7/col1`: the header row left out where Header Row is on), the values written by
  reference (`{{d:scores/*/score}}`: their cell or shape). A deck has no character styles:
  the fill and the text colour are written directly, and the reply says so. `check(scale=...)`
  lists the values filled with another step's colour (a value changed since), none, or the
  step's fill with other text colours, and the fix; `slides` scope it
  (`pptx_agent.tools.scales`). The WCAG 2 ratio of `check`'s `contrast` is now
  ooxml-edit's (`ooxml_edit.contrast`), the same reading a step's `auto` text uses.
- Tokens (offline estimate): check's `scale` +158 in the core (3,732 -> 3,890, about 5,757
  counted by the proxy); `style_by_value` (deferred, `shared_misc`) +464: every definition
  13,726 -> 14,348 (guard 14,350); a reviewer's core 2,547 -> 2,705, all 4,744 -> 4,902. The
  strict set unchanged.

## 0.1.17 -- unreleased

- **Numbers in text no value holds** (production round 36, R28; ooxml-edit 0.83.0): `check`
  with `include: ["numbers"]` reads each shape's and typed table cell's own text on the
  slides asked (`FORMAT.number_texts`, `pptx_agent.tools.textfacts.number_texts`) and lists
  the decimals and percentages no value of the session's datasets or open workbooks'
  tables matches within the rounding the text shows (`unverified`, with the nearest values
  and their sources), and the typed numbers a value matches (`typed`, with the
  `replace_text` call that writes each by reference). Left out: text written by reference
  (the shape's kept facts), tables placed with `from` (their record), charts, SmartArt,
  footers, dates and slide numbers, speaker notes. `pages` and `range` are refused, the
  way out said. Opt in, capped; whole numbers and the ignore list are the application's
  (`Toolbox(numbers=NumberRules(...))`).
- Offline tokens: check's include gains `numbers`: the core 3,729 -> 3,732 (about 5,523
  counted by the proxy), every definition 13,723 -> 13,726 (guard 13,725 -> 13,730); a
  reviewer's core 2,544 -> 2,547 (guard 2,545 -> 2,550), all 4,741 -> 4,744. No parameter
  added: the strict set and its optional count are unchanged.

## 0.1.16 -- unreleased

- **`read_batch` in the core: many reads in one call, a reader's too** (production round 32,
  R15; ooxml-edit 0.78.0). `describe`, `ppt_read_slides`, `ppt_design_facts`, `check`,
  `find_text`, `ppt_compare_slides`, a chart's `read`... in one call, each answered as the
  call alone, within its own `max_result_chars`; the reply within 96,000 characters, what
  does not fit listed with the call that asks for it. It changes nothing and is the
  `review` role's, so a reader (`roles=["review"]`) has it in its core; a change among its
  ops is refused with the way out (`batch`). The prompt's first line on reading says several
  reads go in one `read_batch`; ooxml-edit's shared fragment names it too. Offline tokens:
  the core 3,545 -> 3,729 (about 5,519 counted by the proxy), every definition 13,540 ->
  13,723 (guard 13,725), a reviewer's core 2,352 -> 2,536 (guard 2,545) and every
  definition 4,558 -> 4,741 (guard 4,745). Sent non-strict: the strict set is unchanged.
  `ooxml-edit>=0.78.0` (was 0.74.0).

## 0.1.15 -- unreleased

- **`ppt_follow_sample`: every `not_followed` entry has a `kind`** (production round 32, R13),
  so a caller can pass over the copy's own content without reading `why`: `own` (a shape the
  sample has none of kept, such as the copy's footer placeholder, or a placeholder the copy
  filled with another kind of content: a picture where the sample's holds text, a chart where
  it holds a table), `changed_by_copy` (the sample's shape taken off this copy, or another
  kind of shape in its place), `structure` (a table with other columns, rows merging cells
  unlike the sample's, a group with other members, paragraphs at a level the sample lacks).
  The set is `pptx_agent.edit.follow.KINDS`. `overflows` keep `ppt_check`'s kinds (`text`,
  `overlap`, `off_slide`). New `report: "actionable"` leaves the `own` entries out and counts
  them per copy (`own: 2`); the summary's "with something to handle" no longer counts copies
  whose only entries are `own`; past the reply's budget the `own` entries are counted before
  any copy is left out. A copy whose table has more or fewer rows than the sample's and
  already follows no longer lists the rows note under `not_followed` (it followed: the note
  stays on a changed shape's `note`). Every definition +33 offline tokens (13,507 -> 13,540;
  guard 13,545), the core unchanged (3,545); the tool is sent non-strict, so the strict set
  is unchanged.

## 0.1.14 -- unreleased

- **`ppt_follow_sample`: copies follow a revised sample in one call** (production round 31,
  R8; library `Document.follow_sample`, `Document.find_copies`, `edit/follow.py`). The
  sample's design goes onto each copy -- box, geometry, fill, outline, effects, shape style
  and name, text frame and list styles, paragraph and run formatting, table style, column
  widths, row heights and cells, a group's members, stacking order; shapes the sample gained
  are added, shapes it lost removed -- and each copy keeps its text, values, hyperlinks,
  language and pictures. Shapes are matched as `ppt_compare_slides` matches them; text by
  paragraph and run position where the structure is the sample's, else by paragraph level
  with a run's own emphasis kept. Per copy: what changed (`changed: false` when it already
  follows), what was added and removed, `not_followed` with why (other table columns, merged
  cells unlike the sample's, a shape the copy filled with something else, a level the sample
  lacks, a shape only that copy has), and `overflows` the following made (text that no longer
  fits, new collisions; pptx2svg, every copy measured in one reading of the deck before and
  after). `preview` changes nothing; the whole follow is one undo step. Without `copies`, the
  copies are found by what a duplicated, pasted or imported slide keeps -- the sample's
  layout and at least half of its shapes other than placeholders by kind, `cNvPr` id and name
  (and place, or preset and size, when the name is a default `Rectangle 3`), or a GUID id; PowerPoint for Mac,
  measured 2026-11-04, keeps ids, names and the id stamp on a pasted slide and gives every
  shape a new `a16:creationId`. Slides near the bar are listed with why. The reply keeps to a
  budget (12,000 characters of data): changed shapes become counts per copy, copies past it
  are listed under `left_out`. The tool takes the slide forms other tools take (a number,
  `s:300`, a ref, a shape address meaning its slide), `[]` and `""` as defaults, and skips the
  sample listed among its copies, each with a warning; a refusal lists the copies it could
  follow. Deferred, in `ppt_slides`: every definition +292 offline tokens (13,215 -> 13,507;
  guard 13,510), the core unchanged (3,545); sent non-strict, so the strict set is unchanged.
- `fit._Measured.many`: several slides of one deck measured from one reading of it
  (`slide_problems(measured=...)`); following 90 copies with the fit check went from 110 s to
  7 s on a made-up deck.

- Tests only (production round 29, C1; ooxml-edit 0.75.0): the shared edit_chart's `blanks`
  and `null` for a blank point in its values add 49 offline tokens to every definition, and
  nothing to the core, which does not load edit_chart. The token guards in `tests/` rise
  with it. edit_chart is never sent strict, so the strict set is unchanged (23 optional
  parameters).

## 0.1.13 -- unreleased

- **`check` measures in a worker process, side by side** (production round 28, P2; ooxml-edit
  0.74.0, `Call.on_snapshot`). Six checks of one deck in a turn used to take turns: the
  dispatcher queued them, and with the lock let go they still shared this process's GIL.
  Now the bytes of the version are taken under the lock (once per version, shared by
  concurrent checks), the lock is let go, and the measuring -- fit, collisions, facts,
  design, spacing, contrast, layout, validate -- runs in a worker on a copy opened from them
  (`shared_tools.check_snapshot`, a `worker_task`). A turn's checks of one deck
  run side by side, and an edit after them runs while they measure. The result reports the
  version it measured and warns when another turn or caller moved the deck on meanwhile
  (not the turn's own later edit). What it reports is what
  the check on the deck reports for the same version (`tests/test_check_snapshot.py`
  compares every kind of fact with the check inside a batch, which still runs on the deck
  under the lock). Its deadline is `Limits.layout_timeout` (30 s) per 3 slides begun
  (`check_timeout`), from when a worker takes it; the wait for a worker is bounded apart
  (`Limits.worker_queue_timeout`, 300 s). With `workers=0` it runs in the calling thread, as before. The checks
  after a changing call are unchanged. Timings on a made-up 90-slide deck of tables:
  `ROADMAP.md`.

## 0.1.12 -- unreleased

- **`ppt_compare_slides` skips the reference listed in `slides` too** (production round 28,
  P3): with `reference` a slide of the compared deck, that slide in `slides` (by id, number
  or ref) is left out and the others are compared with it; the result says so in
  `skipped` (`["s:300"]`) and a warning. Before, the call was refused. The reference alone
  in `slides` is still refused (`invalid_arguments`, `field: "slides"`), now saying that it
  is the reference and the only slide listed. A reference in another deck skips nothing.
  The library's `Document.compare_slides` still refuses the reference among the slides (a
  Python caller names the slides exactly). No tool definition changes.

## 0.1.11 -- unreleased

- **A deck toolbox is sent the shared tools with a deck's parameters only** (production
  round 23, V3; ooxml-edit 0.70.0, `Tool.kind_fields` and `kind_values`): `check` without a
  document's `pages`, `min_size` and `styles`, its `include` offering `fit`, `collisions`,
  `facts`, `design`, `validate`, `layout` and `app` (not a document's `reflow` and
  `fields`), its default described for a deck; `find_text` and `replace_text` without
  `range`, `render` without `pages`, `save_document` without `clean`, `undo`'s `scope`
  described for a slide. A call that still passes one is answered as before
  (`pages`/`range is for documents; a deck takes slides`; `min_size` and `styles` by
  ooxml-edit, "leave it out here"; `clean: true` refused; `include: ["reflow"]` noted
  `reflow: documents only`).
  A toolbox with docx-agent's tools too still sends all of them. Offline: the core 3,822 ->
  3,545, every definition 13,442 -> 13,166 (guard 13,170); a reviewer's core 2,593 -> 2,360
  (guard 2,365), all 4,741 -> 4,509 (guard 4,510). `replace_text` is strict and loses
  `range`: 24 -> 23 optional parameters over the strict tools.
- **Refs outside a call** (production round 23, V5): ooxml-edit 0.70.0's
  `session.refs(doc)` and `session.resolve_ref(doc, "$name")` serve decks as they do every
  format; `docs/USAGE.md` says so. Nothing changes here. Requires ooxml-edit 0.70.0.

## 0.1.10 -- unreleased

- **Empty paragraphs between text** (production round 18, Q4): `check` with
  `include: ["layout"]` (before, noted `layout: documents only`) lists in
  `layout.empty_paragraphs`, per text box or table cell, the empty paragraphs between two
  paragraphs of text -- blank lines used for spacing:
  `{"kind": "empty_paragraphs", "at": "256.7/cell1,2", "paragraphs": [1], "fix"}`, indexes
  0-based as `256.5/p1` counts them, every run in one body in its one entry. Empty: no text
  but whitespace, and nothing but runs (a line break, a field or an equation is content).
  Leading and trailing empties, and a cell merged into another, are not listed. `fix` is
  `{"tool": "ppt_set_text", "items": [{"target", "text"}]}`: the text without them, which
  `set_text`'s paragraph diff writes leaving every other paragraph and its formatting as it
  was. `edit/emptyparagraphs.py`. The rule is kept per library (docx-agent has its own,
  over `w:p`): the two share only the grouping of a run, and the shared `check` Spec needed
  no change. Definitions unchanged: every definition 13,442, the core 3,822; strict set
  unchanged, 24 optional parameters.

## 0.1.9 -- unreleased

- **A table's name, and notes on an imported slide** (production round 18, Q1 and Q2; needs
  ooxml-edit 0.69.0): `ppt_add_table` takes `name`, as an item of `ppt_add_shape` does
  (the shape's `cNvPr` name; empty gives PowerPoint's default, `Table 3`; a name already on
  the slide is taken again, as PowerPoint allows; with `continue` every page's table takes
  it), through the same `Slide.add_table(name=...)` the library already had
  (`edit.fit.build_table` passes it on). `ppt_manage_slides` `import` takes `notes` with a
  duplicate's meaning, library `Document.import_slide(notes=...)`: given, it replaces the
  notes the copy brought; `""` empties them, and adds no notes page to a slide without one;
  the copy and its notes are one undo step. Before, `notes` on an import was accepted and
  dropped. Both copies set their notes in one place (`Document._copy_notes`).
  `ppt_manage_slides` declares the parameters only some actions take (`Tool.action_fields`):
  a reviewer, with `find_by_title` only, is sent `doc`, `action` and `title`. Every
  definition 13,425 -> 13,442 estimated tokens (guard 13,445), the core unchanged (3,822); a
  reviewer's core unchanged (2,593), every definition 4,905 -> 4,741 (guard 4,745). The
  strict set is unchanged: 24 optional parameters (ppt_add_table is sent non-strict, and
  `notes` was already on ppt_manage_slides).

## 0.1.8 -- unreleased

- **SVG pictures through `ooxml_edit.pictures`** (round 17; needs ooxml-edit 0.68.0):
  `edit/svgpicture.py` re-exports the shared module's names (`looks_like_svg`,
  `native_size`, `svg_blip` / `attach` / `drop`, `recolor`, `theme_class`, `THEME_SLOTS`,
  `stroke_units`, the constants, and now `SvgError`) instead of keeping its own copy,
  which docx-agent's icons use too. The deck's own parts stay here: `parse` (the deck's
  untrusted-input parser, refusing with `FullStateError` / `UnsafeInput` as before),
  `size_emu`, `rasterise`, `store`. What is written is unchanged (the measured recolour
  tests and goldens pass as they were). A style sheet a recolour cannot carry over is now
  refused with `SvgError`, ooxml-edit's `ArgumentError` (a `ValueError`;
  `invalid_arguments` in the tools, as before), rather than this library's subclass.

## 0.1.7 -- unreleased

- **Copies compared against their sample** (production round 17, P2): `ppt_compare_slides`
  takes `reference` (`{"doc", "slide"}`, `doc` defaulting to the deck compared; another open
  deck is locked and only read), library `Document.compare_slides(reference=...)`. The
  reference's values are the expected ones instead of the majority's -- two copies of three
  drifting the same way are now reported, not the one left alone. The reference is matched
  with the slides as one of the run (placeholders, names, position, as before); each
  differing property keeps today's entry (`value`, now the reference's, `on`, `near`,
  `other`, `from`) and adds `reference`; every difference a tool writes gets a `fix` toward
  it, not only near-misses; an entry names the reference's shape (`reference_shape`,
  `d2/300.4` for another deck's); `missing_on` lists copies without a shape the reference
  has, `only` the shapes it has none of; one slide is enough. Without `reference` nothing
  changes. Every definition 13,343 -> 13,425 estimated tokens (guard 13,427), the core
  unchanged; a reviewer's core 2,511 -> 2,593 (guard 2,595), every definition 4,823 ->
  4,905 (guard 4,907). The strict set is unchanged.

## 0.1.6 -- unreleased

- **Import a slide from another open deck** (production round 17, P1): `ppt_manage_slides`
  action `import` with `source_doc`, `slide` (in the source) and `to` (`at` is read as
  `to`), library `Document.import_slide` (`edit/importing.py`). The slide part comes with
  what it relates to -- pictures and other media imported once by content (a picture the
  target holds byte for byte is shared), charts with their embedded workbooks, SmartArt
  parts, tags, external links, its notes page (on the target's notes master, added when
  missing) -- every part under a new name. The layout is the target's of the same name on
  the master of the same name (any master's when none has that name); a target without it
  refuses (`not_found`, its layouts as `valid_options`) unless `layout: "source"` copies
  the source's layout onto the master of the same name -- and the source's master with its
  theme too when the target has none of that name, since a layout draws from its master.
  Shape names and `cNvPr` ids stay: `created` is the new slide, `renamed` maps every source
  shape (`"d2/300.4"`) to its copy (`"412.4"`), `data.layout` the layout's name. Theme
  references are kept; a target theme with other colours or fonts gives `theme_differs:
  true` and the colours used that change (`theme_changes`), nothing converted. Comments,
  links jumping to the source's other slides (reported in `dropped_links`) and slide
  numbers by reference are left behind. One undo step on the target; the source is only
  read. PowerPoint opens the results without a repair prompt (oracle, 2026-10-26).
  `layout` takes only `"source"` with import (the library's `bring_layout=True`): a separate
  `bring_layout` parameter would have pushed `edit_smartart` out of Claude's strict set (24
  optional parameters over the strict tools), so `ppt_manage_slides` gains one optional
  parameter (`source_doc`) and the strict set is unchanged. `at` is read as `to` (a
  tool-level alias, no schema parameter). Every definition 13,277 -> 13,343 estimated tokens
  (guard 13,345), the core unchanged; a reviewer's every definition 4,759 -> 4,823 (guard
  4,825).

## 0.1.5 -- unreleased

- **`edit_chart` and `edit_smartart` as in a Word document** (review, S10; needs ooxml-edit
  0.67.0). The handlers (`tools/charts.py`) are now ooxml-edit's `charts.actions` --
  the data actions, the missing-argument messages, `add`'s checks and look, the SmartArt
  actions and the results -- with only finding the frame and its `address` here;
  `_expected`, `_categories` and the legend table are gone, and `Chart.number_formats`
  is ooxml-edit's (the same reading, its helpers moved there). What a model sees change:
  every `edit_chart` result has `legend` (read had it already); `hide_data_labels` with a
  `number_format` is refused (`invalid_arguments`: "a number format is for labels shown"),
  as in a document, where it was ignored; `set_legend` with a label position (`center`...)
  is `invalid_arguments` saying the legend's positions, where it was `not_found`; a read
  whose workbook cannot be read says `"unreadable: ..."` in `workbook` instead of
  failing. Everything else replays as before (the golden transcripts unchanged).
  `tests/test_chart_cases.py` runs ooxml-edit's table (`charts.cases`) through these
  tools, as docx-agent's does through its own. Tool definitions are unchanged.

## 0.1.4 -- unreleased

- **One refusal family with ooxml-edit** (review, S9; needs ooxml-edit 0.66.0).
  `ArgumentError` is now an `ooxml_edit.errors.ArgumentError`, and `ArgumentTypeError` an
  `ooxml_edit.errors.ArgumentTypeError` too; the names, messages and `ValueError`/
  `TypeError` bases are as before. ooxml-edit's own refusals are typed now, and its
  dispatcher gives an `ArgumentError` `invalid_arguments` and a `UnitError` (a value out of
  its range) `unit`. What a model sees change: `edit_smartart` removing a diagram's last node
  is `invalid_arguments` again, as in a Word document (since N5 it was `unit` in both).
  `library_errors` is unchanged; a plain `ValueError` is still `unit`. Tool definitions are
  unchanged.

## 0.1.3 -- unreleased

- **A linter, and `py.typed`** (review, S8): ruff checks pyflakes and a few bug-finding rules
  (`[tool.ruff]` in pyproject.toml; no formatter, no import sorting), as a step of CI's build
  job, pinned in the dev extra. What it found is fixed: unused imports and locals, and
  `TextSpec`, which `Shape.set_text` and `TextFrame.set_text` name in their annotations
  without importing it (now imported for type checkers only). Four methods nothing called,
  in the package, its tests or a sibling, are gone: `Shape.fit_to_children` (a group still
  re-fits itself after a child's geometry changes), `Shape.set_no_fill`, `Slide.find_shapes`
  and the private `Document._as_layout`. The wheel and sdist now carry `py.typed`, so a caller's
  type checker reads the annotations. mypy is not run here yet. Tools behave as before.

## 0.1.2 -- unreleased

- **The render plumbing is ooxml-edit's** (review, S5): `tools/render.py` is now a thin
  adapter, `SlideRenderer` (`RENDERER`), over pptx2svg for ooxml-edit 0.65.0's shared
  pipeline (`ooxml_edit.tools.render`), which docx-agent's pages use too. The adapter says
  what is a deck's: a chunk of slides laid out and drawn in each worker (a slide stands
  alone), the raster fingerprint (font files, PowerPoint's faces here, embedded faces,
  `PPTX2SVG_OFFICE_FONTS`), the decoded embedded faces handed between workers, the
  `glyphs-missing` facts with each image, the contact image's labels drawn without the
  machine's fonts (`host_fonts=False`: the same sheet everywhere, deliberately, kept). The
  rest -- `draw`'s cache lookups and keeping, the chunks, the worker tasks, the keys, the
  warm-up, the contact image's task, `png_size` -- is the shared copy; this repository's
  `render_views`, `rasterise_tiles`, `raster_key`, `raster_fingerprint`, `_code_stamp` and
  `png_size` are gone (`render_slides` and `render_slides_reporting`, the serial renderer,
  stay). The same images byte for byte, the same keys, the same tool definitions and
  token counts; what changes: every PNG the renderer returns is checked to be one before
  it is kept (signature and header). Render timings unchanged within noise (4 slides at
  1,280 px: median 442-473 ms before, 453-454 ms after; a 6-view contact image 433-475 ms
  before, 417-418 ms after). `tests/test_parallel_render.py` calls the shared tasks with
  `RENDERER` (the same assertions, the shared shapes). ooxml-edit floor 0.65.0.

## 0.1.1 -- unreleased

- **Office's built-in data read from ooxml-common, not copied** (review, S3):
  `edit.tablestyles.BUILTIN_TABLE_STYLES` (GUID -> name) is derived from
  `ooxml_common.drawingml.table_styles`, the catalogue pptx2svg draws with, and a built-in
  style's text colours (`Run.effective_color`, `effective_text`) come from its
  `builtin_text_colors`; the generated `edit/table_text_colors.py` and
  `tools/derive_table_text_colors.py`, which copied them out of pptx2svg, are gone, so
  this no longer needs pptx2svg to regenerate anything. `edit/blank.py` writes the Office
  theme's colours, faces, per-script faces, gradients and line widths from
  `ooxml_common.drawingml.theme` (shared with docx-agent's new document), and
  `oxml.xml.PRESET_GEOMETRIES` is the names of `ooxml_common.drawingml.presets.PRESETS`
  instead of a list of its own. A test compared each copy with the shared data, once, on
  the pull request, before the copy went. The same names, colours, theme and presets as
  before: no behaviour change. ooxml-common floor 0.31.0.

- **A tool's error code says whose mistake it is** (review, N5): the library's own refusals
  of a value it was given are a new `ArgumentError` (a `ValueError`, exported), or
  `ArgumentTypeError` (also a `TypeError`) where it checks a value's type; `ScaleError`,
  `LayoutError`, `SvgProfileError` and `FullStateError` are `ArgumentError`s too, so
  `except ValueError` (and `except TypeError`) catch what they caught. The tools'
  `library_errors` wrapper turns these, ooxml-edit's `ChartDataError` and a `LabelError`
  into the codes they had (`invalid_arguments`, `label_not_found`, with the same messages
  and options), a `KeyError` or `IndexError` into `not_found` as before, and nothing else:
  a `TypeError` or `ValueError` Python raises itself, or a sibling library's, goes to the
  dispatcher's mapping, the one docx-agent's and xlsx-agent's tools get. What changes for a
  model: a mistake in a handler (a `TypeError`) is `internal`, and logged, where it was
  `invalid_arguments`; a plain `ValueError` from ooxml-edit, pptx2svg or Python is `unit`, as
  in a document or a workbook (`edit_smartart` removing a diagram's last node was
  `invalid_arguments` in a deck only); an ooxml-edit `LimitError` is `limit`. The tool
  definitions are unchanged.

- **One lookup for `edit_chart`'s series and category** (review, N4): the handler finds
  them, and `edit_smartart` its node, with ooxml-edit 0.63.0's
  `charts.actions.resolve_series`, `resolve_category` and `resolve_node`, the lookup
  docx-agent's handler now uses too; this repository's own `_series`, `_category` and
  `_point` are gone. A name still wins and a number from 0 is a position only when nothing
  has that name, so a chart whose series are called "1" and "2" means the same in a deck
  and a document. What changes here: a name is matched with whitespace collapsed, then with
  full-width forms and case ignored, before a number is read as a position (a series
  called "１" is found by "1"); a category is named as a read lists it in every chart;
  refusals keep their codes (`label_not_found` for a name nothing has or two share, now
  listing the names with their positions in the message; `not_found` for a position past
  the end). The tool definitions are unchanged. ooxml-edit floor 0.62.0 -> 0.63.0.

## 0.1.0 -- 2026-10-25

- **Versions that mean something** (review, N3): this is 0.1.0, the first version tagged
  (`v0.1.0`). The `render` and `png` extras ask for `pptx2svg>=0.2.0`, pptx2svg's first
  tagged version, which carries everything rendering uses, so the checks for a pptx2svg
  without it are gone: `table_heights` calls `pptx2svg.table_row_heights` (no "upgrade
  pptx2svg" `ImportError`), `render_svg(agent=True)` calls
  `pptx2svg.convert_pptx_to_agent_svg` and a layout's or master's render passes
  `ConvertOptions(templates=...)` without asking first (no `RuntimeError`), and
  `tests/test_read_svg.py` no longer skips for an old pptx2svg. Without pptx2svg the
  behaviour is unchanged (rendering asks for the `render` extra; a table's rows are their
  stored heights). Each version that reaches `main` is tagged by the new tag workflow,
  and CI's `build` job checks that `pyproject.toml`'s version is the one this file's top
  version section names (`tools/check_version.py`). The dependency notes moved from
  `pyproject.toml` to CONTRIBUTING.md, "Dependencies", and the ooxml-common floor is raised
  from 0.27.0 to 0.28.0, which the tests' `fonts.embedded.forget_decoded` needs.

- No private name of a sibling is imported any more (review, N2): ooxml-edit 0.62.0's
  `opc.part_for_rels` (was `_part_for_rels`; `edit/touched.py`'s own copy is gone),
  `xml.child_ranks` (was `_ranks`) and `charts.chart.series_of` (was `_series_of`);
  `oxml.xml` and `oxml.package` no longer re-export `_prefixed_name` and `_part_for_rels`;
  the parallel-render test empties the decoded-face cache with ooxml-common 0.28.0's
  `fonts.embedded.forget_decoded()` instead of replacing its private `_decode_cache`.
  Each owner's `tests/test_public_api.py` now holds every name pptx-agent imports from it.
  No behaviour change.

- CI runs nightly (03:07 UTC) and on demand, so a sibling's change that breaks this
  suite shows the next morning; ooxml-edit's own CI now runs this suite on its pull
  requests too. No code change.

- The shared `check` takes `layout` in `include`, `min_size` and `styles` (ooxml-edit 0.61.0,
  round 16, F8): a document's layout facts and what they measure against. A deck's handler
  takes neither measure, so ooxml-edit refuses them for a deck (`invalid_arguments`, the
  field named); `layout` in `include` is noted `layout: documents only`, as `reflow` and
  `fields` are. A deck's small text stays the application's `min_text_size`
  (`deck_format`). Definitions +67 estimated tokens: core 3,755 -> 3,822 (about 5,657
  counted), every definition 13,210 -> 13,277 (guard 13,212 -> 13,279), a reviewer's core
  2,444 -> 2,511 (guard 2,447 -> 2,514), every reviewer definition 4,692 -> 4,759 (guard
  4,697 -> 4,764); the strict set's members unchanged.

- The shared `save_document` takes `clean` (ooxml-edit 0.60.0, round 16, F11): what Word
  keeps but never draws taken out of a document's file. A deck's handler takes none, so
  ooxml-edit refuses `clean: true` for a deck (`invalid_arguments`, `field: "clean"`); no
  code change here. Decks carry no rsids or web divisions; orphaned parts they can carry
  (`OpcPackage.drop_orphans`, ooxml-edit's) are not taken out yet. Definitions +42
  estimated tokens: core 3,713 -> 3,755 (about 5,557 counted), every definition 13,168 ->
  13,210 (guard 13,170 -> 13,212), a reviewer's core 2,402 -> 2,444 (guard 2,405 ->
  2,447), every reviewer definition 4,650 -> 4,692 (guard 4,655 -> 4,697); the strict
  set's members unchanged.

- A text box's inherited colour as PowerPoint draws it, where it comes from, and its
  contrast (round 15, T1-T3). Measured on PowerPoint 16.106 for Mac (51 probes in 9 made-up
  decks: on-screen slide show, PDF and AppleScript's `font color` agree): text in a shape
  that is not a placeholder takes the run, the paragraph, its own list style, its
  `fontRef`, then the presentation's `defaultTextStyle` at the paragraph's level -- **not**
  the master's `otherStyle`, which it used to (a `defaultTextStyle` whose levels say white
  under an `otherStyle` of `tx1` read black, PowerPoint draws white). The order is
  ooxml-common 0.27.0's `drawingml.text_chain`, the one pptx2svg draws with, so
  `Run.effective_color`/`effective_size`/`effective_font`, `ppt_compare_slides`' `color`,
  `check` and the render agree (50 of 51 probes; the one left is a table with no table
  style, a follow-up in both). Size and face follow the same chain. Placeholders and table
  cells keep theirs. `effective.color_origin` names the source by the chain's short names
  (`"run"`, `"paragraph"`, `"list style lvl1"`, `"style fontRef"`, `"table style"`,
  `"layout lvl1"`, `"master lvl1"`, `"master bodyStyle lvl2"`, `"defaultTextStyle lvl1"`,
  `"hyperlink"`, `"default"`).
  - T3: `ppt_read_slides` `geometry` gives each text shape's `text_color` (`#RRGGBB`, or
    `"mixed"` when its runs are drawn in more than one) and `color_source` (where most of
    its characters' colour comes from); `compact` a `color` column, `"#FFFFFF
    defaultTextStyle lvl1"` in one string, `"mixed"`, or null. Compact pages are measured as
    they are sent (compact JSON), so a page still holds 300 rows.
  - T2: `check` with `contrast` (a ratio, e.g. `4.5`; ooxml-edit 0.59.0) adds `contrast`,
    lowest first, at most 12 a slide (`contrast_left_out`): each shape's worst run whose
    WCAG 2 ratio with what is behind it is below the threshold (large text -- 18 pt, or
    14 pt bold, as drawn -- two thirds of it), with `color`, `behind`, `ratio`, `source`
    and `over` (`fill`, the shape beneath, or `background`). Behind: the shape's own fill,
    else the shapes beneath whose box holds its centre, else the slide's background
    (slide, layout, master), as pptx2svg resolves them; alpha blended; a gradient's worst
    stop; a picture, table or chart behind as `"behind": "unknown"` (not sampled).
    `Slide.contrast` in the library.
  - Definitions: the core 3,664 -> 3,713 estimated tokens, every definition 13,118 ->
    13,168 (guard 13,170); a reviewer's core 2,352 -> 2,402 (guard 2,405), all 4,601 ->
    4,650 (guard 4,655); the strict set unchanged.

- `ppt_compare_slides` compares the text's layout (round 14, S1): per paragraph level,
  `align`, `line_spacing` (a multiple, `"18pt"` when exact), `space_before` and
  `space_after` (pt, `"20%"` of a line) and `bullet` (`none`, `char •`, `autonum
  arabicPeriod`, `picture`) -- the level's first paragraph with text's, or `mixed`; and the
  frame's `anchor`, `insets` (pt), `autofit` and `direction` (`a:bodyPr@vert`). As drawn:
  the shape, its list style, layout and master placeholders, master text styles and the
  presentation's default resolved (`effective.paragraph_layout`, the size, typeface and
  colour left out; `TextFrame`'s inherited frame attributes), so one slide stating `left`
  and another inheriting it agree. Shapes and paragraphs without text are left out. Every
  difference has the `ppt_format_text` items that give the majority's value, valid against
  its strict schema; none where that tool cannot write it (the direction, an exact line
  spacing, a share of a line, another bullet character or numbering scheme, `distributed`,
  a `mixed` majority). The description +19 estimated tokens: every definition 13,099 ->
  13,118 (guard 13,120), the core unchanged (3,664, the tool is deferred); a reviewer's
  core 2,333 -> 2,352 (guard 2,355), all 4,581 -> 4,601 (guard 4,605); the strict set
  unchanged. A result is unchanged where nothing differs.

- Usage: renders run in worker processes, so a script keeps its work under
  `if __name__ == "__main__":`; without the guard the toolbox no longer waits two minutes a
  render but renders in subprocess workers, saying why (round 13, R6; ooxml-edit 0.58.0,
  no change here).

- Every result says what the call changed, for the application (round 13, R2; ooxml-edit
  0.57.0): `Result.touched` -- slides and shape ids (`{"slide": "s:258", "shapes":
  ["258.7"], "created": [...], "removed": [...]}`, `whole`, `notes`, `comments`), new and
  deleted slides (`"created": ["s:300"]`), layouts and masters with the slides that show
  them (`affects`), a master's theme, deck-level changes (`order` with the renumbered
  slides, `size`, `text_styles`, `sections`, `table_styles`, `document_properties`), and
  `{"part"}` for anything else -- and `Result.touched_by_op` in a batch.  Derived from the
  bytes (`pptx_agent.edit.touched`, the format's `touched`): each changed slide part
  compared shape by shape by the tools' shape ids, a chart's or picture's part mapped to
  the frame that refers to it, the id stamp the tools write ignored; so every tool, undo
  and redo included, and nothing only read (a `like`, a copy's source). Never in what the
  model reads: no definition or result token changes. About 1 ms a call on a 48-slide
  deck.

- The tightest spacings on a slide, measured (round 12, Q1): `check` with `spacing` (pt,
  e.g. `8`; ooxml-edit 0.56.0) adds `spacing`, nearest first and at most 12 a slide
  (`spacing_left_out` counts the rest) -- gaps `between` two neighbours facing on an
  `axis` (each shape's nearest, within the same container), `inside` a filled or outlined
  shape (the content's `padding` to each `edge`, `also` others as near), and `clearance`
  to the footer, slide number and date placeholders or past the layout's `content_area`
  (`gap` negative). Text is measured where it is drawn (the collision measurement's
  extent), shapes with rotation and groups resolved; overlaps (collisions), full-slide
  backgrounds, lines, connectors and a shape's own insets are left out. `Slide.spacing`
  in the library (boxes only without pptx2svg). Measurements, no verdicts; GUIDANCE says to
  cite the gap. The core 3,628 -> 3,664 estimated tokens, every definition 13,064 ->
  13,099 (guard 13,100); a reviewer's core 2,298 -> 2,333 (guard 2,335), all 4,546 ->
  4,581 (guard 4,585); the strict set unchanged.

- Table row heights in a run of slides (round 11, P1-P3). A row's height is a minimum, so
  `ppt_add_table`'s box `h` is an upper bound: each row takes its text's height
  (`Table.fit_rows`, measured with pptx2svg's table layout) and the frame their sum, and
  the summary says what the table takes -- `it takes 96 pt of the 276 pt box, each row its
  text's height (header row 19.2 pt); fill_box: true shares the rest among the body rows`.
  `fill_box: true` shares the room left among the body rows, the header keeping its text's
  height; rows taller than the box run past it as before, the summary saying by how much
  and naming `continue`. A header row is no longer stretched to a fifth of a tall box.
  `insert_row` takes its `like` row's height and `delete_row` takes its row's out of the
  frame, as they did; `set_heights`/`set_widths` take `rows`/`columns` to set only those;
  every table result lists `heights`. `ppt_set_shape`'s `h` on a table warns that its rows
  were rescaled, naming the header row's new height. `ppt_compare_slides` compares matched
  tables inside: the header row's drawn height, fill and text size, the body rows' height
  (with their row counts as context, so a three-row and a six-row table agree), column
  widths, cell insets and borders -- every differing table with its fix
  (`{"tool": "ppt_edit_table", "calls": [{"target", "action": "set_heights", "rows": [0],
  "sizes": [19.2]}]}`, or `ppt_format_text` items); a table's box height is no longer
  compared. Every definition 13,010 -> 13,064 estimated tokens (guard 13,070), the core
  unchanged (3,628); a reviewer's core 2,298 (guard 2,300), all 4,546 (guard 4,550); the
  strict set unchanged. Goldens p1 and p14 re-recorded: their tables' rows now hug their text.

- A contact sheet whose tiles do not fit the 2,576 px edge is drawn with narrower tiles,
  not refused (round 10, O4; ooxml-edit 0.55.0): too wide, the widest that fit the columns
  (two columns of the call's 1,280 px: 1,276 each); too tall, the widest for the slides'
  shape, before anything is drawn. `sheet.shrunk` (`{"from", "why"}`) and the summary say
  so; only tiles that would not fit even at 160 px are refused.
- `ppt_edit_table`'s `set_cells` takes `row_label` with `col`, and `row` with `col_label`
  (round 10, O6): each side by label or by position; both for one side, or neither, is
  refused naming the field.

- The render worker calls pptx2svg's public `render_svgs`, `rasterise_svgs` and
  `uses_host_fonts` (pptx2svg's round-10 API) instead of its private `_render`,
  `_rasterise` and `_host_fonts`; the same calls, the same PNGs. Rasterising itself got
  cheaper in pptx2svg and ooxml-common 0.25.0 (round 10, item 3): an effect's filter region
  fits its reach (a full-slide shadow drew four slides of blur), fewer whole-SVG scans per
  slide, the font mapping indexed; and a font folder holding both Aptos and Aptos Display
  draws body text in Aptos again.

- `render` draws a call's slides over every worker at once, and keeps each image by its
  content (round 10, O1 and O3; ooxml-edit 0.52.0, ooxml-common 0.24.0): the slides not
  held are split into as many chunks as there are workers (`render_views`, one per
  worker, a chunk's deck parse its fixed cost), and each image is keyed by its SVG and
  everything else its pixels depend on (`raster_key`, `raster_fingerprint`: every font
  file the rasteriser may be handed with its time and size, the embedded faces by digest,
  whether glyphs are checked, the renderers' code), kept in the toolbox's memory store
  (`Toolbox.images`, byte-bounded, every session's and view's). A repeat of an unchanged
  deck is answered from the store with no worker asked; after an edit, the workers draw
  the SVGs again and rasterise only the slides whose key changed. `cached` lists the
  slides not drawn by the call, as before; a contact sheet reuses the tiles `render`
  drew and says which (`cached_tiles`). PNGs are `render_slides`' byte for byte.
- The worker opens the deck's bytes with pptx2svg directly: no `Document.open` and
  `to_bytes` per call; the main process makes a version's bytes once
  (`DocumentEntry.snapshot`, `check` too).
- A deck's embedded faces are decoded once: when a deck embeds fonts and no worker has
  decoded them yet, one chunk is drawn first, alone, and the faces it decoded go to the
  other chunks (and later calls) with their tasks (`Toolbox.decoded_fonts`), so no
  worker decodes them again. Memory only.
- The image budget is asked before anything is drawn (`call.check_images`), so a refused
  render or sheet costs nothing. `FORMAT.warm_up` (`render.warm_up`) warms each new worker
  -- the imports, the Office font index, resvg's system-font load -- outside any call's
  deadline. Definitions are unchanged.

- `render` with `sheet` (round 9, N1; ooxml-edit 0.49.0): up to 30 slides, layouts or
  masters as one image, tiled in order, each labelled with its number and id
  (`3 · s:258`; `· hidden` after a hidden slide's; a layout `L2 Title Only`) -- a contact
  sheet. `{"columns": 4, "width": 480}`; `{}` is 4 columns of 360 px (1,480 px wide).
  `sheet.width` is each tile's, 160-1280 (the call's `width` stands in); `columns` 1-8.
  Refused, naming the bound and what to do: more than 30, a sheet over 2,576 px wide (the
  widest tile that fits) or tall (how many slides fit, before anything is drawn). The tiles
  are drawn in one worker call at the tile width, from the render cache where there; the
  sheet is cached whole. `missing_glyphs` and `template_note` as for a render; render
  without `sheet` and more than 4 slides now says `sheet` takes 30. Definitions: +64 to the
  core (3,563 -> 3,627, about 5,368 counted) and every definition (12,944 -> 13,008; guard
  13,010); a reviewer's core guard 2,225 -> 2,285, all 4,475 -> 4,535; strict set unchanged.
- `edit_chart` (round 9, N2; ooxml-edit 0.48.0): a `scale` without `axis` -- in
  `set_axis_scale` or `add` -- is the value axis where it is the chart's one axis that takes
  bounds and units (column, bar, line, radar, dot); a scatter's x and y, a date axis or a
  secondary value axis must still be named, and the refusal names them, as it does for a
  scale of only `reverse` or `number_format`. Every "needs" refusal names what to give:
  `set_value needs category: 'A', 'B' or 'C' (or a number from 0 to 2)` (the first 12 and
  how many more), the series, the chart's axes, what `add` needs (`chart_type`'s kinds,
  `data`'s and `box`'s shape). Definitions unchanged.
- `ppt_format_text` on a table (round 9, N3): a table formats every cell, as `ppt_edit_table
  format_cells` does by default, where it was refused "holds no text"; `256.7/row0` and
  `256.7/col1` format one row's or column's cells (one undo step a call). The `target`
  description says so: +9 to every definition (12,935 -> 12,944; guard 12,940 -> 12,945),
  none to the core (the tool is deferred); strict set unchanged.
- What a name that is no deck tool means (round 9, N5; ooxml-edit 0.47.0): "no tool
  'ppt_add_chart': use edit_chart with action add", in a batch's op too, with the best few
  tools in `valid_options` instead of every one. ooxml-edit reads the tools' names and
  actions; `TOOL_HINTS` (`FORMAT.tool_hints`) adds the deck's names it misses or settles
  wrongly: deleting a shape, chart, picture or table is `ppt_arrange delete`, moving or
  resizing one `ppt_set_shape` (not `ppt_manage_slides move`), a slide's title or notes
  `ppt_set_text` (not `edit_chart set_title`), a text box `ppt_add_shape`, an image
  `ppt_add_picture`, a line `ppt_add_connector`, a slide number `ppt_edit_master
  set_footer`. A batch op may carry `comment`/`note` (N4), kept in the call log. Data and
  tests only: definitions and the strict set unchanged.
- Layouts and masters read as slides (round 8, M3): `ppt_read_slides` takes `L2` and `M0`
  in `slides`, as `render` does, beside slide numbers and ids. `compact` lists their shapes
  under their addresses (`L2.6`) with a `placeholder` column (type and idx: `title`,
  `content 1`, `dt 10`; slides' placeholders in the same read labelled too), sizes inherited
  from the master; `geometry` gives each placeholder's `idx` in such a read. `outline` and
  `svg` are of slides and refuse a layout, naming `describe` and `render`; an unknown key
  is `not_found` and names the layouts and masters there are (render's too).
- Renamed shapes in a compared run (round 8, M4): `ppt_compare_slides` joins name groups
  that are each on some slides only, and gives a name group a shape left on a slide without
  it, by kind and nearest box (overlapping or within 36 pt, closest pair first, each once);
  a group whose names differ lists `name` as its first difference (the majority's,
  `other` the rest). A renamed shape far from its place is still `missing_on` and `only`.
- Definitions: `ppt_read_slides`' `slides` description adds "; layouts L2, masters M0"
  (core 3,556 -> 3,563 estimated, about 5,274 counted by the proxy) and
  `ppt_compare_slides`' description "name," (deferred): every definition 12,926 -> 12,935,
  the guard 12,930 -> 12,940; a reviewer's core 2,212 -> 2,220 (guard 2,215 -> 2,225),
  every definition 4,460 -> 4,469 (guard 4,465 -> 4,475). The strict set is unchanged.
- Several agents on one deck (round 8, M1 and M2; ooxml-edit 0.46.0): a reviewer's and a
  writer's views of one shared session at once (`session.view(roles=..., context=...)`),
  each held to its own roles, in a batch too; a reviewer's prompt with the role line
  decided over the tools sent (`system_prompt(tools=...)`). Tests and the tools README
  only: no deck tool or definition changed.
- Tool roles (round 7, item 9; ooxml-edit 0.45.0): the deck tools are tagged for the
  additive roles `review`, `resolve`, `accept` and `edit` (`Toolbox(roles=...)`,
  `toolbox.session(roles=...)`). `ppt_comments` takes its actions' roles from
  `shared.COMMENT_ACTION_ROLES` -- list, add, reply `review`; resolve, reopen, delete (and a
  reply with `resolve: true`) `resolve`; editing a comment's text every role's (the user's
  decision: its author is not known) -- and joins the core of a role set without `edit`,
  as `ppt_compare_slides` does; `ppt_manage_slides find_by_title` is `review`'s; measuring
  with `ppt_add_shape` or `ppt_add_table` stays with the tool, `edit`. No deck tool settles
  tracked changes, so `accept` adds nothing to a deck toolbox. The default, every role,
  sends the definitions byte for byte as before (core 3,556, every definition 12,926
  estimated). A reviewer (`["review"]`) is sent 15 tools, the core 2,204 estimated (about
  3,262 counted by the proxy), every definition 4,452; `["review", "resolve"]` 2,212 and
  4,460 -- guards `REVIEW_CORE_GUARD` 2,215 and `REVIEW_ALL_GUARD` 4,465
  (tests/test_tools_roles.py). Claude's strict set for a reviewer: `ppt_comments` and
  `ppt_manage_slides` (find_by_title only); the default's and `["review", "edit"]`'s are
  unchanged. The online check counts both reviewer cores and sends their strict tools.
- A run of like slides compared (round 7, L3): `ppt_compare_slides` (deferred, `ppt_slides`), library
  `Document.compare_slides` and `pptx_agent.edit.compare`, matches the slides' corresponding
  shapes -- placeholders by type and idx, then a unique name, then kind and nearest box --
  and lists per shape where the box, text size per level, text colour and typeface, fill
  or outline differ from the majority: near-misses (2 pt; a colour within 8 of 255 per
  channel) with a one-call `fix`, larger differences apart, where each value comes from
  (`slide`, `layout`, `master`) when the sources differ, and shapes missing on some slides
  or found on few. Measurement only. `ppt_read_slides` compact gains a `size` column, the
  effective size most of a shape's text is drawn at. The PROMPT names the tool after a run
  of like slides is built.
- The loaded core's budget is now 6,500 tokens as count-tokens counts them (raised from 6,000
  by the user on 2026-10-17); the offline proxy and the online check use it.
- A finished slide onto another layout (round 7, L2): `ppt_manage_slides` action
  `set_layout` with `layout` (`L3` or its name), library `Slide.set_layout`, does what
  PowerPoint's Layout menu does (measured on 53 made-up slides, round 7, A1-A9 and B2):
  empty placeholders go and the layout's are added empty (A6's form, the layout
  placeholder's name as on a new slide; PowerPoint writes "<kind> N" in its interface
  language); filled ones match by kind -- title or centred title; content, body or
  subtitle, the same type first; pic and tbl placeholders take no text; a picture a picture
  placeholder, else a content one -- with both sides sorted by idx and paired in order,
  never by name; a matched one takes the layout's type and idx (no `sz`) and *loses its own
  box*, also on the same layout again, its text, fill, outline and formatting kept; a
  picture moved to a picture placeholder (its own again too) gets a crop that fills it from
  the whole image, centred, replacing its own (an empty `a:srcRect` when the shapes agree);
  one moved into a content placeholder loses its crop and is drawn at its own size -- its
  pixels at the whole dpi its `pHYs` or JPEG density states, else 144 dpi (measured on a
  Retina Mac) -- shrunk to fit keeping its shape, never enlarged, centred, with no frame
  when it fills the box exactly; a table takes a table or content placeholder (either way),
  at the box's place and width, its columns and cells' left and right insets (91440 when
  unstated) scaled alike, its rows kept; a chart takes any content, table or picture
  placeholder and its box; dates, footers and slide numbers take the layout's of their
  kind keeping `sz`, empty ones too, and are never added (an empty one with no place goes);
  content with no place stays, idx 4294967295, its box written on it with x snapped to the
  nearer side (a table or chart its size kept); the placeholders gather into one block where the first was, in the layout's order,
  orphans last; other shapes and every relationship but the layout's untouched. The result
  lists where each placeholder went, the ones added and removed, the orphans and why
  (`no title placeholder left on L8 'Body'`) and the boxes dropped. Measured further on the
  sample and 46 more slides (round 7, A2 of the follow-up). One undo step. Every
  definition +36 estimated tokens (guard 12,725 -> 12,760), the core unchanged; the strict
  set changes on Claude: ppt_set_theme is sent non-strict, edit_smartart strict.
- A layout gets placeholders of its own (round 7, L1): `ppt_edit_master` action
  `add_placeholder`, with `type` (`body`, `content`, `pic`, or `title` on a layout without
  one), `box` (points) and `text` (the name; default `Text Placeholder <n>` and the like),
  writes a placeholder each slide on the layout fills -- boxes in fixed places for a run of
  like slides. Its `idx` is unique on the layout: the largest there plus one, at least 13,
  inferred from Office's bundled layouts (date 10, footer 11, slide number 12, the ones they
  add 13, 14, ...); PowerPoint's own choice could not be measured, and a duplicate idx,
  which PowerPoint accepts silently, would leave slides two placeholders to inherit from.
  The result gives its address (`L12.6`), `idx`, name and box, and the slides on the layout
  that lack it (`slides_without`). As in PowerPoint (measured, round 7, B) slides made on
  the layout afterwards get it empty, without a frame; slides already there do not, unless
  listed in `slides` -- then each gets an empty copy as PowerPoint's re-apply of the layout
  writes one (type and idx, empty `spPr`, one empty paragraph; a picture's without a text
  body) -- or later with the placeholder as `target` and `slides`. `ppt_add_slide` lists an
  added placeholder's `idx` and name; `ppt_add_picture` with an empty picture placeholder as
  `target` fills it: the picture keeps its `p:ph`, id and name, cropped to fill its box
  (drafting's form; PowerPoint's own is unprobed). Move, resize, rename, prompt or delete it
  as any layout shape (`L12.6`); table and chart placeholders are not added. A new slide's
  picture or table placeholder now has no text body and a content placeholder no
  `type="obj"`, as PowerPoint writes them. Library: `Layout.add_placeholder`,
  `Slide.add_layout_placeholder`, `Shape.insert_picture`. Every definition +132 estimated
  tokens (guard 12,595 -> 12,725), the core unchanged; the strict set unchanged.
- Date names for a region (round 7, L5; ooxml-edit 0.44.0, ooxml-common 0.19.0): a table's
  or a chart's `date_format` and a text fact's date pattern with month or day names
  (`d mmmm yyyy`) were refused in a locale such as en-BE or fr-BE; they now take the
  language's names, as Office shows them (measured in Excel for Mac, 2026-10-17: en-BE
  English, fr-BE French, de-CH German), the locale's separators and day order unchanged.
  A chart keeps the region's id where Excel was seen storing one (`[$-80C]` for fr-BE),
  else its language's (`[$-409]` for en-BE), and the render draws those names. A language
  with no measured names (pt-BR) is refused as before; Spanish regions are not the
  language's (measured): es-ES, es-MX (`[$-80A]`) and es have their own, others are refused.
  Tool definitions unchanged.
- A size set on a slide that overrides its layout's is a check fact (round 7, L4): `check`
  and the checks after a change list `overrides`, one entry per placeholder whose slide
  states a text size -- a run's `sz`, its paragraph's `a:defRPr` or the shape's own list
  style -- other than the one its layout gives it (the layout placeholder's list style,
  the master placeholder's or the master's text style, by the cascade `effective_size`
  reads): `{"shape": "261.2", "overrides": "size", "set": 26, "layout": 28}`, `set` a
  list (largest first) where the shape sets several sizes, and `levels: [{"level", "set",
  "layout"}]` where its levels take different layout sizes; with an `overrides_note`.
  Measurement, not a fault: `save_document` does not call it unresolved. Sizes are
  compared unscaled -- a stored `normAutofit fontScale` is PowerPoint's shrink, applied
  to both alike, not a size the slide sets. Not listed: a size equal to the layout's (it
  draws the same; a deck written by tools that restate every size would list every
  shape), a shape that is not a placeholder, text whose size only the presentation's
  default or PowerPoint's 18 pt gives, whitespace-only runs. Each entry carries its `fix`,
  the `ppt_format_text` item `{"target": "261.2", "size": 0}`: `size: 0` (new) removes the size set where it is
  given -- on a run its `sz`; on a paragraph its runs', end mark's and `a:defRPr`'s; on a
  shape or cell every paragraph's and its own list style's levels -- so the layout's (or
  master's, or the table's) applies; sizes from 1 to 400 as before, below 1 refused.
  (`size: null` cannot say it: an optional `null` is read as not given, as the OpenAI
  strict adapters send every unused option.)
  Library: `Slide.size_overrides`, `pptx_agent.edit.effective.size_overrides`,
  `size_overrides_json`, `slide_size`, `template_size`, `Paragraph.clear_size`,
  `TextFrame.clear_size`. `ppt_format_text`'s `size` takes 0, described: every definition
  +15 estimated tokens (12,574 -> 12,589, guard 12,595), the core unchanged (3,553); the
  strict set unchanged.
- An empty `items` list is a no-op with a warning, not a refusal (round 7, L7; ooxml-edit
  0.43.0's `Result.nothing_given`): `ppt_add_shape`, `ppt_set_text`, `ppt_format_text`,
  `ppt_set_shape`, `ppt_add_connector` and `ppt_comments` (other than `list`) given
  `items: []` change nothing, record no undo step and warn `items is empty: nothing was
  added` (written, formatted, changed, measured for `ppt_add_shape` with `measure`) --
  what a model sends after trimming a batch. `ppt_add_shape` still resolves its `slide`
  first, so a wrong one is still named; `ppt_comments` without `items` still needs them.
  The five arrays lose `minItems: 1`: the core -8 estimated tokens (3,561 -> 3,553),
  every definition -18 (12,592 -> 12,574); the guard stays 12,595. `ppt_arrange`'s
  `targets` keeps its `minItems: 1` (an action on no shapes is a mistake, not a leftover).
- `batch` runs a tool the application registered in the toolbox with these (round 7, L6;
  ooxml-edit 0.43.0), tested here with a made-up one; one the application dispatches
  itself is refused in the op saying to call it on its own.

- A chart title that states no font is a check finding (round 6, item 11; ooxml-common
  0.18.0): `check`, the checks after a change and `save_document`'s `unresolved` list
  `chart_title_font`, one entry per chart -- `{"chart": "259.4", "fix": {"action":
  "set_text_style", "target": "259.4", "part": "title", "style": {"font": "+mn-lt",
  "size": 18.62, "bold": false}}}` -- with a `chart_title_font_note`: "chart title states
  no font: PowerPoint draws it in Arial 18 pt". Measured on PowerPoint 16 for Mac,
  2026-10-16: a rich title with no paragraph `a:defRPr` and no face on its runs is drawn
  ArialMT, regular, at the run's size or 18 pt, whatever the theme's font and the
  chart-wide `c:txPr`; pptx2svg now draws it so. The fix is the one `edit_chart` call that
  states it: `+mn-lt`, the theme's body font as a reference, not a name; `bold: false`,
  because the call writes paragraph defaults and PowerPoint draws a title with those
  **bold** unless `b="0"` is stated (measured: `+mn-lt` and 18.62 pt without `b` came out
  Aptos bold 19 pt; with `b="0"` regular); and, where the title states no size, 18.62 pt,
  the size `edit_chart add` writes for a new title (ooxml-edit's `POWERPOINT_LOOK`; its
  titles state `b="0"`). A title that states a size is listed without one. Not listed: a
  title with paragraph defaults (the theme's face already), a new chart's title, an
  automatic title (the minor face, bold: measured), a title naming a face, a deleted one.
  Nothing is changed by itself. Library: `pptx_agent.edit.chart_text.title_font_fix`,
  `unstated_title_fonts`. Tool definitions unchanged.
- `render` takes layouts and masters (round 6, R11; ooxml-edit 0.41.0, pptx2svg's
  `ConvertOptions(templates=...)`): `slides: ["L2", "M0", 1]`, the addresses
  ppt_edit_master and the add tools take, in the order given. A layout is drawn as a new
  slide on it starts -- its background, the master's shapes unless `showMasterSp` hides
  them, its own shapes -- with every placeholder a grey dashed box holding its prompt in
  its text style and tagged with its type and `idx`, and a banner naming it; a master
  likewise with its own placeholders. A wireframe of pptx2svg's, chosen for a designer:
  PowerPoint draws no empty placeholder outside editing, and Slide Master view is not
  measured. The image is labelled `layout L2 'Title and Content'`, the result carries a
  `template_note`, and the cache keys a layout by its key. `describe` already lists the
  layouts with names and placeholders. In the library: `Document.render_svg/render_png`
  take `"L2"`, `"M0"`, a `Layout` or a `Master` among `slides`, and `Layout.render_png()`,
  `Master.render_svg()` draw one. Definitions: render's `slides` names the forms and
  `slides`/`pages` stop repeating the tool's "at most 4": the core +1 estimated token
  (3,560 -> 3,561), every definition unchanged (12,592); the guard stays 12,595. render's
  schema types are unchanged.
- A dot chart (round 6, R10; ooxml-edit 0.40.0): `edit_chart` `add` with `chart_type:
  "dot"` draws one marker per category on the value axis, no line -- averages on a fixed
  1-5 scale with their values is one call (`axis: "value"`, `scale: {"min": 1, "max": 5}`,
  `data_labels: true`). It is a native line chart, so PowerPoint edits it as one: each
  series' line off and a marker on (a 5 pt circle in the series colour, the marker
  PowerPoint gives a new scatter series, measured); `colors` colour the markers.
  `edit_chart read`, `ppt_read_slides`' compact view and the outline report any line chart
  whose series all have no line and a marker as `dot` (`Chart.is_dot`); `set_values` and
  `add_series` keep it one. Categories run along the bottom: the schema has no horizontal
  line chart, and a scatter chart has no category labels. The `chart_type` enum gains
  `dot` (+2 estimated tokens to every definition, 12,590 -> 12,592; the guard stays
  12,595; edit_chart is sent non-strict).
- A chart's dates read as dates (round 6; ooxml-edit 0.39.0): `edit_chart read` lists
  categories kept as serials under a date code as ISO dates (`2026-03-02`, not `46083`)
  with `category_format`, the code that shows them; a category is named by that date
  (`category: "2026-03-02"`), and one that is none is refused listing the dates. The
  outline's chart summary lists them so too. ISO, not the code's text: a model reads it
  whatever the locale, and it is the form `from` dates take. `render` draws them as
  PowerPoint does (pptx2svg on ooxml-common 0.17.0: `5 januari 2026`). No definition
  changes.
- The chart text check sizes an automatic title (a `c:title` with no text, which
  PowerPoint shows as the series' name) as PowerPoint draws it: its own `c:txPr` size,
  else 1.2 times the chart-wide size rounded to the point (8, 10, 11 and 24 pt give 10,
  12, 13 and 29), else 18 pt -- measured on PowerPoint 16 for Mac, 2026-10-16. It was
  sized as a rich title (the master's text styles, 18 pt). A rich title with no size
  stays 18 pt whatever the chart-wide size (measured).

- Date formats (round 6, R9; ooxml-edit 0.38.0, `ooxml_edit.dates`). Excel's date tokens
  (`d dd ddd dddd m mm mmm mmmm mmmmm yy yyyy`, either case), everything else written as
  given; month and day names measured in Excel for Mac, 2026-10-16, for en-US, en-GB,
  nl-NL, nl-BE, de-DE, fr-FR, es-ES and it-IT; another locale refuses a name token and
  takes the numeric ones.
  - A reference in any text tool takes a date pattern: `{{d:events/#1/when:d mmmm yyyy}}`
    is `2 March 2026`, `2 maart 2026` in nl-BE; `:dd/mm/yyyy` is `02/03/2026` in every
    locale (fixed text). A date pattern on a non-date and a number format on a date are
    refused, naming the other. The prompt says so in one clause.
  - `ppt_add_table` and `ppt_edit_table`'s `set_cells` from take `date_format`: the dates
    of the columns placed in that pattern; refused without `from`, or when no column placed
    holds a date.
  - `edit_chart` add from takes `date_format`: the category dates are kept as dates (serials)
    in the pattern's Excel code for the session's locale (`[$-813]d\ mmm\ yyyy`), in the
    chart and in its workbook, on a text axis (one band per date); PowerPoint shows the
    code's `/` as the viewer's date separator and the names by the prefix (measured).
    `set_values` and `add_series` from match a date column to such categories. Not yet
    drawn by pptx2svg: `render` shows the serials (46083), as `edit_chart read` lists them.
  - Without a pattern nothing changes: dates are written in the locale's day order.
  - Definitions: +84 estimated tokens to every definition (12,506 -> 12,590), none to the
    core (3,560); the guard rises to 12,595. The strict set is unchanged.

- Slide numbers by reference (round 6, R8): `{{slide:s:262}}` -- or `{{slide:$results}}`,
  a ref to a slide -- in any text tool's text (`ppt_set_text`, `ppt_add_shape`, a table's
  `data` and `set_cells`, `replace_text`'s `replace`) writes that slide's number, kept
  current for agenda and divider slides. The deck's own reference (ooxml-edit 0.37.0,
  `DocumentFormat.own_facts`), kept as a text fact like a dataset value's
  (`UVRT_TEXT_FACTS`, `source` `slide:s:262`, `slide` 262), listed in `data.facts`.
  - The number is the one the slide's slide-number field shows: its position plus
    `p:presentation@firstSlideNum` minus one (as pptx2svg measured the field), hidden
    slides counted as the field counts them.
  - Kept current: at the end of every outermost `Document.batch` -- every tool call, and
    every library call that adds, deletes, moves or duplicates slides -- the deck compares
    its slide order with the one it last numbered for and, when it changed, rewrites the
    numbers that moved, in the same undo step (undo takes both back). The text is
    rewritten as a text tool writes it, so the run keeps its formatting, and the other
    facts in the text move with it. The checks list each (`slide_numbers`: `shape`,
    `slide`, `text`, `was`). `Document.update_slide_numbers()` rewrites them all;
    `Document.save`, `save_as_template` and `save_document` call it first (its changes in
    `save_document`'s `slide_numbers`), so a deck PowerPoint reordered is caught on save.
  - A reference whose slide was deleted keeps its last number and is marked `gone`, so a
    slide later given the same id (a reopened deck hands out a deleted top id again) is
    never taken for it; `check` and `save_document` list it as `missing_slides` ("slide
    s:262 no longer exists: the text keeps its last number, 3"), counted in `check`'s
    summary.
  - Refused, listing the slides: `{{slide:3}}` (says which slide is number 3), a shape
    (`{{slide:257.2}}`), a slide that is not there, a document handle or a number format.
  - Not kept current: speaker notes and SmartArt nodes (they keep no facts), shapes copied
    to another deck (their slide facts are dropped; the text stays), and an edited number
    (its fact is dropped as any edited fact is). PowerPoint has no field that shows another
    slide's number, so in a deck edited in PowerPoint the number is plain text and stays
    stale until this library next changes its slide order or saves it.
  - The prompt fragment names the syntax in one sentence; no definition changes (every
    definition 12,506, core 3,560 estimated).

- A minimum text size per kind, tables grouped, chart text checked (round 6, R1). 380 of
  402 `small_text` entries in a 46-slide deck were table cells the brief allowed smaller.
  - `deck_format(min_text_size=...)` also takes a mapping, `{"body": 12, "table": 10,
    "chart": 10}`: `body` the text of shapes, text boxes and placeholders, `table` table
    cells', `chart` a chart's title, axis titles, axis labels, data labels and legend. A
    kind the mapping leaves out (or gives `None`) is not checked; an unknown kind, an
    empty mapping or a size outside 1 to 400 is refused when the format is made, naming
    the kinds. One number is every kind's minimum, as before -- charts included now.
  - `small_text` lists a table once: `{"table": "257.4", "cells": 30, "size": 9.0,
    "min": 10, "from": "the run"}` -- how many cells are below, the smallest size and where
    it comes from (the smallest, since it is what has to rise). A chart once, each part's
    smallest size, the part as `edit_chart`'s `set_text_style` takes it: `{"chart":
    "257.5", "min": 10, "parts": [{"part": "axis_labels", "size": 8.0, "from": "the
    chart's text properties"}]}`. A shape's entries stay one per size and source. The
    note names each kind's minimum, `(body 12 pt, table 10 pt, chart 10 pt)`, and says how
    a table's and a chart's entry read; `check`, the checks after every change and
    `save_document`'s `unresolved` all list it so.
  - Chart text sizes from the chart part (`pptx_agent.edit.chart_text`), the cascade
    pptx2svg draws with (`ooxml_common.chart.layout`): axis labels, the legend and data
    labels take the innermost `c:txPr` (a point's label, its series', the chart group's;
    the axis', the legend's), then the chart space's, then 10 pt; a title or axis title
    is DrawingML text, resolved as a text box's (run, paragraph, its `c:txPr`, its list
    style, the master's `otherStyle`, the presentation's default, 18 pt). Only what
    PowerPoint shows is checked: a stated title, axes not deleted and with tick labels,
    data labels that show something, a legend. A new PowerPoint chart's labels are
    11.97 pt, so a 12 pt chart minimum lists every new chart.
  - `Slide.text_below(points)` takes the mapping too and lists chart text;
    `SmallText` gains `kind`, `shape` (a cell's table) and `part` (a chart's).
    `effective.text_minimums`, `effective.small_text_json`.
  - Definitions unchanged: it is the application's setting.

- Slides by id wherever slides are named (round 6, R6). `ppt_read_slides slides:[278]`
  said "no slide 278": slide lists took positions only, render and check ids too.
  - Every `slides` list takes a number from 1, `s:<id>` or a `$ref`: `ppt_read_slides`,
    `ppt_edit_master` (set_footer), `ppt_comments` (list), and from ooxml-edit 0.36.0
    `find_text` and `replace_text`, as `render` and `check` did. `ppt_comments`' list
    read a bare number as an id before; it is a position now, as in every list.
  - A number past the last slide that is a slide's id is refused with the way to say it,
    never taken for that slide: "no slide 278 (the deck has 12); slide id 278 is slide 4:
    write 's:278' or 4". `s:4` when 4 is no id but a position: "slide 4 is s:259: write
    's:259' or 4". A `slide` argument (where a bare number is an id, `s:256`'s short
    form) given a position: "no slide id 2 ...; slide 2 is s:257: write 's:257'". `at` and
    `to` (positions to put a slide at) given an id: "position 278; from 1 to 13; slide id
    278 is slide 4: ...". `tools.common.id_hint`.
  - Definitions: `ppt_read_slides`' slides are strings with `orInteger` (as render's),
    the core +18 estimated (3,542 -> 3,560), every definition +29 (12,477 -> 12,506); the
    guard rises to 12,510.
- Slide ids near the top of the range (round 6, R12; measured with PowerPoint for Mac on
  2026-10-16): once 2,147,483,647 is taken, new slide ids continue from 256, the lowest
  free, exactly as PowerPoint does -- a deck whose slide is 2147483641 gets 2147483642 to
  2147483647, then 256, 257, ... -- and no existing slide is renumbered. The order was
  already this; what changed is that an id past the top is also never one handed out or
  deleted earlier in the session (it used to be the lowest not in use, so a deleted 256
  came back): the in-session rule holds there too. PowerPoint hands a deleted id out
  again; this does not while the deck is open.

- Forgiving the model's small mistakes (round 6, R2, R3, R4, R7), each read with a line in
  the result's `warnings` and no change to any definition:
  - Text and paragraphs together (`ppt_set_text`, `ppt_add_shape`, measuring too): when
    the paragraphs' text -- runs joined, paragraphs by `\n`, as they are written -- is
    `text`, the paragraphs are used ("items[0]: text and paragraphs say the same;
    paragraphs used -- give one of them"); when it is not, the refusal says where they part
    ("paragraph 1: text has 'Plan A', paragraphs[0] 'Plan B'", or the paragraph counts).
    `tools.common.one_text`, `paragraphs_text`.
  - `ppt_format_text` reads an item's `top` as `space_before` and `bottom` as
    `space_after` ("items[11].top read as space_before"): an item has no other top or
    bottom (the frame's are `insets.top` and `anchor`).
  - From ooxml-edit 0.35.0, tested here: a ref named `recNow` or `scale-note` is kept as
    `rec_now` / `scale_note`, `$recNow` read as `$rec_now` (refused when the folded name
    already names another shape); `functions.ppt_set_text` as an op's `tool` in a batch;
    a key one level off says where it belongs (`items[0].box.preset_name`: "preset_name
    belongs one level up, on items[0], not in box").

- SVG recolouring as PowerPoint writes it (round 5, T20b). A second round of measurements
  on PowerPoint for Mac (2026-10-15) covered what T20 left out; `Shape.recolor` now writes
  what PowerPoint writes in each case:
  - Every theme slot's class: `MsftOfcThm_<slot>_Fill_v2` for `MainDark1`, `MainLight1`,
    `MainDark2`, `MainLight2`, `Accent1`-`Accent6`, `Hyperlink`, `FollowedHyperlink`,
    `Text1`, `Background1`, `Text2` and `Background2` (`dk1`... are the Main slots,
    `tx1`/`text1`... the Text/Background ones), so every theme colour keeps its link; a
    tint or shade is still its value alone (not measurable by script).
    `svgpicture.THEME_SLOTS` and `theme_class()` replace `THEME_CLASSES`.
  - Shapes with no fill are filled too (outline icons included; the warning and the
    refusal of an outline-only SVG are gone, and `RecolorWarning` with them), and every
    shape gets PowerPoint's stroke attributes, its own stroke kept.
  - `recolor(line=, line_width=)`: PowerPoint's Graphics Outline -- a `_Stroke_v2` class
    (every slot measured) and rule and `stroke=` on every shape that has a stroke, fills
    left alone; a colour adds no stroke to a shape without one. A weight is converted to
    the SVG's units at the frame's size and strokes the shapes that had none in Text 1,
    PowerPoint's default outline (`MsftOfcThm_Text1_Stroke_v2`); with a colour too, in
    that colour (the two measured rules composed). A transparency, `"#FF6600 alpha=50%"`,
    is `stroke-opacity`, drawn once in the PNG (PowerPoint's looked doubled). With a fill,
    one style block and both classes.
    `ppt_set_shape`'s `line` `color` and `width` on an SVG picture do it (`dash` or
    arrowheads with them are refused; alone, or `color: none`, they are the picture's
    border as before); on a bitmap `line` stays its border.
  - An SVG's style sheet and `style` attributes are replaced, as PowerPoint replaces them,
    every declaration carried over as a presentation attribute of the element it applied
    to (so strokes draw the same); a selector beyond tags, classes, ids and descendant or
    child combinators, an at-rule, or a property with no attribute is refused. This
    replaces T20's fill in each shape's `style`.
  - A transparency, `"accent2 alpha=50%"`, is `fill-opacity="0.5"` (refused before); the
    PNG fallback draws it once (PowerPoint's own fallback looked to apply it twice for an
    RGB colour).
  - A picture sharing its SVG with others on the slide is split as PowerPoint splits it:
    the recoloured one keeps its relationships and parts, the others get copies (T20 gave
    the recoloured one new parts); shared with another slide, it still gets its own.
  - Gradient fills become the solid fill (the gradient stays, unreferenced); `use`
    elements and a `symbol`'s shapes are filled.
  - Tools: `ppt_add_picture`'s description says `fill and line` recolour an SVG (+3
    estimated tokens for every definition, 12,474 -> 12,477, within the 12,480 guard); the
    core and the strict set are unchanged.

- Brand assets and recolouring (round 5, T20; ooxml-edit 0.34.0). Production shipped two
  tools of its own over a brand icon set (about 2,800 SVGs with a keyword index), and
  `Picture.replace_image(svg=)` had no tool, so a highlighted icon was inserted again.
  - `Shape.recolor(color)`: an SVG picture's shapes filled with one colour as PowerPoint's
    Graphics Fill does it, measured on PowerPoint for Mac (2026-10-15): the SVG rewritten
    in place (`fill` and `fill-opacity="1"` on every shape, no-fill and `currentColor` ones
    too; for accent 2 also PowerPoint's class and rule, `MsftOfcThm_Accent2_Fill_v2`, which
    keeps the theme link), the PNG fallback drawn again, the `p:pic` kept. A theme colour
    is resolved against the slide's theme and colour map; other slots' classes are not
    measured, so their value alone is written. Outline shapes (fill `none`) keep their
    colours (`svgpicture.RecolorWarning`); a bitmap, an outline-only SVG and a colour with
    alpha are refused. Parts another picture shares are not touched: this one gets its own.
  - Tools: `ppt_set_shape`'s `fill` on an SVG picture recolours it -- PowerPoint's own name
    for a graphic's recolour; on a bitmap picture it stays the picture's background fill,
    as before (PowerPoint's Fill of a raster picture; only a graphic has Graphics Fill).
    `none` and `inherit` work as before. No new parameter: the core is unchanged.
    `ppt_add_picture`'s description says so (+9 estimated tokens for every definition,
    12,465 -> 12,474; the guard rises from 12,470 to 12,480).
  - `deck_format(assets=catalogue)`: an application's asset catalogue (`FolderCatalogue`
    over a folder and a JSON or CSV index, or any object with `search` and `get`). With
    one the toolbox offers `ppt_find_asset` (deferred, `ppt_objects`; ids, names and
    keywords for words) and `ppt_add_picture` takes `asset` in place of `image`, to insert
    or replace; without one neither is sent (with one: +141 estimated tokens, all
    deferred; the core unchanged).

- Ids are never handed out twice while a deck is open (round 5, T9). Deleting shape
  `256.3` and adding one gave the new shape `256.3`; deleting slide 257 and adding one gave
  the new slide 257 -- so a reviewer's finding or an agent's note about the old one silently
  pointed at the new one.
  - Shapes: PowerPoint's rule, measured with PowerPoint for Mac on 2026-10-15 -- the lowest
    `cNvPr@id` from 2 that the slide has not had since the deck was opened (every id on it
    then, every id handed out or deleted since). Of 2..6, delete 6 and add: 7, not 6; of 2,
    3 and 7, add four: 4, 5, 6 and 8. Layouts and masters likewise.
  - Slides: one above the highest `sldId` seen since the deck was opened, at most
    2,147,483,647 (ECMA-376 `ST_SlideId`), then the lowest free from 256 (round 6, R12,
    above). This differs on purpose from PowerPoint, which reuses a deleted top `sldId` in
    the session (measured the same day).
  - The memory is the `Document`'s, outside what undo restores: an id undone, or added in a
    batch or tool-call savepoint that rolled back, stays taken; a measuring copy
    (`copy_of`) carries it on. Nothing is written to the file: after a save and reopen only
    the ids in it count, as in PowerPoint. The definitions and prompt are unchanged.

- Figures in text keep their source (round 5, T4; ooxml-edit 0.33.0). Tables and charts
  kept where their values came from, text did not: a card saying "Average 2.2 across 41
  items" had no record of the 2.2, and writers expanded their own placeholders first.
  - `ppt_set_text` (text and runs), `ppt_add_shape`, `ppt_add_table`'s `data`,
    `ppt_edit_table`'s `set_cells` and `replace_text`'s `replace` take references,
    `{{d:by_topic/door/mean}}` or `{{t:checks/N-1/rating}}`, `:0.0` after one to round:
    the value is written in the session's locale (`2,2` in nl-BE) and the result's
    `data.facts` lists each with its sources. `\{{` writes one literally; `{{name}}`
    stays as it is; a reference to no single value refuses the call, changing nothing.
  - The deck keeps each value as a fact -- the record's fields (`source`, `format`,
    `text`, `document`, `version`, `sources`) and its place, `p` and `at` (a table's
    `cell` too) -- in a `UVRT_TEXT_FACTS` tag of the shape's tags part
    (`p:nvSpPr/p:nvPr/p:custDataLst/p:tags`; a table's frame, beside its own record).
    `Document.provenance()` and `session.provenance(doc)` list them (`facts`) while their
    characters are their text: an edit keeps the facts it does not touch, moved, and drops
    the ones it does; a table's row and column inserts and deletes move or drop its cells'
    facts; and reading skips a fact whose text is no longer where it says, whoever edited
    it. Undo takes them with the text; copies take their own. Speaker notes and SmartArt
    take the values but keep no facts.
  - Not measured: that PowerPoint keeps a tag on a `p:sp` (it was measured on a graphic
    frame, 2026-10-14). The prompt: one sentence on references in the deck fragment (197
    characters, about 57 estimated tokens). The definitions are unchanged (core 3,542,
    every definition 12,465; guards as they were); the strict set is unchanged.

- A chart added with its look in one call (round 5, T2; ooxml-edit 0.32.0). Styling one
  new chart took a writer six turns. `edit_chart`'s `add`, which took the frame (`box`),
  scale, gridlines, legend position and number format already, also takes `data_labels:
  true`, `colors` (each series' colour in order, a pie's slices'; filled, lined or as
  markers as each kind is drawn) and `style` with `part` (the text: font, size, bold,
  colour). The chart is byte for byte the one `add` and the separate `show_data_labels`,
  `format_series` (`format_point` for a pie) and `set_text_style` calls write, tested
  for column with a line series, line, scatter, pie and filled radar; one undo step, and a
  refused look adds no chart. The definitions: 62 estimated tokens in every definition
  (12,403 -> 12,465; the guard 12,405 -> 12,470), none in the core (3,542). The strict set
  is unchanged.

- Dense slides read in brief (round 5, T10). Reviewers read slides of up to 118 shapes, and
  `ppt_read_slides` with `geometry` gave every text in full.
  - `detail: "compact"`: one row per shape under a header, `columns` = id, kind, box,
    fill, text, group; back to front, as geometry orders them. The kind is geometry's,
    with a graphic frame named `table`, `chart` or `smartart`; the box `[x, y, w, h]` in
    whole points; the fill as drawn (resolved hex, else `gradient`, `image`, `pattern`);
    the text's first eight words, then `… (23 words)`. A table gives `3×4: ` and its first
    cell's words, a chart `bar, 2 series`, a group `3 shapes`; a group's members name
    it in the last column, so tile grids read as tiles. Pages of 300 rows.
  - Measured on a made-up 111-shape slide (24 three-shape tiles, 8 connectors, a table, a
    chart, 4 long text boxes): geometry 29,647 characters over two pages, compact 8,480 in
    one (29%). The header-and-rows encoding is 23% smaller than the same records as
    objects (8,282 against 10,724 characters), so rows it is.
  - The definitions: `compact` in the `detail` enum and nine words of description (the
    svg view's "compact" dropped so the word means one thing) add 16 estimated tokens to
    the core (3,526 -> 3,542, about 5,242 counted by the proxy) and to every definition
    (12,387 -> 12,403; the guard 12,390 -> 12,405). The strict set is unchanged.

- Tile and card grids in one call (round 5, T5; the user brought grid back as a
  `ppt_arrange` action, TOOLS-ROADMAP D13 amended). Writers drew grids by hand -- one
  of 41 tiles -- computing every box, the main source of their layout mistakes.
  - `ppt_arrange` `action: "grid"`: the targets, in the order given, row by row in
    `columns` cells across (rows follow, or `rows`), `gap` points apart (`gap_y` between
    rows, if different), filling `box` or, without one, the slide's content area
    (`Slide.content_area`, as `align` and `distribute` take it). Each shape is sized to
    its cell; a picture keeps its aspect, as large as fits, centred in its cell. The
    result lists each target's new box and the area.
  - `action: "flow"`: the targets keep their size and wrap left to right in cells as large
    as the largest, at most `columns` across.
  - With `$ref`s from `ppt_add_shape` in the same `batch`, a 40-tile grid is one call and
    one undo step. Refused: `columns` under 1; gaps that leave no room for the cells,
    more targets than `rows` x `columns`, or flowed rows past the area's foot, each saying
    what to change; targets on different slides; grid parameters on other actions.
  - Library: `edit.layout.grid` takes `fit="fill"` (shapes to the cell, pictures by
    aspect) and `edit.layout.flow` is new; refusals say what to change.
  - The definitions: `gap_y`, `columns`, `rows` and `box` on the deferred, non-strict
    `ppt_arrange` add 162 estimated tokens to every definition (12,225 -> 12,387; the
    guard 12,230 -> 12,390), none to the core (3,526). The strict set is unchanged.
- A long table continued on the next slides, and fewer rows of a source (round 5, T3;
  ooxml-edit 0.31.0, xlsx-agent's row ranges). A writer wanted rows 1-4 of a 42-row
  table on one slide: `rows: 5` was refused ("from needs 42") and a row range was not an
  address.
  - `from` takes a row range: `t:items/#1:#9` (rows 1 to 9, from 1, the last included;
    the workbook's grammar) or `d:by_region/#10:` (row 10 to the last; ooxml-edit), each
    value with its sources.
  - `rows` fewer than the source is refused saying how to place fewer: "rows is 10, but
    from has 40 rows and a header: place fewer with d2/t:items/#1:#9, continue: true to
    go on over the next slides, or leave rows out (nothing is cut)", the row range as
    `valid_options`.
  - `ppt_add_table` with `continue: true` places every row: the pages measured as
    `measure: true` measures them, the first on the target slide, each next one on a new
    slide right after it, on the target's layout, its title the target's title text as it
    is (no "(cont.)": the model may retitle), its other empty placeholders deleted; the
    same box, the header row repeated. Each table's rows are set to their measured
    heights (a box's height shared evenly among uneven rows would draw a page taller than
    measured). One undo step. The result lists `pages` -- slide, table, source rows,
    height and `from` -- and `created` the new slides and tables; each table keeps the
    record of its own rows. Refused with `rows` (every row is placed), on a layout or
    master, and with no width.
  - A table record's `first_row` is the table row of the first source row placed, the
    n-th placed at `first_row + n - 1`: source row n when every row is placed, as before.
  - The definitions: `continue` on the deferred, non-strict `ppt_add_table` adds 29
    estimated tokens to every definition (12,196 -> 12,225; the guard 12,200 -> 12,230),
    none to the core (3,526). The strict set is unchanged.
- Measuring a table before placing it (round 5, T13): an agent no longer places a table
  to learn it needs four slides.
  - `ppt_add_table` with `measure: true` adds nothing -- no version, no undo step -- and
    returns each row's height as PowerPoint draws it (`heights`, the header first), the
    table's `height`, whether it `fits`, and its `pages`: the rows below the header, from 1
    (with `from`, the source rows), that fit each page with the header row repeated, and
    each page's table height (`[{"rows": "1-9", "h": 309.6}, {"rows": "10-18", ...}]`). A
    page is the box's `h`, or the slide's content area when `h` is 0; a row too tall for a
    page gets one to itself and is listed in `too_tall`. It takes everything an add takes:
    `from`, `from_columns`, `header`, literal `data`, `style`.
  - `ppt_add_table` takes `size` (every cell's text size, points, empty lines too) and
    `widths` (column widths, points), adding and measuring alike.
  - `Slide.measure_table(data, width=, height=, style=, size=, widths=, header=)` is the
    library call, a `TableMeasure` (`heights`, `pages` as ranges of table rows,
    `page_heights`, `fits`, `too_tall`); `pptx_agent.edit.fit.paginate` splits row heights
    into pages; `Table.set_text_size(points)` sizes a table's text. The table is built on a
    copy of the deck by the same code an add uses (`edit.fit.build_table`) and measured as
    `Table.drawn_row_heights` measures a placed table, so a table placed with a box `h` of 0
    is drawn at exactly the measured heights.
  - The definitions: `measure`, `size` and `widths` on the deferred, non-strict
    `ppt_add_table` add 77 estimated tokens to every definition (12,119 -> 12,196; the guard
    12,120 -> 12,200), none to the core (3,526). The strict set is unchanged.
- Text colour as drawn and inherited text sizes against a minimum (round 5, T12), none of
  it in the definitions: the tool definitions, their estimated tokens and the strict set
  are unchanged.
  - `Run.effective_color`: the run's colour resolved to RGB through the chain
    `effective_size` reads -- run, paragraph, the shape's list style, the layout and
    master placeholders, the master's `titleStyle`/`bodyStyle`/`otherStyle`, the
    presentation's default -- and, for text outside a placeholder, a shape style's
    `fontRef` colour and a table cell's table-style text colour (by region: header and
    total rows, first and last columns, bands, corners), each where pptx2svg measured it
    to sit (ECMA-376 Part 1, 21.1.2.3, 20.1.4.1.17, 20.1.4.2). A theme colour goes
    through the slide's colour map (`clrMap`, `clrMapOvr`) and theme with its modifiers
    applied, as `Color.resolve` does; a hyperlink with no colour of its own is the
    theme's `hlink`; `None` for text in no solid colour. `Paragraph.effective.color` is
    the first run's.
  - PowerPoint's 74 built-in table styles' text colours are in
    `pptx_agent.edit.table_text_colors`, compiled from pptx2svg's measured catalogue by
    `tools/derive_table_text_colors.py` (PowerPoint does not write a built-in style into
    `tableStyles.xml`): a default table's header reads white, its body `dk1`. A deck's
    own style in `tableStyles.xml` comes first.
  - `Run.effective_source("size" | "color")` says where the value comes from: `"the
    run"`, `"layout 'Title and Content' content placeholder"`, `"the master's
    bodyStyle"`, `"table style 'Medium Style 2 - Accent 1' firstRow"`, `"... at 90%
    autofit"`. `Slide.text_below(points)` lists the shapes and table cells whose text is
    drawn smaller, with size and source.
  - The application's minimum text size, `deck_format(min_text_size=12)` in place of
    `FORMAT` (`Toolbox(TOOLS, formats=[deck_format(min_text_size=12)], ...)`): `check`,
    the checks after every change and `save_document` report `small_text` --
    `{"shape": "256.3", "size": 9.0, "from": "layout 'Title and Content' content
    placeholder"}` -- so a placeholder that inherits 9 pt from its layout is reported, not
    only text that states its size. App configuration, never a tool argument; without
    it, nothing is reported.

- `describe` lists the session's datasets (round 5, T11; ooxml-edit 0.30.0), none of it in
  the definitions: a deck's `describe` result gets `datasets` -- each one's id, columns,
  `types`, `rows` (a count) and `from` (`d1/t:Sales`, `d:by_rep`, or `application` for one
  the application kept), `stale`/`closed` when true -- so a figure placed from `d:<id>` is
  seen to have a source. Never a value; no key when the session has none.
- Dates from a source written one way (round 5, T18b; ooxml-edit 0.29.0), none of it in the
  definitions. `ppt_add_table` and `ppt_edit_table` `set_cells` from a source write a `date`, `datetime` or `time` column's ISO
  8601 text -- a workbook's date column through `t:`, a derive's dates, a dataset labelled
  `date` -- in the session locale's day order, as a Python date already was (`1/5/2026`
  en-US, `5/1/2026` nl-BE), so one deck no longer mixes `1/3/2026` and `2026-01-20`;
  unlabelled ISO text is written as it is. `edit_chart` categories from such a column are
  written the same way, and `set_values` matches its rows to categories written ISO (an
  older deck) or in the locale. The kept provenance names cells, never values:
  unchanged. Needs ooxml-edit 0.29.0.

- Fewer wasted turns on names a model naturally writes (round 5, T6-T8; ooxml-edit
  0.27.0), none of it in the definitions: the estimated tokens are unchanged (core 3,526,
  every definition 12,119 by the guard's count) and so is the strict set.
  - Colours: PowerPoint's names for the theme colours are read as the scheme names --
    `text1`, `text2`, `background1`, `background2` as `tx1`, `tx2`, `bg1`, `bg2`, and
    Word's `dark1`...`light2`, `hyperlink`, `followedHyperlink` -- in any case and with a
    space before the number (`"Text 1"`, `"Accent 1 lumMod=75%"`), wherever a colour is
    taken (`Color.parse`, `Color.theme`, so every tool) and in charts. A colour that is
    none still lists the scheme names, and says Office's are read as them.
  - `autofit: "shrink"` is read as `normal` and `"resize"` as `shape`, with a warning
    (`items[0].frame.autofit 'shrink' read as 'normal'`): `normal` is `a:normAutofit`,
    whose `fontScale` ECMA-376 Part 1, 21.1.2.1.3, describes as decreasing the font size
    "in order to auto-fit text within a bounding box" (PowerPoint's "Shrink text on
    overflow"); `shape` is `a:spAutoFit`, 21.1.2.1.4 ("Resize shape to fit text"). An
    autofit close to a mode says "did you mean", as every enum now does.
  - `ppt_add_table` and `ppt_edit_table` read `columns` given as names (a list of
    strings that are not numbers) as `from_columns`, as `edit_chart` names them;
    `edit_chart` reads `from_columns` as `columns` and, adding, `slide` as `target`.
  - `text` with `paragraphs: []` (or `text: ""` with paragraphs) is no longer "both": the
    empty one is left out (`common.given_text`).
  - Refusals say what would do: an unknown argument close to a real one says "did you
    mean"; `key` on `ppt_set_text` and the other setters says keys are for the tools that
    create something and the setter is safe to repeat; a ref name with capitals or `-`
    says the rule in words and a name that would do (`catChart`: `cat_chart`).

- `batch` applies its ops one by one by default (ooxml-edit 0.26.0, round 5 T1): a failing
  op -- a wrong shape id, an enum the schema refuses, a `$ref` that names nothing -- is
  skipped with its own error and the others still apply as one undo step; `data` lists
  each op's outcome with `applied` and `failed` counts, and the summary names the ops to
  resend. A `$ref` a failed op would have made says which op failed. `atomic: true` keeps
  the all-or-none batch. The deck's `restored` hook (`_reset_caches`) now also runs after a
  failed op is rolled back inside the batch. The definitions grow by 22 estimated tokens
  (core 3,504 -> 3,526, about 5,218 counted by the proxy; every definition 12,096 ->
  12,119, guard 12,100 -> 12,120); the strict set is unchanged.
- Source addresses in the deck: what a table's or chart's `from` says is now kept in the
  deck, not only in the result (ooxml-edit 0.25.0's `ooxml_edit.provenance` record: the
  source without the session's document handle, the source document's name, its version,
  and per column -- or category and series -- the rows placed and their sources). It goes
  in the graphic frame's tags part, the place PowerPoint for Mac kept through open, edit
  and save (measured 2026-10-14): `p:nvGraphicFramePr/p:nvPr/p:custDataLst/p:tags r:id` ->
  a slide relationship of type `.../relationships/tags` -> `ppt/tags/tagN.xml`
  (`application/vnd.openxmlformats-officedocument.presentationml.tags+xml`) holding
  `<p:tagLst><p:tag name="UVRT_PROVENANCE" val="{json}"/></p:tagLst>`; the name is upper
  case, as PowerPoint's object model writes tag names. `p:custDataLst` goes in its schema
  place (before `p:extLst`); other tags on the frame stay, and a tags part shared with
  another frame is copied before it is written. Written by `ppt_add_table` and
  `ppt_edit_table`'s `set_cells` with `from` (`call.keep_provenance`) and by `edit_chart`
  with `from` (the format's `store_provenance`; the chart part keeps its own copy), in the
  call's undo step; read by `Session.provenance(doc)` and the new `Document.provenance()`
  -> `{frame address: record}` (`pptx_agent.edit.provenance`; a record that does not read
  is skipped with a `ProvenanceWarning`; a chart frame without the tag falls back on its
  chart part's record). A record is never left untrue: a cell of a table's block written
  without a source (`set_cells`, `ppt_set_text`, `replace_text`, `merge`) drops that
  column's entry, the last one the record; a row inserted or deleted above the block moves
  it, one inside it (its header too) drops the record, one below changes nothing; a column
  inserted or deleted moves the entries and drops the deleted column's. `edit_chart`'s own
  drops (ooxml-edit) drop the tag too, and with the last tag the part and its relationship
  go. Copies are their own: `Shape.duplicate` (`ppt_arrange` duplicate) now copies a
  frame's per-shape parts -- tags, and also a chart (with its workbook) and a diagram,
  which a duplicate used to share with the original -- as `copy_shapes` and
  `duplicate_slide` already did; deleting a shape or a slide leaves no tags part behind.
  No tool definition changes (12,096 estimated tokens, as before); `strict_problems` stays empty; the
  goldens are unchanged. ooxml-edit 0.25.0 is the floor.
- Tables from data (X1): `ppt_add_table` and `ppt_edit_table`'s `set_cells` take `from` --
  a dataset `d:<id>` or another open document's table `t:<name>`, as ooxml-edit 0.22.0's
  `edit_chart` does -- with `from_columns` (the source's columns by name, in order; default
  all) and `header` (the header row's texts; `[]` for none; default the column names). Every
  source row is placed; numbers are written as chart category labels are (General, the
  session locale's decimal separator), dates as the source gives them. `ppt_add_table`'s
  `rows` and `columns` are optional with `from` (the table fits it); `set_cells` writes
  from row `index`. A source too big for a table (200 rows with the header, 50 columns,
  5,000 cells) or for the table written into is refused, never cut. The result's
  `data.from` gives the source, its document and version, the header's and first row's
  table rows, and per placed column its table column, source rows and their sources;
  nothing of it is saved in the deck. Every definition grows by 196 estimated tokens
  (11,897 -> 12,093; the guard 11,900 -> 12,100), the core not at all; ppt_add_table, now
  with nine optional parameters, is sent non-strict and ppt_set_theme strict in its place.
  ooxml-edit 0.22.0 is the floor.

- The user's locale (ooxml-common 0.15.0's `Locale`, ooxml-edit 0.19.0's
  `Toolbox(locale=...)`): `Document.locale` and `Document.new(locale=...)`, set from the
  session for every deck that joins it. Every render passes it to pptx2svg
  (`ConvertOptions(locale=...)`) -- `Document.render_svg`/`render_png`, the agent view, the
  `render` tool's worker process (a subprocess worker too; the locale keys its cache) and
  the text measurement behind `check`. A new chart's `c:lang` and text, a chart title's
  runs, a new deck's language and new text in a deck that states no language take the
  locale's language where they took en-US. en-US without one, never the server's: the
  output is unchanged. No tool definition changes.
- A new date field's cached text (Header & Footer's `date="auto"`) is what PowerPoint draws
  for the field's format and language -- pptx2svg's measured `DATE_FORMATS` -- where it was
  a guess (`M/D/YYYY` for en-US, `D/M/YYYY` for every other language): en-US `datetime1`
  is `M/d/yy` (`1/5/27`), nl-NL `05-01-2027`; a language without a table takes the
  locale's, else en-US's, as pptx2svg draws it. Only the cache changes; PowerPoint redraws
  the field.
- A date scale's tick labels (`DateScale.ticks`) name months and weekdays themselves
  instead of through `strftime`, whose names followed the process's `LC_TIME`: English, as
  before under the C locale, or with `language=` the names pptx2svg measured from
  PowerPoint's date fields (nl, de, fr). PowerPoint's own date axes follow its interface
  language, which no file or locale here states, so nothing picks a language for them.
- ooxml-edit 0.18.0 makes workbooks a shared-tool kind, and the shared definitions every
  deck request carries grow with it (`describe`, `find_text`, `new_document`'s `kind`,
  `save_document`'s `format`): the core 3,440 -> 3,504 estimated (about 5,186 counted by
  the proxy, within 6,000), every definition 11,844; the guard rises to 11,900. A deck
  still saves as pptx, potx or outline: a workbook format is refused with those three.
- A placeholder holding only whitespace now renders with the stray bullet PowerPoint draws
  for it (ooxml-common 0.13.0), so the render shows what `empty_placeholders` reports;
  one of empty paragraphs still renders nothing.
- An SVG picture's fallback PNG is drawn from the SVG at the size PowerPoint reads from its
  root (ooxml-common 0.12.0's `svgimage.with_pixel_size`), in place of this module's own
  rewrite: the same pixels for `px`, `pt`, `pc`, `in`, `cm` and `mm`, and now PowerPoint's
  for an `em` (12 px, or the root's font-size), a percentage or no size (the `viewBox`'s
  size; 500 px without one, where the placed size was used), and a Latin-1 or UTF-16 SVG
  is re-encoded rather than refused. The root's other attributes and the SVG's content are
  no longer re-serialised through lxml.
- Rendering in a daemonic process (a Celery prefork worker's child; ooxml-edit 0.17.0):
  the slide renderer is a registered worker task (`@worker_task`), so ooxml-edit's subprocess
  workers run it there -- in parallel, with deadlines that kill -- instead of in-process.
- Slide master and layout editing (production feedback round 3, G5), measured in PowerPoint
  for Mac 16. `deck.masters` / `deck.master()` give `Master` objects (`id` `M0`, `name`,
  `part_path`, `layouts`, `slides`, `shapes`); `Layout` gets `id` (`L2`), `master`, `type`,
  `slides`, `placeholder("body")`, `rename`, `duplicate` and `delete`. `Layout.shapes` and
  `Master.shapes` are now the editable `Shape` a slide has (they were read-only
  `LayoutShape` summaries, still importable), addressed `L<n>.<id>` / `M<n>.<id>` where `n`
  is the `sldLayoutId` / `sldMasterId` less 2147483648 -- ids PowerPoint keeps on save, as it
  keeps a slide's `sldId`; `deck.shape`, `deck.resolve` and the text API take them. Text,
  run and paragraph formatting, fill, position, delete, replace_image, and `add_shape`,
  `add_textbox`, `add_picture` (SVG too), `add_connector`, `add_table` on layouts and
  masters. `shape.set_prompt(text)` / `shape.prompt`: a layout placeholder's prompt, the
  first level written and `hasCustomPrompt="1"` set, as typing in Slide Master view does
  (typing any text into a layout placeholder sets it too; formatting does not).
  `deck.find_text(..., scope="slides" | "layouts" | "masters" | "all")` and
  `outline_blocks(scope=)` (`TextBlock.part`; a placeholder holding only a field is left
  out). `deck.set_footer(text, slide_number=, date="auto" | text | None, slides=,
  skip_title=)` as Insert > Header & Footer writes it (Apply to All and Apply), and
  `add_slide` then gives a new slide the layout's footers, as New Slide does.
  `add_layout`, `duplicate_layout`, `rename_layout`, `delete_layout(reassign_to=)` as Slide
  Master view does them (a layout in use is refused, as PowerPoint disables it).
  `shape.inherited_by()` lists what inherits from a layout or master placeholder; deleting
  one that something inherits from is refused. `deck.affected_slides(target)`.
- Tools: `ppt_set_text`, `ppt_format_text`, `ppt_set_shape`, `ppt_arrange` take `L2.5` /
  `M0.7`, and the add tools `slide: L2` / `M0`; every result lists the slides an edit
  `affects` (`checks.affects`) and checks them. `find_text` / `replace_text` take decks'
  `stories`: `layouts`, `masters`, `all` (ooxml-edit 0.16.0); a replace that finds nothing on
  the slides says when the text is on a layout or master. `describe` lists the masters, the
  layouts' ids, their placeholders' ids and custom prompts, and the text on them that is not
  a placeholder. The deferred `ppt_edit_master` (`set_prompt`, `set_footer`, `add_layout`,
  `duplicate_layout`, `rename_layout`, `delete_layout`). Undo by slide (`scope`) finds a
  change to the slide's layout or master and refuses it as `entangled`
  (`DocumentFormat.undo_shared`, ooxml-edit 0.16.0). Every definition 11,779 estimated
  (guard 11,800), the core 3,440 (about 5,091 counted); the strict set unchanged. Golden p17:
  a template made ready for 2027 in Dutch.
- SVG pictures (production feedback round 3, I1): `slide.add_picture` takes an SVG and
  stores it as PowerPoint 2016 and later store an inserted SVG, measured in PowerPoint for
  Mac 16: the PNG in `a:blip`, the SVG behind its `asvg:svgBlip` extension (`xmlns:asvg` on
  the element), a `ppt/media/imageN.svg` part (`image/svg+xml`) behind an ordinary image
  relationship, the picture named "Graphic N" with its aspect unlocked. The PNG fallback is
  `fallback=` or the SVG drawn at the placed size and `fallback_dpi` (300) by pptx2svg (an
  `ImportError` names `pptx-agent[png]` without it); the native size is the SVG's width and
  height, else its viewBox, at 96 dpi. The SVG is parsed as untrusted data first (no DTD,
  no entities, at most 16 MiB), stored once, and kept as given. `picture.vector` reads it,
  `picture.set_vector(svg | None)` attaches, replaces or removes it (one undo step), and
  `picture.replace_image(png, svg=...)` (or an SVG `image`) keeps both images in step. The
  outline marks the picture `picture svg`, the geometry `image.svg`. `ppt_add_picture`
  takes `image/svg+xml` blobs, to insert and to replace, and makes the fallback. In
  PowerPoint the result opens unprompted, draws the vector, and offers the Graphics Format
  tab (Graphics Fill, Convert to Shape).
- Align and distribute in the tools (round 3, A5): `ppt_arrange` actions `align` (`edge`,
  `to`: `shapes`, `slide` or `content_area`) and `distribute` (`axis`, `within`: `shapes`
  or `content_area`, optional `gap`) on its targets, through `pptx_agent.edit.arrange`; the
  content area is `Slide.content_area`. Each is one undo step and returns the boxes. For
  house rules that require equal spacing (GUIDANCE.md). The every-definition guard rises
  to 11,400 (11,309 estimated, +196), the core unchanged; ppt_arrange is now sent
  non-strict (eight optional parameters) and ppt_add_table strict in its place. Golden
  p16: the Halden approach slide, four phases with SVG icons spaced across the content
  area, 7 calls.
- Chart formatting (production feedback round 3, G1-G4; ooxml-edit 0.15.0): a chart's axis
  scale (a 1-5 maturity axis by 1, categories top-down for a ranked bar chart), gridlines,
  series and point colours, lines and markers, a column series drawn as a line (target
  markers over actual columns), chart text, and points labelled with their own text --
  optionally from the workbook, as PowerPoint's Value From Cells -- through `Chart` and
  `edit_chart`'s new actions; `slide.add_chart` takes `radar_filled` and `bubble`,
  `category_order`, `gridlines` and `bubble_scale`. A series and a point are found by name
  and label as `series_named` and `category_index` find them. The every-definition guard
  rises to 11,200 (11,113 estimated, +646), the core unchanged. Golden p15: a maturity gap
  chart and an effort-against-impact bubble matrix labelled R1-R6, 10 calls.
- The outline lists each shape once: `slide.shapes` lists a group and then its members, and
  `to_outline` (and `ppt_read_slides` `outline`, `outline_blocks`, `find_text`,
  `replace_text`) walked the groups as well, so every grouped shape came twice. A group's
  blocks now stand between `<!-- 256.5 group "Agenda item 1" -->` and `<!-- /256.5 -->`
  (docx-agent's closing form), nested as the groups are; `insert_outline` reads the marks
  as nothing. The other readers of `slide.shapes` (fit, collisions, layout facts, design
  facts, comments) already met each shape once, and a test now holds them to the same facts
  grouped or not. Production feedback round 3 (D3).
- Empty placeholders: `slide.empty_placeholders()` names the placeholders that hold
  nothing -- no text, only whitespace or only empty paragraphs, and no field; one that took
  a picture, table, chart or SmartArt holds it; date, footer, slide number and header left
  out; titles and subtitles counted. Measured in PowerPoint 16: an empty one shows "Click to
  add text" (or "...title", the content icons) while editing and no prompt in the export; a
  whitespace-only one a stray bullet, exported too; several empty paragraphs nothing; a
  placeholder's fill or outline is drawn either way. `slide.delete_empty_placeholders()`
  deletes them in one undo step, keeping an empty title unless `titles=True` and one that
  draws a fill or outline. The tools report them as `empty_placeholders` (`shape`, `type`,
  `idx`) in every changing call's checks and in `check` (with `fit`, the default), and
  `save_document` lists those left under `unresolved`; `ppt_manage_slides`
  `delete_empty_placeholders` deletes a slide's (A3).
- Table styles and Table Design flags: `deck.table_styles` (the deck's own from
  `tableStyles.xml`, then PowerPoint's 74 built-in styles, each `{id, name, builtin}`, the
  default marked), `table.style` (read, and set by name or id), `table.flags` and
  `table.set_flags(first_row=, last_row=, first_column=, last_column=, banded_rows=,
  banded_columns=)`; `add_table(style=)` takes a name too, and refuses an id neither the
  deck nor PowerPoint has. The tools: `ppt_add_table`'s `style`, `ppt_edit_table`'s
  `set_style` and `set_flags`, a table's `style` and `flags` in its results, and
  `describe`'s `theme.table_styles` (the default, the deck's own, how the built-in names
  go). Every definition 10,269 -> 10,467 estimated tokens; the core unchanged (A4). A
  golden, p14, builds a chart slide on a content layout and deletes its empty body, and a
  table in the template's own style without banding.
- `render` and `check` name slides by id as well as number: `slides` takes `s:257`, a
  `$ref` (the dispatcher replaces it) or a number from 1 (also written `"2"`, as a strict
  decoder writes it now that the items are strings), so a loop renders the slide it read
  even after another loop added or moved slides. Each image is still labelled with both,
  `slide 3 (s:257)`. A shape's address or an id the deck lacks is refused on `slides[i]`
  (`invalid_arguments` / `not_found`, listing the ids). Production feedback round 3 (A2).
- `render` rasterises, and `check` measures, a snapshot with the deck's lock let go: the
  bytes and version are taken under the lock, the worker draws them (or a copy of the deck
  opened from them is measured and validated) while other calls may edit the deck, and the
  images and facts are cached under the snapshot's version, which the result reports. An
  edit to slide 2 no longer waits for a render of slide 1 (the `a6` repro with worker
  processes: 333 ms -> about 60 ms; its own time alone). Inside a batch, unchanged. Needs
  ooxml-edit 0.14.0 (A6).
- Python 3.14 and 3.15: CI runs the suite on both, on Linux, macOS and Windows, and the
  classifiers declare them. `requires-python` stays `>=3.10`. Python 3.14 made
  `forkserver` Linux's default start method (`fork` before); the worker pool names `spawn`
  itself, so nothing changes, and a test now runs the render tool, with the application's
  font folders, in a worker under every start method the platform has. CPython 3.14's
  Windows builds deflate with zlib-ng, whose bytes differ from zlib's for the same entries
  (both valid; what a package holds is unchanged), so each golden transcript also records
  its packages' `content_sha256` (every entry's name, metadata and bytes, a chart's
  embedded workbook by its own entries; `tests/zip_content.py`), checked everywhere, and
  the archives' `sha256` is checked where deflate is zlib's.
- The application's own font folders, for the tools and the library: `Toolbox(font_dirs=...)`
  (or a session's own, ooxml-edit 0.13) sets `Document.font_dirs` on every deck the
  session opens or makes, and every render -- in the worker process too, the folders
  resolved where the toolbox runs and handed over -- and every measurement of text (fit,
  overflow, near-wrap, a table's row heights, the per-call facts, `save_document`'s and
  the design facts, `measure_text`) uses them: a face there is drawn with and, where
  pptx2svg's tables do not measure its family as itself, measured from. Without them
  `OOXML_FONT_DIRS` is read. The folders key `render`'s and `check`'s caches. No tool
  definition or prompt changes. Needs ooxml-common 0.8.0, ooxml-edit 0.13.0 and a
  pptx2svg with `ConvertOptions.font_dirs`.
- A table whose rows grow past the slide is reported. A row's stored height is only a
  minimum; `drawn_bounds` used the stored heights, so a 12-row table of wrapping text cut
  off at the slide's bottom passed every check. Rows are now measured with pptx2svg's
  table layout (`pptx2svg.table_row_heights`), an empty paragraph drawn as a line, and
  held to PowerPoint's PDF (`tools/table_rows_probe.py`, five tables, every row within
  0.1 pt). `Table.drawn_row_heights`, `Table.rows_fitting()` (`RowsFit`: how many rows fit
  above a line, to paginate a table) and an `off_slide` fact with `rows_past` and
  `rows_fit` in every changing call, `check` and `save_document`.
- `render` says which text its image leaves out for want of a font (`missing_glyphs`:
  face, script, sample; pptx2svg's `glyphs-missing`), with a note that the deck is
  unchanged. The README installs `pptx2svg-fonts` and says what it holds.
- Golden p5 replays a committed input (`tests/fixtures/generated/trial`) instead of
  drawing it with the installed Pillow.
- `undo` takes `scope`, a slide (`256`, `s:256`): only that slide's latest change is undone,
  with what the slide owns (notes, charts, media), and later changes on other slides stay;
  refused with `entangled` when the change shares a part with a later one (two added slides
  share the presentation part). For parallel loops, one per slide. Needs ooxml-edit 0.12.0.
- `edit_chart` `add` makes a radar chart (`chart_type: "radar"`), as PowerPoint inserts one:
  lines in the theme's accents, the legend at the top (measured on Office for Mac 16).
  Without `position`, a new chart's legend is where the application puts it. Needs
  ooxml-edit 0.11.0.
- Golden p13 (a vendor comparison on a slide): a radar chart from a CSV.

## 0.0.1 -- 2026-10-08 (initial public release)

Developed 2026-09-12 and 2026-10-01 to 2026-10-08:

- **Document core:** lossless OOXML editing with stable shape ids, now on
  [`ooxml-edit`](https://github.com/uvrt/ooxml-edit); undo, redo and batches.
- **Editing API:** text with formatting, fills and outlines in theme colours, slides,
  pictures, groups, connectors routed as PowerPoint routes them, tables, charts with
  their cache and embedded workbook in step (`slide.add_chart`), SmartArt nodes,
  threaded comments, new decks from nothing or from a template, Markdown outlines.
- **Feedback:** rendering through pptx2svg with matching ids, a full-state SVG that
  applies back, fit and collision checks, text measured before building, layout helpers
  and data-to-position scales, design facts.
- **Agent tools** (`pptx_agent.tools`) on `ooxml_edit.tools`, documented in
  `SUPPORTED.md` and `GUIDANCE.md`, with golden transcripts of the trial tasks.
