# Converting a document to Markdown (`docx_agent.convert`)

`docx_agent.convert` reads a Word document's body as Markdown where the package lies: the
main part is inflated and read a block at a time, so memory stays about the same for a
2 MB and a 200 MB document. It is for ingesting documents (search, retrieval, a model's
context), not for editing them: the agent tools (`docx_agent.tools`) do that.

```python
from docx_agent.convert import open_docx

with open_docx("annual-report.docx") as doc:
    with open("annual-report.md", "w", encoding="utf-8") as out:
        doc.write_markdown(out)
    for picture in doc.pictures():
        print(picture.ordinal, picture.target, picture.alt, picture.size_px)
```

## Sources

`open_docx(source, *, comments=False, limits=None)` takes:

- a path (`str` or `os.PathLike`): the file is read by position as needed;
- `bytes` or `bytearray`: read where they are, not copied (a `memoryview` is copied once);
- a binary file object with a descriptor (`fileno()`, an `open(..., "rb")` file) on Unix:
  read through a descriptor of its own, by position, the whole file from its start; the
  caller's position is left as it is;
- any other binary file object (`io.BytesIO`, a stream, a file elsewhere than Unix): read
  once, from its current position, then as `bytes`.

A text file object is refused (`TypeError`): open the file with mode `"rb"`.

## Reading

- `markdown(chunk_chars=65536)`: the body as an iterator of strings of at most
  `chunk_chars` characters, read as they are asked for. Joined, the chunks are the same
  text whatever their size. Descriptions of pictures and embedded objects can be written
  in (`picture_text`, `embedded_text`; see below).
- `write_markdown(sink, chunk_chars=65536)`: the same, written to `sink` (text to a text
  sink, UTF-8 to a binary one); returns the characters written.
- `pictures()`, `embedded()`: the pictures and embedded objects met in the body, in the
  order of their markers. Each has an `offset`: where its marker starts in the Markdown, in
  characters (`![`, or `<img` for a picture in a table written as HTML; `None` only in a
  code block). These are the records of the last `markdown()` read to its end; asked for
  before one, the body is read once for them and its Markdown discarded. Each record also
  has:
  - `heading`: the text of the body heading it comes under (`None` before the first
    heading and in headers, footers and notes);
  - `sha256`: the SHA-256 digest of its part's bytes, as hex. The same picture gives the
    same key in any document, so it can serve as a cache key.

  A picture also has:
  - `caption`: the text of the caption paragraph directly after its paragraph, else
    directly before it, in the same story or table cell. A caption paragraph has the
    Caption style (under any style id) or holds a `SEQ` field. For a floating picture, a
    caption in a text box anchored in its paragraph counts first.
  - `pixels`, `format` and `content_type` of its part.
- `media()`: the package's pictures (parts declared `image/...`): part, content type,
  compressed and uncompressed size, format and pixel size read from the file's header
  (nothing decoded), and `sha256`. Then come the main part's external pictures (by URI,
  never fetched).
- `pictures()`, `embedded()` and `media()` hash each part they name once, on the first
  call, and keep the digest for later calls. `hash=False` skips the digests: nothing more
  is read, and `sha256` is `None`.
- `open_part(name)`: a binary file object reading a part as it is inflated (its checksum
  checked at its end); `part_names()` lists the parts.
- `counters()`: what the last reading to its end met and held at most, as a new dict of
  ints, or `None` before a reading has ended. A reading ends when the chunks of
  `markdown()` are read to their end (`write_markdown()` returns), or when `pictures()` or
  `embedded()` read the body before one; a reading stopped part way leaves the last ended
  one's. A document's keys: `paragraphs` (the body's, those in its table cells too) and
  `pictures` (met); `window_peak` (the most main-part text held at once), `largest_block`
  (the largest block built) and `code_held` (the most code-block text held at once), in
  bytes; `outstanding_peak` and `held_peak` (the most description requests outstanding at
  once, the most Markdown held behind one, in bytes; 0 without descriptions). A deck's and a
  workbook's keys are on their own pages.

### Descriptions of pictures and embedded objects

`markdown()` and `write_markdown()` take `picture_text` and `embedded_text`: a text for
each picture or embedded object whose marker the Markdown shows (a picture in a code block
has none and is never asked for), written into the Markdown. Each is one of:

- a mapping of ordinals (the records' `ordinal`) to text or `None`;
- a callable given the ordinal, returning text, `None`, or a future of either (anything with
  `result()`, such as `executor.submit(...)`'s).

`None` or empty text writes the marker alone; anything else but a `str` is a `TypeError`
naming the ordinal. Without either argument the Markdown is exactly what it is without them.

Where the text goes:

- after the block that holds the marker, as a block of its own (a blank line, then the
  text line for line, as Markdown): indented into a list item, quoted (`> `) in a quote,
  indented in a footnote. A picture in a list written whole (a header's or a text box's
  list) is described after the list;
- in a table cell, right after the marker: one space, then the text's lines joined by
  `<br>`, `|` escaped as `\|` in a GFM table, the text HTML-escaped in a table written as
  HTML.
  HTML (`cell_descriptions="inline"`, the default; see below).

The records' offsets are those of the Markdown written, descriptions included.

#### A table cell's description after the table

A cell holds one line: a description of several paragraphs, or a transcribed list or table,
is joined by `<br>` and its pipes escaped. `cell_descriptions` says where a table cell's
description goes instead (any other value is a `ValueError` naming the three):

- `"inline"` (the default): in the cell, as above; the Markdown is byte for byte what it
  was before the option;
- `"after_table"`: the cell gets a pointer right after the marker, `[^picture-N]` (or
  `[^embedded-N]`, N the record's ordinal; never a number, so never one of Word's note
  labels), and after the table (the outermost one, where tables nest) comes the note:
  a blank line, `[^picture-N]: ` and the text's first line, its other lines indented by 4
  (blank ones empty), written as Markdown line for line. Several follow the table in the
  order of their markers. The request's `context` is `"after_table"`;
- `"auto"`: after the table where the answer has more than one line that is not blank, or
  a line that starts a block (`|`, `#`, `>`, a list marker, a code fence); else in the
  cell. The answer decides, so the request's `context` is `"cell"`.

`None`, empty or blank text writes the marker alone, with no pointer. A marker's offset is
its own; the notes move the markers after them. A table read in row windows (over 1 MiB)
has its notes after its last window: the answers of its cells are kept until then.

```python
doc.markdown(picture_text=describe, cell_descriptions="auto")
```

```markdown
| Step | Screen |
| --- | --- |
| 1 | ![](word/media/image1.png "Picture 1")[^picture-1] |

[^picture-1]: The settings window lists:

    - Display
    - Sound
```

The callable is called on the thread reading the chunks, the moment its marker is read.
The reading goes on while answers are outstanding, and the text is given out in document
order as the answers come. It waits on the oldest outstanding answer only when a bound is
reached, or at the end:

- `ahead` (default 64): the most answers outstanding at once;
- `max_held_bytes` (default 8 MiB): the most Markdown held behind the oldest outstanding
  answer (a block read whole, such as a table up to 1 MiB, may pass it by its own size).

So a caller that sends the pictures to a model decides the parallelism itself:

```python
from concurrent.futures import ThreadPoolExecutor

with ThreadPoolExecutor(8) as pool, open_docx("report.docx") as doc:
    def describe(ordinal):
        return pool.submit(vision_model_describe, doc, ordinal)   # a future
    for chunk in doc.markdown(picture_text=describe, ahead=32):
        out.write(chunk)
```

#### The text before the marker

With `before_chars` (`None` by default; at most 65,536, else a `ValueError` naming the
limit), a callable is called with two arguments, the ordinal and the request
(`ooxml_edit.streams.DescriptionRequest`), so it can describe a picture in its context
in the same reading that gives the text and the records:

- `request.record`: the `Picture` or `Embedded` as read so far (`offset` is `None`; a
  picture's part described, `pixels`, `format`, `content_type`, but not hashed, so
  `sha256` is `None`). A picture's request comes once the paragraph after its own is read,
  so its `caption` is there (one block more is held);
- `request.before`: the last `before_chars` characters of the Markdown before the marker;
- `request.plain_offset`: where the marker starts in that Markdown.

That Markdown is the reading's own, written without descriptions: `before` and
`plain_offset` are the same whatever order the answers come in, and `plain_offset` is the
offset a reading without descriptions gives the record. A mapping is asked as without
`before_chars`. Memory: `before_chars` characters of text, and one such text per request
outstanding.

```python
def describe(ordinal, request):
    return pool.submit(vision_model_describe, request.record, request.before)
doc.markdown(picture_text=describe, before_chars=2000)
```

An exception raised by the callable or by a future's `result()` ends the reading: the
chunks already given stay valid, and the futures still outstanding are left as they are
(not cancelled). The chunks are read from one place at a time: calling the same iterator
from inside the callable is refused (`ValueError`).

### Pictures for a vision model

`prepare(target)` makes a picture ready to send to a vision model. `target` is a `Picture`
or `Media` record or a part name; an external picture is refused (it is never fetched).
It returns a `Prepared`:

- `overview`: an `Image` of the whole picture, its long side at most `max_side` (2048),
  made now. An `Image` has `format` (`"jpeg"` or `"png"`), `data` (its bytes), `pixels`, `box` (the
  source pixels it shows, `(x, y, width, height)`) and `scale` (its pixels to the source's);
- `grid`: where the overview shrinks the picture by more than `min_shrink` (2), its tiles
  planned, row by row: `GridTile`s with `row`, `col`, `box` and `detail`, the share of the
  tile's 8 x 8 blocks that are not flat (0 for a blank tile). Tiles are `tile` (1536) pixels
  square at source resolution, sharing `overlap` (0) pixels. Past `max_tiles` (64) they are
  made at the halvings that fit, and `tile_scale` and `notes` say so;
- `skipped`: with `min_detail`, the tiles below it, not made;
- `sha256` (the same key as the records'), `format`, `source_pixels`, and `notes`: every
  reduction, whole decode and tile not made.

`tiles()` gives the `Tile`s (`image`, `detail`, `row`, `col`) one at a time, each made as
the decode reaches it: only rows and a band of tiles are held, never the whole picture.
Each `tiles()` call reads and decodes the part again, so keep one iterator per picture.

The pattern: send the overview first; ask for tiles only when the model needs detail the
overview lost; leave blank tiles out with `min_detail`; use `sha256` as the cache key, as
the same bytes give the same key in any document.

```python
with open_docx("report.docx") as doc:
    for record in doc.pictures():
        if record.external:
            continue
        prepared = doc.prepare(record, min_detail=0.02)
        answer = vision_model(prepared.overview.data, context=record.caption)
        if needs_detail(answer):
            for tile in prepared.tiles():
                vision_model(tile.image.data, context=f"part {tile.row},{tile.col}")
```

A PNG and a baseline JPEG are read as rows (streamed: a 96 MP photo's overview and all 48
tiles peak at about 20 MB). A baseline JPEG that gets tiles is decoded at full size in
both readings, so each tile's `detail` is exact and the overview averages the same pixels
the tiles show; one that gets none has its overview decoded at 1/2, 1/4 or 1/8 of its size.
A progressive JPEG gets tiles too. Each of its scans covers the whole picture, so it is
read in passes: each pass reads the part again and keeps the coefficients of one band of
rows (32 MiB at most), plus 8 bytes a block of history. The first pass decodes everything
and notes where each band's data is in each scan; the others decode only their band, and
`tiles()` reuses those notes. A made-up 96 MP one is read 9 times by `prepare` and 9 more by
`tiles()` (about 5 times the CPU of one whole decode, peak about 71 MB), and `notes` says
how many passes when there is more than one. Its overview alone is decoded at the
coarsest DCT scale that gives the size a baseline JPEG's would have (at 1/8 only the DC
coefficients are kept). A lossless JPEG (grey or RGB, 2 to 16 bits a sample) is decoded
whole within a budget (the bytes its decode takes, from its header, at most 512 MiB: about
64 Mpx grey or 14 Mpx RGB at 8 bits); a
sample of another depth than 8 bits is shown at 8 bits as round(v × 255 / (2^bits − 1)), as
libjpeg-turbo and Pillow show it. Arithmetic-coded, hierarchical and 12-bit JPEGs, and a
lossless one in YCbCr or CMYK, are refused, the refusal naming which and saying to send a
baseline JPEG or a PNG. A TIFF's first page is read one band at a time (a strip, or a row
of tiles, of every plane), never whole: a made-up 20,000 x 20,000 RGB one (1.2 GB of
pixels) peaks at about 5 MB. It may be uncompressed, PackBits, LZW or Deflate (with
or without the predictor), CCITT (Modified Huffman, Group 3 1-D, Group 4) or JPEG; 1, 2, 4,
8 or 16 bits a sample (shown at 8 as round(v × 255 / (2^bits − 1))); grey, RGB, palette or
CMYK, with or without alpha; in strips or tiles, chunky or planar. A band over 512 MiB, and
the other kinds (floating-point samples, CIE L*a*b*, 2-D Group 3, old-style JPEG...), are
refused before anything is decoded, naming which. An interlaced PNG, a GIF's first frame, a WebP and a BMP are decoded whole within a budget; EMF, WMF and SVG
are drawn at the overview's size, without tiles. A part that is not one of these or a
picture over its budget is a `ValueError` saying why.

The images are JPEG or PNG, as `formats` (default `("jpeg", "png")`) allows:

- a JPEG picture stays JPEG;
- a picture with alpha or a palette (an indexed PNG, a GIF), or a vector one, is PNG;
- any other (an opaque colour or grey PNG, a WebP, a BMP), where both formats are allowed,
  has its overview written both ways as its rows pass and keeps the smaller (the first
  named on a tie); its tiles follow the overview. A photo comes out JPEG; a drawing, chart
  or screenshot, whose flat colours PNG compresses well and JPEG blurs at the edges, comes
  out PNG. `notes` says which and by how much, e.g. `png chosen: 2.5× smaller than jpeg
  at the overview (408,786 vs 1,023,262 bytes); send formats ["jpeg"] or ["png"] to force
  one`. Send `formats="png"` or `formats="jpeg"` to force one format;
- where the format preferred is not allowed, the other is used: with `formats="jpeg"`,
  transparency is flattened onto white, and `notes` says so.

JPEG output is baseline, 4:2:0 (grey for a grey picture), at `quality` (85; 1 to 100,
the standard's example tables scaled as libjpeg scales them), with the standard's Huffman
tables, so that each image is written in one pass as its rows arrive (the tables are not
optimised: a few percent larger than an optimising encoder). No colour profile is
embedded: the pixels are sRGB.

Every call releases the interpreter, so threads may prepare many pictures at once, as the
caller chooses (there is no pool inside); memory adds up per concurrent call.

The Markdown is the final view (all tracked changes accepted), with standard Markdown
escaping. A picture is a Markdown image to its media part,
`![alt](word/media/image3.png "title")` (an external picture links to its URI); an
embedded object is a link to its part, `[Embedded object: Excel.Sheet.12](word/embeddings/x.xlsx)`.

After the body come the headers and footers, each once under a label line naming where a
section first uses it (`Header (first page, section 2)`), then the footnotes and endnotes
as `[^n]`, numbered in the order of their first reference. With `comments=True` the
comments come last, in the comments part's order, each a quote naming its author and,
where it is anchored to text, that text (at most 200 characters):

```markdown
> Comment (Ann): Source?\
> On: "grew by half"
```

Tables are written as GFM, or as HTML where GFM cannot say them (merged cells); a table
whose XML is over 1 MiB is read in row windows of about 1 MiB. Internal links keep their
`#name` target, without a bookmark pass. Where this differs from the whole reading of the
agent tools (`word_read`) is listed in
`crates/ooxml-word-model/tests/stream-known-differences.toml`, each difference with the
rule it follows, and checked on every build.

## Limits and refusals

No bound on the file's size applies here beyond `limits`: a mapping of the settings to
change, by name (`docx_agent.convert.LIMIT_SETTINGS`; an unknown name is refused listing
them). The archive's: `max_entries`, `max_entry_size`, `max_total_size`, `max_ratio` (checked
on parts larger than `ratio_floor`); each XML part's: `max_depth`, `max_text_len`,
`max_attribute_len`, `max_name_len`, `max_attributes`, `max_nodes`.

- `EncryptedDocumentError`: a password-protected file; remove the password and save it again.
- `NotAWordPackageError`: no ZIP archive, no OPC package, a legacy binary `.doc`, or a
  package with no Word main part (a workbook, a presentation). It is a subclass of
  `NotAPackageError`, which every format's converter raises (pptx-agent's `open_pptx` too).
- `PackageLimitError`: a limit was exceeded; `limit` names the setting to raise, `value` its
  value, `what` what went over it.
- A damaged package is a `ValueError`, a source that cannot be read an `OSError`.

All three are `ValueError`s. Every call releases the interpreter while it reads, and a
document may be read from several threads at once.
