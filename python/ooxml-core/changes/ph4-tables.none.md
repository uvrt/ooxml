The slide painter draws tables as pptx2svg 0.3.10 drew them: each cell's fill, edges and text through its table style. The style is the deck's own (`ppt/tableStyles.xml`) or one of PowerPoint's 74 built-in styles, from a catalogue measured in PowerPoint and now kept with the built-in styles' names. A table style's text style (`a:tcTxStyle`: bold, italic, faces, colour) joins each cell's text chain, so a header row's bold and colour reach the resolved text that the deck tools read.

No tool calls the painter yet.
