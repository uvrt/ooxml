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
