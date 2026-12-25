-- Excel for Mac opens a workbook, reads what some cells show, and saves it again: what Excel
-- shows of a formula's saved value when it opens a file, before anything else is done to it
-- (excel/probes/saved_values_probe.py drives it through Session.operate with
-- script=VALUES_SCRIPT; run only under the oracle's machine-wide lock).
--
--   osascript scripts/excel_values.applescript <in.xlsx> <out.xlsx> <steps>
--
-- <steps> is one or more steps joined by ";", each "read|sheet|range|file":
--   read|Calc|B1:B3|/path/shown.txt   each cell of B1:B3 of sheet Calc, one line each:
--                                      its address, a tab, its value as Excel gives it
--                                      (`value of`), and the application's calculation
--                                      mode on the last line, written to /path/shown.txt
--   text|Fmt|B1:B9|/path/shown.txt    the same, each cell's text as Excel shows it through its
--                                      number format (`string value`, Range.Text: keep the
--                                      column wide, or Excel shows #### for a number)
--   again|Calc|A1:B3|/path/shown.txt  Excel's `calculate` first, then as read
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
				set mode to (calculation as text)
			end tell
			repeat with stepText in stepList
				set AppleScript's text item delimiters to "|"
				set stepParts to text items of (stepText as text)
				set AppleScript's text item delimiters to ""
				set stepKind to item 1 of stepParts
				if stepKind is "again" then
					tell application "Microsoft Excel" to calculate
				else if stepKind is not "read" and stepKind is not "text" then
					return "error 0: unknown step " & stepKind
				end if
				set report to ""
				set sep to tab
				set newline to linefeed
				tell application "Microsoft Excel"
					set ws to worksheet (item 2 of stepParts) of wb
					set cellList to every cell of range (item 3 of stepParts) of ws
					repeat with oneCell in cellList
						if stepKind is "text" then
							set shown to string value of oneCell
						else
							set shown to value of oneCell
						end if
						set report to report & (get address of oneCell without row absolute and column absolute) & sep & (shown as text) & newline
					end repeat
				end tell
				set report to report & "calculation" & tab & mode & linefeed
				set handle to open for access (POSIX file (item 4 of stepParts)) with write permission
				set eof of handle to 0
				write report to handle as «class utf8»
				close access handle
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
