- New text over old keeps the right words bold. A format ends at a word's edge, and where it did in the old text: at the colon of
  "**Open points:** two keys", also when the label gets longer. Until now it went by single letters, so bold could end inside a word or run
  on over the next ones. Where the old text does not say which new words are bold, the reply does (`warnings`). A line added to a list gets
  the label's format and the space between lines too, and a spacer line no longer gives its tiny size to the text after it.
- In `paragraphs`, what a run or paragraph leaves out is no longer taken from one old letter or line: a run is not bold, linked or in the
  accent colour because a part of the old text was, and three lines are spaced alike. All of the old text's size, font and colour still
  stay. The tools README, "New text over old", has the rule.
- A line break is as tall as the text it stands in. Three lines of 12 pt joined by `\v` took the height of three lines of 18 pt. An emptied
  text and a blank line keep their size, and an empty run's `size` sets a blank line's.
- `replace_text` changes the matches alone, in a SmartArt node too; every other letter keeps its format.
