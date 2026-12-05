`undo` takes a `scope` on a workbook, as xlsx-agent 0.1.43's did: a sheet's name (matched as Excel matches names, or
as an address writes it; a sheet withheld from the model is none). The latest step that changed that sheet is taken
back from under later steps on other sheets. A step that changed what every sheet shares (the workbook part, the shared
strings, the styles, the calculation chain, the content types) is taken back only by a plain undo.
