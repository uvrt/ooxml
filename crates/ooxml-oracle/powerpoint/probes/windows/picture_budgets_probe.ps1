# Windows PowerPoint probe: what PowerPoint shows for a picture too large to decode whole
# (decision picture-budgets-2026-12-04; the Mac record is observations/picture-budgets.json).
#
# The decks are the Mac probe's, written by
#   python crates/ooxml-oracle/powerpoint/probes/picture_budgets_probe.py --write DIR
# one slide each, one picture with a red 6 pt outline, 480 x 270 pt at 240, 135 pt:
# png-1gpx (33,000 x 33,000), png-side (70,000 x 100), jpeg-96mpx, jpeg-96mpx-progressive,
# gif-72mpx, webp-72mpx, png-bomb (header 65,535 x 65,535, body cut off), png-corrupt
# (header 400 x 300, body cut off), absent (no media part).
#
# Run, with the decks in the same folder as this script:
#   powershell -ExecutionPolicy Bypass -File picture_budgets_probe.ps1
# Output (on the Desktop, folder picture-budgets-windows): per case a slide PNG (1920 x 1080,
# Slide.Export) and a PDF, and picture-budgets-windows.json: per case whether it opened within
# 120 s, the seconds, PowerPoint's peak working set, and PowerPoint's version and UI language.
#
# Each case runs in a PowerPoint of its own (started and quit by a child PowerShell), so a
# case's memory is its own. A case not done within 120 s is recorded as hung, and that
# PowerPoint is stopped. Close other PowerPoint windows first: the script stops POWERPNT
# only when a case hangs.

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$out = Join-Path ([Environment]::GetFolderPath('Desktop')) 'picture-budgets-windows'
New-Item -ItemType Directory -Force -Path $out | Out-Null

$child = @'
param([string]$deck, [string]$png, [string]$pdf, [string]$facts)
$ErrorActionPreference = 'Stop'
$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1
$started = Get-Date
$pres = $ppt.Presentations.Open($deck, -1, 0, -1)
$pres.Slides(1).Export($png, 'PNG', 1920, 1080)
$pres.SaveAs($pdf, 32)
$seconds = ((Get-Date) - $started).TotalSeconds
$peak = (Get-Process POWERPNT | Measure-Object PeakWorkingSet64 -Maximum).Maximum
@{ seconds = $seconds; peak_working_set_mib = [math]::Round($peak / 1MB)
   version = $ppt.Version; build = $ppt.Build
   ui_language = $ppt.LanguageSettings.LanguageID(2) } | ConvertTo-Json | Out-File -Encoding utf8 $facts
$pres.Close()
$ppt.Quit()
'@
$childPath = Join-Path $out 'case.ps1'
Set-Content -Path $childPath -Value $child -Encoding utf8

$results = [ordered]@{}
foreach ($deck in Get-ChildItem -Path $here -Filter 'picture-budgets-*.pptx' | Sort-Object Name) {
  $case = $deck.BaseName -replace '^picture-budgets-', ''
  $png = Join-Path $out "$case.png"
  $pdf = Join-Path $out "$case.pdf"
  $facts = Join-Path $out "$case.json"
  Remove-Item -ErrorAction SilentlyContinue $png, $pdf, $facts
  $p = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList @(
    '-ExecutionPolicy', 'Bypass', '-File', $childPath, $deck.FullName, $png, $pdf, $facts)
  if (-not $p.WaitForExit(120000)) {
    $p | Stop-Process -Force
    Get-Process POWERPNT -ErrorAction SilentlyContinue | Stop-Process -Force
    $results[$case] = @{ outcome = 'hung (over 120 s)' }
    continue
  }
  if (Test-Path $facts) {
    $results[$case] = (Get-Content $facts -Raw | ConvertFrom-Json)
    $results[$case] | Add-Member outcome 'opened'
  } else {
    $results[$case] = @{ outcome = "failed (exit $($p.ExitCode))" }
  }
  Start-Sleep -Seconds 3
}

$meta = [ordered]@{ windows = [Environment]::OSVersion.VersionString; date = (Get-Date -Format 'yyyy-MM-dd') }
@{ meta = $meta; cases = $results } | ConvertTo-Json -Depth 4 |
  Out-File -Encoding utf8 (Join-Path $out 'picture-budgets-windows.json')
Write-Host "Done: the Desktop's picture-budgets-windows folder holds a PNG, a PDF and the facts per case."
