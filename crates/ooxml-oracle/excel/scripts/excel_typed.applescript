-- Excel for Mac opens a workbook, has formulas entered as a person enters them (Range.Formula2:
-- no `@` put in, a result of many cells spills), and saves it again: how Excel stores each
-- (excel/probes/function_names_probe.py drives it through Session.operate with
-- script=TYPED_SCRIPT; run only under the oracle's machine-wide lock).
--
--   osascript scripts/excel_typed.applescript <in.xlsx> <out.xlsx> <list>
--
-- <list> is a text file, one line for each cell: its address on the first sheet, then the texts to
-- try, a tab before each; the first one Excel takes is entered, and a cell it takes none for stays
-- as it was. No alert is shown for a text not taken.
-- Prints "done" when the workbook was saved as <out.xlsx>. Opening and saving are as
-- excel_resave.applescript does them (see its notes: the workbook saved by its name).
on run argv
	set inFile to POSIX file (item 1 of argv)
	set outHFS to (POSIX file (item 2 of argv)) as text
	set entries to paragraphs of (read POSIX file (item 3 of argv) as «class utf8»)
	set AppleScript's text item delimiters to "/"
	set inName to last text item of (item 1 of argv)
	set outName to last text item of (item 2 of argv)
	set AppleScript's text item delimiters to tab
	try
		with timeout of 60 seconds
			tell application "Microsoft Excel"
				open inFile
				if (name of every workbook) does not contain inName then return "wrong workbook"
				set wb to workbook inName
				set ws to worksheet 1 of wb
				set display alerts to false
				repeat with entry in entries
					set wanted to text items of (entry as text)
					repeat with n from 2 to count of wanted
						try
							set formula2 of range (item 1 of wanted) of ws to item n of wanted
							if has formula of range (item 1 of wanted) of ws then exit repeat -- a text not taken is no error
						end try
					end repeat
				end repeat
				save workbook as wb filename outHFS file format workbook normal file format
				close workbook outName saving no
				set display alerts to true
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
