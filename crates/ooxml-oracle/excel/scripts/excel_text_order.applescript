-- Excel for Mac opens a workbook, applies one AutoFilter criterion after another to a column, or
-- sorts it, writes down after each what one cell shows, and saves it (excel/probes/
-- text_order_probe.py drives it through Session.operate with script=TEXT_ORDER_SCRIPT; run only
-- under the oracle's machine-wide lock).
--
--   osascript scripts/excel_text_order.applescript <in.xlsx> <out.xlsx> <list>
--
-- <list> is a text file. Its first line: the filter's range, a tab, the cell read after each
-- step, a tab, the file the readings go to (one line each). Then one step a line, tabs between:
--   custom  <criterion>      autofilter range, field 1, criteria1 the text as it is (">Emile")
--   values  <text>           the same with operator filter by value, a list of that one text
--   reapply                  apply filter: the criteria the file holds applied again
--   sort    <range>          that range, a header row its first, sorted by its first column
-- Prints "done" when every step ran and the workbook was saved as <out.xlsx>.
on run argv
	set inFile to POSIX file (item 1 of argv)
	set outHFS to (POSIX file (item 2 of argv)) as text
	set entries to paragraphs of (read POSIX file (item 3 of argv) as «class utf8»)
	set AppleScript's text item delimiters to "/"
	set inName to last text item of (item 1 of argv)
	set outName to last text item of (item 2 of argv)
	set AppleScript's text item delimiters to tab
	set head to text items of (item 1 of entries)
	set report to ""
	try
		with timeout of 60 seconds
			tell application "Microsoft Excel"
				open inFile
				if (name of every workbook) does not contain inName then return "wrong workbook"
				set wb to workbook inName
				set ws to worksheet 1 of wb
				set r to range (item 1 of head) of ws
				repeat with n from 2 to count of entries
					set stepParts to text items of (item n of entries)
					set k to item 1 of stepParts
					if k is "custom" then
						autofilter range r field 1 criteria1 (item 2 of stepParts)
					else if k is "values" then
						autofilter range r field 1 criteria1 {item 2 of stepParts} operator filter by value
					else if k is "reapply" then
						apply filter (autofilter object of ws)
					else if k is "sort" then
						set sorted to range (item 2 of stepParts) of ws
						sort sorted key1 (cell 1 of column 1 of sorted) order1 sort ascending header header yes
					else
						return "error 0: unknown step " & k
					end if
					set report to report & ((value of range (item 2 of head) of ws) as text) & linefeed
				end repeat
				save workbook as wb filename outHFS file format workbook normal file format
				close workbook outName saving no
			end tell
		end timeout
		set handle to open for access (POSIX file (item 3 of head)) with write permission
		set eof of handle to 0
		write report to handle as «class utf8»
		close access handle
	on error message number code
		try
			tell application "Microsoft Excel" to close workbook inName saving no
		end try
		return "error " & code & ": " & message
	end try
	return "done"
end run
