# Windows PowerPoint probe: the width PowerPoint gives emoji (and a few cross-check scripts)
# when the run's face lacks them, and when Segoe UI Emoji is stated.
#
# Run:  powershell -ExecutionPolicy Bypass -File emoji-probe.ps1
# Output (on the Desktop): emoji-probe.json, emoji-probe.pptx, emoji-probe.pdf
#
# Method (as the Mac probe): each case is a text box with no wrap holding N copies of one
# character at 20 pt, en-US. The advance is (BoundWidth(20 copies) - BoundWidth(10 copies)) / 10,
# which cancels the insets and side bearings. The PDF shows which face PowerPoint drew.

$ErrorActionPreference = 'Stop'
$out = [Environment]::GetFolderPath('Desktop')

function U([int[]]$cps) { ($cps | ForEach-Object { [char]::ConvertFromUtf32($_) }) -join '' }

$cases = [ordered]@{
  # emoji, single code points
  'grinning'   = U 0x1F600;  'joy'        = U 0x1F602;  'heart_eyes' = U 0x1F60D
  'thinking'   = U 0x1F914;  'thumbs_up'  = U 0x1F44D;  'wave'       = U 0x1F44B
  'pray'       = U 0x1F64F;  'fire'       = U 0x1F525;  'rocket'     = U 0x1F680
  'party'      = U 0x1F389;  'bulb'       = U 0x1F4A1;  'chart_up'   = U 0x1F4C8
  'globe'      = U 0x1F30D;  'house'      = U 0x1F3E0;  'car'        = U 0x1F697
  'apple'      = U 0x1F34E;  'dog'        = U 0x1F436;  'phone'      = U 0x1F4F1
  'laptop'     = U 0x1F4BB;  'email'      = U 0x1F4E7;  'calendar'   = U 0x1F4C5
  'lock'       = U 0x1F512;  'flag_post'  = U 0x1F6A9;  'check_box'  = U 0x2705
  'cross_mark' = U 0x274C;   'star_emoji' = U 0x2B50;   'alarm'      = U 0x23F0
  'watch'      = U 0x231A;   'sun_text'   = U 0x2600
  # emoji sequences
  'heart_vs16' = U 0x2764,0xFE0F
  'thumbs_tone'= U 0x1F44D,0x1F3FD
  'family_zwj' = U 0x1F468,0x200D,0x1F469,0x200D,0x1F467
  'flag_nl'    = U 0x1F1F3,0x1F1F1
  'keycap_1'   = U 0x31,0xFE0F,0x20E3
  # cross-checks against the Mac measurements (fallback faces per script)
  'star_sym'   = U 0x2605;   'check_sym'  = U 0x2713
  'han'        = U 0x4E2D;   'kana'       = U 0x3042;   'hangul'     = U 0xD55C
  'thai'       = U 0x0E44;   'arabic'     = U 0x0628;   'hebrew'     = U 0x05D0
  'devanagari' = U 0x0905;   'cyrillic'   = U 0x0436;   'greek'      = U 0x03B1
}
$faces = @('Calibri', 'Arial', 'Segoe UI Emoji', 'Bauhaus 93')

$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1
$pres = $ppt.Presentations.Add(-1)
$pres.PageSetup.SlideWidth = 1600
$pres.PageSetup.SlideHeight = 1600

function Box($slide, [string]$text, [string]$face, [int]$i) {
  $x = 20 + ($i % 4) * 390
  $y = 20 + [math]::Floor($i / 4) * 60
  $s = $slide.Shapes.AddTextbox(1, $x, $y, 50, 40)
  $tf = $s.TextFrame
  $tf.WordWrap = 0
  $tf.AutoSize = 1
  $r = $tf.TextRange
  $r.Text = $text
  $r.Font.Name = $face
  $r.Font.Size = 20
  $r.LanguageID = 1033
  return $r.BoundWidth
}

$results = @()
foreach ($face in $faces) {
  $slide = $pres.Slides.Add($pres.Slides.Count + 1, 12)
  $i = 0
  foreach ($name in $cases.Keys) {
    $ch = $cases[$name]
    $w20 = Box $slide ($ch * 20) $face $i; $i++
    $w10 = Box $slide ($ch * 10) $face $i; $i++
    $results += [ordered]@{
      case = $name; face = $face; size_pt = 20
      utf16_units = (($ch.ToCharArray() | ForEach-Object { '{0:X4}' -f [int]$_ }) -join ' ')
      bound_20 = $w20; bound_10 = $w10; advance_pt = ($w20 - $w10) / 10
      advance_em = ($w20 - $w10) / 10 / 20
    }
  }
}

$emojiFont = Join-Path $env:WINDIR 'Fonts\seguiemj.ttf'
$meta = [ordered]@{
  powerpoint_version = $ppt.Version
  powerpoint_build   = $ppt.Build
  windows            = [Environment]::OSVersion.VersionString
  segoe_ui_emoji     = $(if (Test-Path $emojiFont) { (Get-Item $emojiFont).VersionInfo.FileVersion } else { 'not found' })
  method             = '(BoundWidth of 20 copies - BoundWidth of 10 copies) / 10, 20 pt, en-US, no wrap'
}

$pres.SaveAs((Join-Path $out 'emoji-probe.pptx'))
$pres.SaveAs((Join-Path $out 'emoji-probe.pdf'), 32)
@{ meta = $meta; cases = $results } | ConvertTo-Json -Depth 4 |
  Out-File -Encoding utf8 (Join-Path $out 'emoji-probe.json')
$pres.Close()
Write-Host "Done: emoji-probe.json, emoji-probe.pptx and emoji-probe.pdf are on the Desktop."
