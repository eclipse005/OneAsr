param(
  [string]$Out = "",
  [string]$ProcessName = "oneasr"
)

# Capture the window with PrintWindow(PW_RENDERFULLCONTENT). No screen grab of the
# desktop, so it works while the window is behind other windows. The window is restored
# if minimized, but never activated.

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class PWB {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

if ($Out -eq "") {
  $root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
  $Out = Join-Path $root "target\shot.png"
}

$p = Get-Process $ProcessName -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { "NO PROCESS"; exit 2 }
$h = $p.MainWindowHandle
if ([PWB]::IsIconic($h)) { [void][PWB]::ShowWindow($h, 4); Start-Sleep -Milliseconds 300 }  # SW_SHOWNOACTIVATE

$r = New-Object 'PWB+RECT'
[void][PWB]::GetWindowRect($h, [ref]$r)
$w = $r.Right - $r.Left; $hh = $r.Bottom - $r.Top
if ($w -le 0 -or $hh -le 0) { "BAD RECT ${w}x${hh}"; exit 3 }

$bmp = New-Object System.Drawing.Bitmap $w, $hh
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [PWB]::PrintWindow($h, $hdc, 2)   # PW_RENDERFULLCONTENT
$g.ReleaseHdc($hdc)
$g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
"printwindow=$ok ${w}x${hh} out=$Out"
