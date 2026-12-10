- **A picture fill draws its picture's effects** (lane ph4-wf): a slide background or a shape
  filled with a picture draws its `a:blip`'s effects as a picture does, as PowerPoint draws
  them. At `a:alphaModFix` 50 % it shows half over what is beneath it (a background over the
  slide's white base), where it was drawn opaque; `a:grayscl`, `a:duotone`, `a:lum`,
  `a:biLevel`, `a:clrChange` and `a:blur` are no longer dropped. `check`'s contrast judges text
  over a see-through background against that background over the white base, as PowerPoint
  shows it (336699 at 50 % is 99B2CC, where it counted as 336699).
