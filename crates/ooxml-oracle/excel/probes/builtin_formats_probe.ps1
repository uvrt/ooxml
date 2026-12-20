# What Windows Excel shows of a value styled with a built-in number format id (0-81) when the file
# holds no numFmt for it (round 72, R1a): the Windows twin of builtin_formats_probe.py, writing the
# same observation shape with "source": "windows". A Windows run replaces the Mac tables.
#
# Windows Excel formats built-in ids by the Windows regional format (not Excel's UI language), so
# run it once per culture:
#   1. Settings > Time & language > Language & region > Regional format: "English (United States)"
#      (en-US), then "Dutch (Belgium)" (nl-BE), then "French (Belgium)" (fr-BE). Leave the
#      region's own short date, decimal and list separators at their defaults.
#   2. Close Excel; open a NEW PowerShell window (a running one keeps the culture it started with).
#   3. powershell -ExecutionPolicy Bypass -File builtin_formats_probe.ps1 -Locale nl-BE
#      The script refuses to run when -Locale is not the current culture.
#   4. Restore your own regional format afterwards.
# Output: builtin-formats-excel-windows-<locale with _>.json beside this script (e.g.
# builtin-formats-excel-windows-nl_BE.json); copy it to ../observations/. Excel is started and
# quit by the script; the made-up workbook is built in a temporary folder and deleted.
param([Parameter(Mandatory = $true)][ValidateSet('en-US', 'nl-BE', 'fr-BE')][string]$Locale)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem

$culture = (Get-Culture).Name
if ($culture -ne $Locale) { throw "the regional format is ${culture}, not ${Locale}: change it (step 1) and open a new PowerShell" }

# The same ids and values as builtin_formats_probe.py.
$ids = 0..81
$values = @(@('number', 46037.6045196759), @('number', 46037.0), @('number', 0.6045196759),
  @('number', 1.6045196759), @('number', 46316.25), @('number', -1234.5), @('number', -0.5),
  @('number', 0.0), @('text', 'abc'))
$inv = [Globalization.CultureInfo]::InvariantCulture
$cases = @()
foreach ($i in $ids) { foreach ($v in $values) { $cases += , @($i, $v[0], $v[1]) } }
# The month and day names: the 15th of each month of 2026, Monday 12 to Sunday 18 January 2026.
$nameCodes = @('mmm', 'mmmm', 'ddd', 'dddd')
$months = @(46037, 46068, 46096, 46127, 46157, 46188, 46218, 46249, 46280, 46310, 46341, 46371)
$days = 0..6 | ForEach-Object { 46034 + $_ }
$names = @()
foreach ($code in $nameCodes) { foreach ($v in $(if ($code.StartsWith('m')) { $months } else { $days })) { $names += , @($code, [double]$v) } }

function Write-Book([string]$path) {
  $xfs = '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>'
  foreach ($i in $ids) { $xfs += "<xf numFmtId=""$i"" fontId=""0"" fillId=""0"" borderId=""0"" applyNumberFormat=""1""/>" }
  $numFmts = ''
  for ($k = 0; $k -lt $nameCodes.Count; $k++) {
    $numFmts += "<numFmt numFmtId=""$(164 + $k)"" formatCode=""$($nameCodes[$k])""/>"
    $xfs += "<xf numFmtId=""$(164 + $k)"" fontId=""0"" fillId=""0"" borderId=""0"" applyNumberFormat=""1""/>"
  }
  $rows = New-Object Text.StringBuilder
  $n = 1
  foreach ($c in $cases) {
    $style = [int]$c[0] + 1   # ids are 0..81 in order
    if ($c[1] -eq 'text') { $cell = "<c r=""B$n"" s=""$style"" t=""inlineStr""><is><t>$($c[2])</t></is></c>" }
    else { $cell = "<c r=""B$n"" s=""$style""><v>$(([double]$c[2]).ToString('R', $inv))</v></c>" }
    [void]$rows.Append("<row r=""$n""><c r=""A$n""><v>$($c[0])</v></c>$cell</row>")
    $n++
  }
  foreach ($c in $names) {
    $style = $ids.Count + 1 + [array]::IndexOf($nameCodes, $c[0])
    [void]$rows.Append("<row r=""$n""><c r=""B$n"" s=""$style""><v>$(([double]$c[1]).ToString('R', $inv))</v></c></row>")
    $n++
  }
  $main = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'
  $rel = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
  $pkg = 'http://schemas.openxmlformats.org/package/2006/relationships'
  $parts = [ordered]@{
    '[Content_Types].xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>'
    '_rels/.rels' = "<?xml version=""1.0"" encoding=""UTF-8"" standalone=""yes""?><Relationships xmlns=""$pkg""><Relationship Id=""rId1"" Type=""$rel/officeDocument"" Target=""xl/workbook.xml""/></Relationships>"
    'xl/workbook.xml' = "<?xml version=""1.0"" encoding=""UTF-8"" standalone=""yes""?><workbook xmlns=""$main"" xmlns:r=""$rel""><sheets><sheet name=""Fmt"" sheetId=""1"" r:id=""rId1""/></sheets></workbook>"
    'xl/_rels/workbook.xml.rels' = "<?xml version=""1.0"" encoding=""UTF-8"" standalone=""yes""?><Relationships xmlns=""$pkg""><Relationship Id=""rId1"" Type=""$rel/worksheet"" Target=""worksheets/sheet1.xml""/><Relationship Id=""rId2"" Type=""$rel/styles"" Target=""styles.xml""/></Relationships>"
    'xl/styles.xml' = "<?xml version=""1.0"" encoding=""UTF-8"" standalone=""yes""?><styleSheet xmlns=""$main""><numFmts count=""$($nameCodes.Count)"">$numFmts</numFmts><fonts count=""1""><font><sz val=""11""/><name val=""Calibri""/></font></fonts><fills count=""2""><fill><patternFill patternType=""none""/></fill><fill><patternFill patternType=""gray125""/></fill></fills><borders count=""1""><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=""1""><xf numFmtId=""0"" fontId=""0"" fillId=""0"" borderId=""0""/></cellStyleXfs><cellXfs count=""$($ids.Count + $nameCodes.Count + 1)"">$xfs</cellXfs></styleSheet>"
    'xl/worksheets/sheet1.xml' = "<?xml version=""1.0"" encoding=""UTF-8"" standalone=""yes""?><worksheet xmlns=""$main""><cols><col min=""1"" max=""1"" width=""40"" customWidth=""1""/><col min=""2"" max=""2"" width=""120"" customWidth=""1""/></cols><sheetData>$($rows.ToString())</sheetData></worksheet>"
  }
  $zip = [IO.Compression.ZipFile]::Open($path, 'Create')
  try {
    foreach ($name in $parts.Keys) {
      $w = New-Object IO.StreamWriter($zip.CreateEntry($name).Open(), (New-Object Text.UTF8Encoding($false)))
      $w.Write($parts[$name]); $w.Close()
    }
  } finally { $zip.Dispose() }
}

function Read-Part($zip, [string]$name) {
  $r = New-Object IO.StreamReader($zip.GetEntry($name).Open())
  try { $r.ReadToEnd() } finally { $r.Close() }
}

# Each B row of the saved file: the numFmtId of its cell format and the code Excel wrote (null: none).
function Read-Saved([string]$path) {
  $zip = [IO.Compression.ZipFile]::OpenRead($path)
  try { $styles = Read-Part $zip 'xl/styles.xml'; $sheet = Read-Part $zip 'xl/worksheets/sheet1.xml' } finally { $zip.Dispose() }
  $codes = @{}
  foreach ($m in [regex]::Matches($styles, '<numFmt ([^>]*)/>')) {
    $num = [regex]::Match($m.Groups[1].Value, 'numFmtId="(\d+)"'); $code = [regex]::Match($m.Groups[1].Value, 'formatCode="([^"]*)"')
    if ($num.Success -and $code.Success) { $codes[[int]$num.Groups[1].Value] = [Net.WebUtility]::HtmlDecode($code.Groups[1].Value) }
  }
  $cellXfs = [regex]::Match($styles, '<cellXfs.*?</cellXfs>', 'Singleline').Value
  $xfIds = @([regex]::Matches($cellXfs, '<xf [^>]*?numFmtId="(\d+)"') | ForEach-Object { [int]$_.Groups[1].Value })
  $out = @{}
  foreach ($m in [regex]::Matches($sheet, '<c r="B(\d+)"(?: [^>]*?)? s="(\d+)"')) {
    $num = $xfIds[[int]$m.Groups[2].Value]
    $out[[int]$m.Groups[1].Value] = @($num, $codes[$num])
  }
  $out
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("builtin-formats-" + [Guid]::NewGuid())
New-Item -ItemType Directory $work | Out-Null
$book = Join-Path $work 'in.xlsx'; $savedPath = Join-Path $work 'saved.xlsx'
Write-Book $book
$excel = New-Object -ComObject Excel.Application
$excel.Visible = $false; $excel.DisplayAlerts = $false
try {
  $wb = $excel.Workbooks.Open($book)
  $ws = $wb.Worksheets.Item(1)
  $shown = @{}
  for ($n = 1; $n -le $cases.Count + $names.Count; $n++) { $shown[$n] = $ws.Cells.Item($n, 2).Text }
  $wb.SaveAs($savedPath, 51)   # xlOpenXMLWorkbook
  $wb.Close($false)
  $version = $excel.Version; $build = $excel.Build
} finally { $excel.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($excel) }
$saved = Read-Saved $savedPath
Remove-Item -Recurse -Force $work

$rows = @()
for ($n = 1; $n -le $cases.Count; $n++) {
  $c = $cases[$n - 1]; $s = $saved[$n]
  $rows += [ordered]@{ id = $c[0]; kind = $c[1]; value = $c[2]; shown = $shown[$n];
    saved_id = $(if ($s) { $s[0] } else { $null }); saved_code = $(if ($s) { $s[1] } else { $null }) }
}
$nameRows = @()
for ($k = 0; $k -lt $names.Count; $k++) {
  $nameRows += [ordered]@{ code = $names[$k][0]; value = $names[$k][1]; shown = $shown[$cases.Count + 1 + $k] }
}
$name = $Locale.Replace('-', '_')
$out = [ordered]@{
  _about = "What Windows Excel shows of a value styled with a built-in number format id and no numFmt in the file (round 72, R1a): each case a cell holding the value, read as Excel shows it (Range.Text), and the numFmtId and code Excel saved for the cell (code null: none written); 'names' the locale's month and day names through mmm, mmmm, ddd and dddd (the 15th of each month of 2026, Monday 12 to Sunday 18 January 2026). 'locale' is the Windows regional format Excel ran under. Regenerate with crates/ooxml-oracle/excel/probes/builtin_formats_probe.ps1 -Locale <locale>."
  source = 'windows'; excel = "$version.$build"; locale = $name; cases = $rows; names = $nameRows
}
$path = Join-Path $PSScriptRoot "builtin-formats-excel-windows-$name.json"
[IO.File]::WriteAllText($path, ($out | ConvertTo-Json -Depth 4) + "`n", (New-Object Text.UTF8Encoding($false)))
"wrote $path"
