- A slide with drop shadows or 3-D bevels is drawn as PNG faster: resvg works a filter only as far beyond the canvas
  as the canvas's pixels read it, and runs its blurs, lights and pixel-wise steps on several threads. The pixels are
  unchanged.
