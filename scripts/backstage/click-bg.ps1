param(
  [int]$X = -1,
  [int]$Y = -1,
  [string]$Name = "",
  [string]$Keys = "",
  [int]$Wait = 600,
  [string]$Out = "",
  [switch]$List,
  [switch]$Right
)

# Post messages to the OneAsr window without touching the real mouse/keyboard and
# without activating the window. Coordinates are client coordinates (same origin as
# the PrintWindow screenshot). -Name resolves a UIA element by exact name first.

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class PM {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  public struct POINT { public int X, Y; }
}
"@

$p = Get-Process oneasr -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { "NO PROCESS"; exit 2 }
$h = $p.MainWindowHandle
if ([PM]::IsIconic($h)) { [void][PM]::ShowWindow($h, 4) }
[void][PM]::SetWindowPos($h, [IntPtr]1, 0, 0, 0, 0, 0x0013)

$win = [System.Windows.Automation.AutomationElement]::FromHandle($h)
$all = $win.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
if ($List) {
  "count=$($all.Count)"
  foreach ($e in $all) {
    $c = $e.Current
    "{0,-22} | {1,-46} | {2}" -f $c.ControlType.ProgrammaticName, $c.Name, $c.AutomationId
  }
  exit 0
}

if ($Name -ne "") {
  $hit = $null
  foreach ($e in $all) { if ($e.Current.Name -like "*$Name*") { $hit = $e; break } }
  if (-not $hit) { "NOT FOUND: $Name"; exit 3 }
  $r = $hit.Current.BoundingRectangle
  $pt = New-Object 'PM+POINT'
  $pt.X = [int]($r.X + $r.Width / 2)
  $pt.Y = [int]($r.Y + $r.Height / 2)
  [void][PM]::ScreenToClient($h, [ref]$pt)
  $X = $pt.X; $Y = $pt.Y
  "by-name: $($hit.Current.Name) -> client $X,$Y"
}

if ($X -ge 0 -and $Y -ge 0) {
  $lp = [IntPtr]((($Y -band 0xffff) -shl 16) -bor ($X -band 0xffff))
  [void][PM]::PostMessage($h, 0x0200, [IntPtr]::Zero, $lp)   # WM_MOUSEMOVE
  if ($Right) {
    [void][PM]::PostMessage($h, 0x0204, [IntPtr]2, $lp)      # WM_RBUTTONDOWN (MK_RBUTTON)
    [void][PM]::PostMessage($h, 0x0205, [IntPtr]::Zero, $lp) # WM_RBUTTONUP
    "posted right click at client $X,$Y"
  } else {
    [void][PM]::PostMessage($h, 0x0201, [IntPtr]1, $lp)      # WM_LBUTTONDOWN
    [void][PM]::PostMessage($h, 0x0202, [IntPtr]::Zero, $lp) # WM_LBUTTONUP
    "posted click at client $X,$Y"
  }
} elseif ($Name -eq "" -and $Keys -eq "") {
  "NO COORDS"; exit 4
}

if ($Keys -ne "") {
  $vk = @{ DOWN = 0x28; UP = 0x26; LEFT = 0x25; RIGHT = 0x27; ENTER = 0x0D; ESC = 0x1B; TAB = 0x09; SPACE = 0x20 }
  foreach ($k in ($Keys -split ',')) {
    $code = $vk[$k.Trim().ToUpperInvariant()]
    if (-not $code) { continue }
    [void][PM]::PostMessage($h, 0x0100, [IntPtr]$code, [IntPtr]::Zero)   # WM_KEYDOWN
    [void][PM]::PostMessage($h, 0x0101, [IntPtr]$code, [IntPtr]::Zero)   # WM_KEYUP
    "posted key $k"
  }
}

Start-Sleep -Milliseconds $Wait
if ($Out -ne "") { & (Join-Path $PSScriptRoot "shot-bg.ps1") -Out $Out }
