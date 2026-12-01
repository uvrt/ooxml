- `render` of a Strict Open XML document draws its inline pictures (their relationship is named in
  strict's relationships namespace, which was not read, so they were left out), and reads a run's text
  scale written as a percentage (`150%`, which Word writes in a strict document) and DrawingML
  coordinates written as universal measures (`1in`, `-2.3pt`) as Word 16.106 reads them.
