- **A Word document's text is measured with its family's regular face where the fonts folder's bold cut calls itself
  regular.** Some fonts folders hold bold cuts that name themselves the regular face and set the regular style
  bits; only their weight (`OS/2` usWeightClass 700) marks them bold. Such files are typically the bold instance of a
  variable font left with the regular instance's names. The catalogue no longer lets such a file stand in for
  the regular face:
  - Where a family's faces in one folder claim the same style, the one whose weight is nearest the style's (400
    regular, 700 bold) is used.
  - A face of weight 600 or more that calls itself regular is the family's bold face when no face of the family
    says it is bold and a lighter face is there for regular. A family whose only face is heavy (an Arial Black)
    keeps it as its regular face.
  - Lines no longer wrap a word early with every character measured bold, and a bold run uses the bold cut.
  - The rest is unchanged: the first folder's face still wins over a later folder's, and Word's bundle copy of a
    family Word prefers from its bundle still wins.
  - No Word recording was made: Word sees only faces installed on the machine. Word's own PDF of a document set in
    such a family shows the regular face's advances.
