-- Excel for Mac opens a workbook, sets and reads column widths through its object model, and
-- saves it again: the width Excel stores for a ColumnWidth it is given, and the ColumnWidth it
-- reads back for a width stored in the file (excel/probes/widths_probe.py drives it through
-- Session.operate with script=WIDTHS_SCRIPT; run only under the oracle's machine-wide lock).
--
--   osascript scripts/excel_widths.applescript <in.xlsx> <out.xlsx> <steps>
--
-- <steps> is one or more steps joined by ";", each "kind|sheet|argument|value":
--   set|F|H|8.43              column H of sheet F given the column width 8.43 (Format >
--                             Column > Width, in characters)
--   fit|F|A1:Z1|              the columns of A1:Z1 of sheet F fitted to what they hold (Format > Column >
--                             AutoFit Selection)
--   read|F|A:Z|/path/w.txt    each column of A:Z, one line each: its number, a tab, its
--                             column width (`column width`, characters), a tab, its width in
--                             points (`width`); then "standard" and the sheet's standard
--                             width; written to /path/w.txt (numbers as osascript turns them
--                             into text: in the Mac's own region, so maybe with a decimal comma)
-- Prints "done" when every step ran and the workbook was saved as <out.xlsx>.  Opening and
-- saving are as excel_resave.applescript does them (see its notes: the workbook saved by
-- its name).  The file is written by this script, not by Excel.
on run argv
	set inFile to POSIX file (item 1 of argv)
	set outHFS to (POSIX file (item 2 of argv)) as text
	set AppleScript's text item delimiters to "/"
	set inName to last text item of (item 1 of argv)
	set outName to last text item of (item 2 of argv)
	set AppleScript's text item delimiters to ";"
	set stepList to text items of (item 3 of argv)
	set AppleScript's text item delimiters to ""
	try
		with timeout of 60 seconds
			tell application "Microsoft Excel"
				open inFile
				set names to name of every workbook
				if names does not contain inName then
					set AppleScript's text item delimiters to ", "
					return "wrong workbook: " & (names as text)
				end if
				set wb to workbook inName
			end tell
			repeat with stepText in stepList
				set AppleScript's text item delimiters to "|"
				set stepParts to text items of (stepText as text)
				set AppleScript's text item delimiters to ""
				set stepKind to item 1 of stepParts
				if stepKind is "set" then
					tell application "Microsoft Excel"
						set ws to worksheet (item 2 of stepParts) of wb
						set column width of (range ((item 3 of stepParts) & ":" & (item 3 of stepParts)) of ws) to ((item 4 of stepParts) as real)
					end tell
				else if stepKind is "fit" then
					tell application "Microsoft Excel"
						set ws to worksheet (item 2 of stepParts) of wb
						autofit (entire column of (range (item 3 of stepParts) of ws))
					end tell
				else if stepKind is "read" then
					set report to ""
					set sep to tab
					set newline to linefeed
					tell application "Microsoft Excel"
						set ws to worksheet (item 2 of stepParts) of wb
						set columnList to every column of range (item 3 of stepParts) of ws
						repeat with oneColumn in columnList
							set report to report & (first column index of oneColumn) & sep & ((column width of oneColumn) as text) & sep & ((width of oneColumn) as text) & newline
						end repeat
						set report to report & "standard" & sep & ((standard width of ws) as text) & newline
					end tell
					set handle to open for access (POSIX file (item 4 of stepParts)) with write permission
					set eof of handle to 0
					write report to handle as «class utf8»
					close access handle
				else
					return "error 0: unknown step " & stepKind
				end if
			end repeat
			tell application "Microsoft Excel"
				save workbook as wb filename outHFS file format workbook normal file format
				close workbook outName saving no
			end tell
		end timeout
	on error message number code
		try
			tell application "Microsoft Excel" to close workbook inName saving no
		end try
		return "error " & code & ": " & message
	end try
	return "done"
end run
