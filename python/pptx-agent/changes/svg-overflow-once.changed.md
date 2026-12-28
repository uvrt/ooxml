- `ppt_add_svg` tells a text that does not fit once in its reply. `overflow` names a group that is too small; the text past that
  group's own background is then not also in `edges` and `checks.collisions`, nor is a text beside the group that a larger
  group would move away. Where there is no such group, `edges` tells it and `checks.collisions` does not repeat it. A second,
  different fault stays, and a later `check` tells every collision as before.
