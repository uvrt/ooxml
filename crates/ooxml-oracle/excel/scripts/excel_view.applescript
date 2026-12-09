-- Excel for Mac opens a workbook, changes a sheet's window view (frozen panes), and saves it
-- again: what Excel itself writes for a freeze (excel/probes/layout_probe.py drives it through
-- Session.operate with script=VIEW_SCRIPT; run only under the oracle's machine-wide lock).
--
--   osascript scripts/excel_view.applescript <in.xlsx> <out.xlsx> <steps>
--
-- <steps> is one or more steps joined by ";", each "kind|sheet|argument|":
--   select|F|D5|           the sheet activated and cell D5 selected (the active cell)
--   freeze|F|B2|           the sheet activated, B2 selected, then Freeze Panes (View >
--                          Freeze Panes: frozen above and left of the active cell)
--   split|F|1,2|           the window split after row 1 and column 2 and frozen, the
--                          selection left as it is (View > Freeze Top Row is rows 1, 0)
--   unfreeze|F||           Unfreeze Panes
-- Prints "done" when every step ran and the workbook was saved as <out.xlsx>.  Opening and
-- saving are as excel_resave.applescript does them (see its notes: the workbook saved by
-- its name).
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
					activate object ws
					if stepKind is "select" then
						select (range (item 3 of stepParts) of ws)
					else if stepKind is "freeze" then
						set freeze panes of active window to false
						select (range (item 3 of stepParts) of ws)
						set freeze panes of active window to true
					else if stepKind is "split" then
						set AppleScript's text item delimiters to ","
						set counts to text items of (item 3 of stepParts)
						set AppleScript's text item delimiters to ""
						set freeze panes of active window to false
						set split row of active window to ((item 1 of counts) as integer)
						set split column of active window to ((item 2 of counts) as integer)
						set freeze panes of active window to true
					else if stepKind is "unfreeze" then
						set freeze panes of active window to false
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
			tell application "Microsoft Excel" to close workbook inName saving no
		end try
		return "error " & code & ": " & message
	end try
	return "done"
end run
