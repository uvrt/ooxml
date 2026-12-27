- `ppt_set_theme(default_text={"font": "theme", "size": 12})`: the size and font new text boxes and shapes get where a
  call, or a person in PowerPoint, states none. It is written for every slide master; `font: "none"` and `size: 0`
  take it away. Nothing already on a slide changes. `describe` gives it as `theme.default_text` where a deck has one,
  and `check` no longer lists text in that font under `non_theme_fonts`.
