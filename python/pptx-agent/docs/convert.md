# Converting a deck to Markdown (`pptx_agent.convert`)

`pptx_agent.convert` reads a deck's slides as Markdown where the package lies. The deck's
structure (the slide list, masters, layouts and themes) is read at open. Each slide is then
read, written and let go in turn, so memory does not grow with the number of slides. It is
for ingesting decks (search, retrieval, a model's context), not for editing them: the agent
tools (`pptx_agent.tools`) do that.

```python
from pptx_agent.convert import open_pptx

with open_pptx("quarterly-review.pptx") as deck:
    with open("quarterly-review.md", "w", encoding="utf-8") as out:
        deck.write_markdown(out)
    for picture in deck.pictures():
        print(picture.slide, picture.ordinal, picture.target, picture.alt)
```

The converter is the same as docx-agent's `open_docx` (both are ooxml-edit's
`ooxml_edit.convert.Converter`), in shape and in meaning:

- the same sources;
- the same `markdown()`, `write_markdown()`, `open_part()`, `part_names()` and `counters()`;
- the same descriptions (`picture_text`, `embedded_text`, `ahead`, `max_held_bytes`, `before_chars`,
  `cell_descriptions`);
- the same `prepare()`;
- the same limits and refusals.

docx-agent's [docs/convert.md](../../docx-agent/docs/convert.md) describes each of these;
this page gives only what is the deck's own.

A deck's table cells hold no picture, so `cell_descriptions` changes nothing here.

## Sources

`open_pptx(source, *, limits=None)` takes a path, `bytes` or `bytearray` (not copied), or
a binary file object (one with a descriptor on Unix is read through a descriptor of its
own, by position). A text file object is refused (`TypeError`). It reads `.pptx`, `.pptm`,
`.potx`, `.potm`, `.ppsx` and `.ppsm`.

## What is written

Each slide in `p:sldIdLst` order, the slides separated by a blank line:

```markdown
Slide 3 (hidden)

# Quarter 3 review

Revenue up

Costs flat

![A made-up chart](ppt/media/image2.png "Picture 4")

Notes:

Say this slowly
```

- **A label line.** `Slide 3`, with ` (hidden)` for a hidden slide. A slide's number is its
  place in the list.
- **Its title** as a heading (none where the slide has no title).
- **Each shape** in turn:
  - its text;
  - a table, as GFM;
  - a picture, as a Markdown image to its media part, with the shape's name as its title;
    an external picture links to its URI;
  - a chart, as its summary (`[chart: column; series: Sales; categories: Q1, Q2]`);
  - SmartArt, as its text;
  - an embedded object, as a link to its part
    (`[Embedded object: Excel.Sheet.12](ppt/embeddings/oleObject1.bin)`).

  An empty placeholder is left out.
- **Its speaker notes**, after `Notes:`.

A redline copy (a slide the redline review added, marked as its copy and still hidden) is
left out, but it is still counted in the slide numbers. Any other hidden slide is written,
labelled.

## Counters

`counters()` gives, after a reading has ended (`None` before one), as for a Word document:

- `slides`: the slides written;
- `copies`: the redline copies left out;
- `largest_slide`: the largest slide's Markdown, in bytes;
- `outstanding_peak` and `held_peak`: the most description requests outstanding at once, and
  the most Markdown held behind one, in bytes (0 without descriptions).

## Records

`pictures()` and `embedded()` give ooxml-edit's records (`ooxml_edit.convert.Picture`,
`Embedded`) as subclasses that add one field:

- `slide`: the number of the slide the picture or object is on.

On a deck:

- `heading` is that slide's title (`None` if the slide has none);
- a picture's `caption` is always `None`, because a deck has no captions;
- `title` is the shape's name.

`offset`, `sha256`, `pixels`, `format` and `content_type` mean what they mean for a Word
document.

`media()` lists the package's pictures, then the external pictures the slides link to, each
URI once.

## Limits and refusals

`limits` takes the same settings as `open_docx` (`pptx_agent.convert.LIMIT_SETTINGS`). The
refusals are the same classes:

- `EncryptedDocumentError`;
- `PackageLimitError`;
- `NotAPackageError`: no ZIP archive, no OPC package, a legacy binary `.ppt`, or a package
  with no presentation part. It is the base class of docx-agent's `NotAWordPackageError`.

A slide that cannot be read (a chart whose part is missing, say) is a `ValueError` naming
the slide.

## Memory

A made-up deck of 2,000 slides, read from a path, peaks within 64 MB above the interpreter.
`tests/test_convert.py` checks this in a process of its own.
