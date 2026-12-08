- A SmartArt diagram without a cached drawing (as `edit_smartart` leaves one after adding or removing nodes) is now
  drawn: it is laid out from its data and layout definition and styled by its quick style and colours as
  PowerPoint 16.106 draws it (the `default`, list and process layouts: `lin`, `snake`, `composite`, `tx`, `sp`).
  Before, its frame was left empty. A layout with another algorithm (hierarchies, cycles) stays empty for now; a
  cached drawing still wins.
