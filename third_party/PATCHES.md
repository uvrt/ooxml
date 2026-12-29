# usvg and resvg 0.48.1, patched

`usvg/` and `resvg/` are usvg 0.48.1 and resvg 0.48.1 as published on crates.io, the workspace's
dependencies by path (so ooxml-core's sdist carries them), with the changes below. Everything else
is the published crate: each `Cargo.toml` is the published (normalised) manifest less its examples
and dev-dependencies, resvg's naming `../usvg` by path, and each `src/` is the published source
(cargo's packaging files `.cargo_vcs_info.json` and `.cargo-ok` dropped: maturin's sdist refuses
them). `rustfmt.toml` keeps upstream's formatting (rustfmt's defaults), as `cargo fmt --all`
reaches path dependencies. Nothing is sent upstream (user decision, 2026-12-04). Every changed
place says "patched in for ooxml".

## Changes

### Decoded pixels as an image (Phase 4 R3, picture work queue item 2)

A picture ooxml-raster has already decoded (a slide picture's halved level) is handed to resvg as
its pixels instead of as a PNG to decode again.

- `usvg/src/tree/mod.rs`: `ImageKind::Decoded(Arc<DecodedImage>)`; `DecodedImage` holds
  premultiplied RGBA8 pixels (`new`, `width`, `height`, `data`). Its size is its pixels'.
- `usvg/src/writer.rs`: a decoded image is not written (usvg encodes no raster format).
- `resvg/src/image.rs`: `render_raster` draws a decoded image's pixels as they are, borrowed
  (`PixmapRef::from_bytes`); every other kind is decoded as before.

### `font-variant-ligatures` (round 76)

PowerPoint joins no letters, and a slide's text says so in its `style`, which browsers obey.
Upstream parses the property's name and does nothing with it. Here `none`, `no-common-ligatures`
and `no-contextual` turn off a font's `liga` and `clig`, and `calt`; `normal` turns nothing off,
and text without the property is shaped as before. As in browsers it is read from a `style` or a
style sheet, not from an attribute of its name. Required forms (`rlig`, `ccmp`, the Arabic and
Indic features) are never turned off; `dlig` and `hlig` are off by default and stay off.

- `usvg/src/tree/text.rs`: `Ligatures`, and `TextSpan::ligatures`.
- `usvg/src/parser/svgtree/mod.rs`, `parse.rs`: the property is inherited, and no attribute.
- `usvg/src/parser/text.rs`, `text/layout.rs`: read for each span, and given to the shaper.
- `usvg/src/writer.rs`: written back with `font-kerning`.

### A decoration under the last letter's spacing (round 79)

Upstream leaves the `letter-spacing` after a chunk's last letter out of its advance (it would move
centred text), and so ends an underline before it. Browsers, and PowerPoint, draw the line under
it (`crates/ooxml-oracle/powerpoint/observations/text-spacing.json`, `end-l-underline@600`).

- `usvg/src/text/layout.rs`: `collect_decoration_spans` adds the spacing to a decoration that ends
  with the chunk.

### Only what a face lacks comes from another (round 81)

Upstream draws a whole chunk in the fallback face where that face has all of its characters, gives
up where the two faces shape other numbers of glyphs, and tries no later character once no face
has the first one missing. Here each character a face lacks is asked for on its own, and only its
cluster is taken from the face chosen for it (with its neighbours where the two faces join them
into one); a character no face has keeps the text's own missing glyph.

- `usvg/src/text/layout.rs`: `shape_text`'s loop, `missing_starts`, `missing_clusters`,
  `replace_clusters`.
- `usvg/src/text/mod.rs`, `parser/mod.rs`: `FallbackSelectionFn` is handed the text's `Font`, so a
  selector can choose by the weight and style asked for. The default selector is upstream's;
  `ooxml-raster`'s own (`crates/ooxml-raster/src/fallback.rs`) is the one used.

### A glyph within the advance it was laid out with (round 83)

A slide's symbol is often drawn by another face than the one it was measured in, with other
advances. Its `tspan` stands at the middle of the measured advance (`text-anchor="middle"`), which
any viewer honours, and says that advance (`data-advance`, user units: one for each character with
a place of its own, the last for those after it). Here the text takes that advance whatever font
draws it: its glyphs stand in the middle of it, a line under them runs from one end of it to the
other, and they are drawn smaller, about their own middle, where their ink and at most a tenth of
an em beside it are wider than it. Text without the attribute is laid out as before, and so is text
with a value under a hundredth of its font size, over a hundred times it, or no number (any drawing
can state one); a browser ignores it and draws its own glyph, at its own size, in the same place.

A `tspan` can also say the box that the glyph it was laid out with fills (`data-ink`, round 85: left,
top, right and bottom for each such character, user units from the start of its advance on the
baseline, y down). The glyph drawn is then scaled, larger or smaller but never distorted, about the
middle of that box: as much of an area, no side over 1.15 times the box's. It stays as without the
box where its edges are further from it so. A box with a side under a hundredth of the font size, or
an edge over a hundred times it away, is not taken. The advance and its line are the same with it.

- `usvg/src/parser/svgtree/names.rs`, `parse.rs`: `AId::DataAdvance` and `AId::DataInk`, read on a
  `tspan` alone. The names are not in the generated table, whose hash would have to be made again.
- `usvg/src/parser/text.rs`, `tree/text.rs`: `TextSpan::laid_advance`, `laid_ink`; `writer.rs` writes
  them back.
- `usvg/src/text/layout.rs`: `apply_laid_advance`, `fill`, `wanted_ink` and `ink_of`, before spacing
  and anchors.

### Alpha-only blurs (Phase 4 R3, fix E)

A blur whose colour channels are all zero (`in="SourceAlpha"`), or whose colour is not read
afterwards (a drop shadow's flood reads the blurred alpha only), blurs only its alpha channel.
The pixels are the same: each channel blurs on its own, zeros blur to zeros, and the flood
overwrites the colour.

- `resvg/src/filter/box_blur.rs`: the box blur's passes are generic over a `Channels` trait (an
  RGBA pixel, or one channel), the arithmetic per channel unchanged; `apply_alpha` blurs the
  alpha channel alone, copied out as a plane.
- `resvg/src/filter/iir_blur.rs`: `apply_alpha` runs channel 3 only.
- `resvg/src/filter/mod.rs`: `apply_blur` takes `apply_alpha` when every colour channel is zero;
  `apply_drop_shadow`'s blur and flood are `flooded_shadow`, which blurs the alpha only. Tests:
  the alpha of both blurs equal (box and IIR, several sigmas), colourless images equal pixel for
  pixel, and drop shadows equal under varying flood colours and opacities.

### No file opened for a link (round 75)

Upstream's default resolver opens the local file an `<image>` or `feImage` links to. The library
here reads what it is handed and nothing else: a link outside the document draws nothing.

- `usvg/src/parser/image.rs`: `ImageHrefResolver::default_string_resolver` resolves nothing;
  `get_image_file_format` and `ImageFormat::SVG`, used by the opening alone, are gone.
- `usvg/src/parser/options.rs`: `Options::get_abs_path` is gone; `resources_dir` is kept for
  `main.rs` (not built here) and read by nothing.
- `crates/ooxml-raster/tests/links.rs` fails where library code of either crate names a way to a
  file, a process or the network.

## Re-applying on an upgrade

1. Copy each new published crate (`~/.cargo/registry/src/*/usvg-<version>/`, `resvg-<version>/`)
   over its folder, and drop its `examples/`, `docs/`, the `[[example]]` entries and the
   dev-dependencies and `.cargo_vcs_info.json`/`.cargo-ok`; give resvg's `usvg` dependency `path = "../usvg"`, and the root
   `Cargo.toml`'s `resvg` and `usvg` the new version. Keep the two versions equal.
2. Re-apply each change above by hand: `grep -rn "patched in for ooxml"` in this folder's last
   version lists the places.
3. Run `cargo test -p resvg -p usvg -p ooxml-raster` and the PNG digests of the BetterOffice corpus
   and the frozen decks before and after (`slides-render-bench`): they must be equal.
4. If upstream takes an equivalent change, drop the patch, and the folder once nothing is left.

### `kernelUnitLength` on the lighting primitives (Phase 4 R3, 3-D bevels)

A slide's bevel is lit by `feDiffuseLighting` and `feSpecularLighting` over a height map whose
slopes are stated per user unit (`kernelUnitLength="1"`). Upstream ignores the attribute and takes
each slope per device pixel, so the same SVG drawn at another size is lit as a steeper or a
flatter surface. With the attribute, a slope is taken per kernel unit: the Sobel gradient (per
device pixel) times the device pixels a kernel unit spans. Without it, nothing changes.

- `usvg/src/tree/filter.rs`: `DiffuseLighting` and `SpecularLighting` hold `kernel_unit_length`
  (`Option<(f32, f32)>`, user units) with a getter.
- `usvg/src/parser/filter.rs`: `convert_kernel_unit_length` reads one or two positive numbers.
- `resvg/src/filter/lighting.rs`: `diffuse_lighting` and `specular_lighting` take `unit`, the
  device pixels a kernel unit spans, and scale the normal's x and y by it.
- `resvg/src/filter/mod.rs`: `unit` is the kernel unit length times the canvas transform's scale,
  1 without the attribute.

### Filters drawn only where the canvas reads them, on several threads (ph5-pngfx)

A slide's shadows and bevels spent most of a PNG in filters over layers far larger than the
slide. The pixels are unchanged: every bench deck's PNG digests are equal before and after.

- `resvg/src/filter/reach.rs`: a filter's reach, summed over its primitives (a box blur its
  boxes' radii, an offset its shift, a morphology its radius, a lighting 1, a pixel-wise one
  0; none for an IIR blur, convolution, displacement map, tile, image or turbulence). `layer`
  cuts a filtered group's layer to the canvas widened by it: the layer drawn keeps its top
  left corner (the drawing's transform is the same arithmetic) and a right or bottom side its
  drawing reaches past (tiny-skia draws a path cut at a pixmap's edge with other edge pixels);
  the filters work on a window of it. Not cut: a clipped or masked group, an axis left
  narrower than a lighting or morphology needs. `render.rs` filters that window, drawn in its
  place; `filter::apply` takes the window's `origin` for the regions and lights.
- `resvg/src/filter/bands.rs`: a primitive's pixels in bands of rows (or strips of columns)
  on up to four threads (`std::thread::scope`), the same code on each band. Used by the
  blurs (box: each pixel's window sum; IIR: the same steps in the same order), lighting
  (`normal_at`; a distant light's flat pixel taken once), composite (a large image's sums from
  a table), colour matrix, component transfer (a table per channel) and the pixel-wise passes.
- `resvg/src/filter/mod.rs`: `SourceGraphic` and `SourceAlpha` made once per filter
  (`Sources`); a draw over a transparent pixmap is a copy (`copy_onto_clear`: tiny-skia's
  source-over stores those pixels unchanged); an arithmetic composite reads its inputs in
  place. Tests: layers cut and drawn as whole (shadow, lighting, morphology, shapes across the
  canvas), sides kept, filters not cut, copies and the composite's table.
