-- Excel for Mac opens a workbook, merges or unmerges cells, protects or unprotects a sheet, or
-- hides rows and columns, and saves it again: what Excel itself writes for each (round 61,
-- r61-merge; excel/probes/merge_probe.py drives it through Session.operate with
-- script=MERGE_SCRIPT; run only under the oracle's machine-wide lock).
--
--   osascript excel_merge.applescript <in.xlsx> <out.xlsx> <steps>
--
-- <steps> is one or more steps joined by ";", each "kind|sheet|argument|more":
--   merge|F|B2:C3|           Merge (Excel's warning that only the upper-left value stays not
--                            shown: display alerts off for the step)
--   unmerge|F|B2:C3|         Unmerge
--   protect|F|secret|cells,insrows   Protect Sheet with that password (empty: none), allowing
--                            what the list names (cells, columns, rows, inscols, insrows,
--                            links, delcols, delrows, sort, filter, pivot)
--   unlocked_only|F||        the sheet's selection limited to unlocked cells (before protect)
--   unprotect|F|secret|      Unprotect Sheet with that password (empty: none)
--   hide|F|3:3|              the rows or columns of the range hidden
--   unhide|F|3:3|            the rows or columns of the range shown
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
					set argument to item 3 of stepParts
					if stepKind is "merge" then
						set display alerts to false
						merge (range argument of ws)
						set display alerts to true
					else if stepKind is "unmerge" then
						unmerge (range argument of ws)
					else if stepKind is "unlocked_only" then
						set enable selection of ws to unlocked cells
					else if stepKind is "protect" then
						set allowed to item 4 of stepParts
						set AppleScript's text item delimiters to ","
						set flags to text items of allowed
						set AppleScript's text item delimiters to ""
						if argument is "" then
							protect worksheet ws allow formatting cells (flags contains "cells") ¬
								allow formatting columns (flags contains "columns") ¬
								allow formatting rows (flags contains "rows") ¬
								allow inserting columns (flags contains "inscols") ¬
								allow inserting rows (flags contains "insrows") ¬
								allow inserting hyperlinks (flags contains "links") ¬
								allow deleting columns (flags contains "delcols") ¬
								allow deleting rows (flags contains "delrows") ¬
								allow sorting (flags contains "sort") ¬
								allow filtering (flags contains "filter") ¬
								allow using pivot table (flags contains "pivot")
						else
							protect worksheet ws password argument ¬
								allow formatting cells (flags contains "cells") ¬
								allow formatting columns (flags contains "columns") ¬
								allow formatting rows (flags contains "rows") ¬
								allow inserting columns (flags contains "inscols") ¬
								allow inserting rows (flags contains "insrows") ¬
								allow inserting hyperlinks (flags contains "links") ¬
								allow deleting columns (flags contains "delcols") ¬
								allow deleting rows (flags contains "delrows") ¬
								allow sorting (flags contains "sort") ¬
								allow filtering (flags contains "filter") ¬
								allow using pivot table (flags contains "pivot")
						end if
					else if stepKind is "unprotect" then
						if argument is "" then
							unprotect ws
						else
							unprotect ws password argument
						end if
					else if stepKind is "hide" or stepKind is "unhide" then
						set shown to (stepKind is "unhide")
						set target to range argument of ws
						if (count of rows of target) is 1048576 then
							set hidden of (entire column of target) to (not shown)
						else
							set hidden of (entire row of target) to (not shown)
						end if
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
