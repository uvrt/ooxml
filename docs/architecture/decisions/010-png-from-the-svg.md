# ADR-010: a PNG is drawn from the SVG we wrote

**Decided.** Pages and slides are painted to a display list and written as SVG by a typed writer. A PNG is made by handing
that SVG to resvg in the same process, which parses it. This is the one place where the core parses SVG it wrote.

**Why.**
- usvg 0.48 builds its tree only by parsing SVG; its constructors are private.
- The PNGs stay the same, pixel for pixel, as those of resvg-py 0.5, which the Python packages used. Building usvg's tree
  another way could not promise that. JPEG pictures are the exception: their decoder is newer.
- The SVG is an output of its own, so a PNG costs one step and never shapes the SVG.

**Rules out.**
- Rewriting the SVG we hand out to suit resvg. What resvg needs differently is changed on the way in
  ([`ooxml-raster`](../../../crates/ooxml-raster/src/lib.rs)).
- Parsing SVG we wrote anywhere else in the core.

**Look again** when a usvg release has public constructors.
