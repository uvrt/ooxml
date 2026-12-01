- `render` of a Strict Open XML document draws its picture bullets: Word writes a bullet's picture in
  strict's relationships namespace (its VML in a Choice requiring `v:`, its DrawingML picture in the
  Fallback), which was not read, so the labels showed no picture.
