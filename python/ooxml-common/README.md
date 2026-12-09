# ooxml-common

What Word's Python packages (docx2svg, docx-agent) and ooxml-edit share: the OPC names and
a package's parts kept compressed, the regional settings and date and number formats,
where Office for Mac finds a face, text as glyph outlines, the EMF and WMF players -- and
the measured tables the Rust crates' data is generated from (text metrics, kerning,
symbol faces, preset geometry, fill patterns, Word's style names). Rendering is the Rust
core's (ooxml-core).

Standard library only at runtime.

## Install

See [Installing](../../README.md#installing) in the repository README. Extras: `[fonts]`
adds the OFL font files (below), and `[dev]` adds pytest.

## Example

```python
from ooxml_common.dates import format_serial
from ooxml_common.locales import EN_US
from ooxml_common.numfmt import classify

print(format_serial(46027, r"[$-413]d\ mmmm\ yyyy", EN_US))   # "5 januari 2026"
print(classify("0.0%").kind)                                  # "percent"
```

## What is in it, and what is not

- **In:** the modules the siblings import ([docs/used-by.md](docs/used-by.md)) and the
  tables the generators read. The full module table: [docs/modules.md](docs/modules.md).
- **Not in it:** rendering, and the metric generators, which live beside the crates whose
  data they write. Details in
  [docs/modules.md](docs/modules.md#what-is-deliberately-not-in-it).

## Locale

Office takes some of what it draws from the machine, not the file: the separators in a
chart's numbers, the order of day and month, the list separator, the language of its own
words. `ooxml_common.locales.Locale` holds them as one value, and every library in the
family takes the same one -- a renderer through its conversion options, an editing session
through its toolbox:

```python
from ooxml_common.locales import EN_US, Locale

dutch = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
               language="nl-NL", list_separator=";")
```

The default is `EN_US`, fixed: never the machine's own locale, so the same file renders
the same on any server, and the application passes each user's; what Office does in
another locale is measured, and the caller builds it. Dates print in their format code
(`ooxml_common.dates`): `[$-413]d\ mmmm\ yyyy` is `5 januari 2026` in any locale, a code
without a language prefix takes the locale's language for its month names -- the
locale standing for the viewer's interface language, whose own names an unprefixed code
shows (`d mmm` is `5 janv` in French, without the prefixed `janv.`) -- and a `/` is
printed as `/` -- Office shows the viewer's own date separator there, which `Locale` does
not hold. Likewise a chart's `m/d/yy` (the built-in short date) is printed as written,
where Office shows the viewer's short date (a known limit; see `ooxml_common.dates`).

Whether a code shows a date at all is `ooxml_common.numfmt`'s answer, the one reading of a
format code the libraries share: `classify("[$-th-TH]ว/ด/ปปปป").kind` is `"date"`,
`classify("0;[Red]d").kind` is `"number"` (the first section decides; `section=1` asks the
negative one's), each held to what Excel showed (`numfmt.MEASURED`).

## Font files

The `[fonts]` extra is the **`ooxml-fonts`** distribution, the OFL-licensed font files
the metric tables were measured from (`python/ooxml-fonts`). The tests that need the files skip with a reason when it is
absent. No Microsoft font file enters this repository in any form. More:
[docs/fonts.md](docs/fonts.md).

## Tests

```sh
python -m pytest -q
```

`tests/test_independence.py` holds the two promises that make the package shareable:
nothing here imports a consumer, and nothing here needs more than the standard library
at runtime. `tests/test_public_api.py` holds the names the siblings import from here
([docs/used-by.md](docs/used-by.md)), so a rename fails here first. See
[CONTRIBUTING.md](CONTRIBUTING.md).

## Changes and history

What changed in each version: [CHANGELOG.md](CHANGELOG.md). Why the package exists and how
it was extracted from the retired pptx2svg with its history: [docs/history.md](docs/history.md).

## Licence

MIT, for the source. Not for font files; see [LICENSE](LICENSE).
