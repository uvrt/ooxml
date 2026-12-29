- **Your own fonts now go before installed ones.** A font in a folder you name (`font_dirs`, else `OOXML_FONT_DIRS`) is used before a copy that
  happens to be installed on the computer, for line breaks and for pictures, face by face. Until now the installed copy was used. Text in
  charts and drawings follows. Nothing changes where you name no folder.
- One limit in Word documents: a variable font whose default is not its regular, such as Raleway, is not found by its family name in your
  folder. An installed copy is then used, as before. Give the static files of such a font instead.
