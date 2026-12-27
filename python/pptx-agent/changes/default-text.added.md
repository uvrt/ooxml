- `ppt_set_theme(default_text={"font": "theme", "size": 12})`: the size and font new text boxes and shapes get where a
  call, or a person in PowerPoint, states none. It is written for every slide master; `font: "none"` and `size: 0`
  take it away. Nothing already on a slide changes. `check` no longer lists text in that font under `non_theme_fonts`.
- `describe` gives `theme.default_text`: the size and font a new text box and shape really get, where they are not
  18 pt and the theme's body font. `from: "presentation"` marks a template whose own text style makes new text boxes
  come out light or tiny.
