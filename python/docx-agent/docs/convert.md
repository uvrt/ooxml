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
  text whatever their size.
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
  package with no Word main part (a workbook, a presentation).
- `PackageLimitError`: a limit was exceeded; `limit` names the setting to raise, `value` its
  value, `what` what went over it.
- A damaged package is a `ValueError`, a source that cannot be read an `OSError`.

All three are `ValueError`s. Every call releases the interpreter while it reads, and a
document may be read from several threads at once.
