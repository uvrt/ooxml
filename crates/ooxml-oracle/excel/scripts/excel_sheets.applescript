-- Excel for Mac opens a workbook, deletes or clears whole sheets on it, and saves it again: what
-- Excel itself makes of a sheet's deletion or Clear All (oracle.py, Session.operate with
-- SHEETS_SCRIPT, drives it; run only under its machine-wide lock).
--
--   osascript excel_sheets.applescript <in.xlsx> <out.xlsx> <steps>
--
-- <steps> is one or more steps joined by ";", each "kind|sheet" (and its arguments):
--   delete_sheet|Lists     the worksheet deleted (Excel's confirmation not shown: display
--                          alerts off for the step)
--   clear_sheet|Lists      Clear All on rows 1:1048576 (every cell of the sheet)
--   rename_table|Stock|Orders|Items   the table Orders of the sheet given the display name
--                          Items, as its Table Name box does (a name Excel refuses: error)
-- Prints "done" when every step ran and the workbook was saved as <out.xlsx>; "error <n>: ..."
-- when Excel refused a step (nothing is saved then).  Opening and saving are as
-- excel_resave.applescript does them (the workbook saved by its name).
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
				repeat with stepText in stepList
					set AppleScript's text item delimiters to "|"
					set stepParts to text items of (stepText as text)
					set AppleScript's text item delimiters to ""
					set stepKind to item 1 of stepParts
					set ws to worksheet (item 2 of stepParts) of wb
					if stepKind is "delete_sheet" then
						set display alerts to false
						delete ws
						set display alerts to true
					else if stepKind is "clear_sheet" then
						clear range (range "1:1048576" of ws)
					else if stepKind is "rename_table" then
						set display name of list object (item 3 of stepParts) of ws to (item 4 of stepParts)
					else
						return "error 0: unknown step " & stepKind
					end if
				end repeat
				save workbook as wb filename outHFS file format workbook normal file format
				close workbook outName saving no
			end tell
		end timeout
	on error message number code
		try
			tell application "Microsoft Excel"
				set display alerts to true
				close workbook inName saving no
			end tell
		end try
		return "error " & code & ": " & message
	end try
	return "done"
end run
