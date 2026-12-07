param([string]$ProcessName = "oneasr")

# Ask the background window to repaint (WM_ACTIVATE / WM_ACTIVATEAPP + RedrawWindow)
# without SetForegroundWindow. Needed because a bottom-most window may leave the DWM
# frame at its last painted state.

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WK {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr rect, IntPtr rgn, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
"@

$p = Get-Process $ProcessName -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { "NO PROCESS"; exit 2 }
$h = $p.MainWindowHandle
[void][WK]::PostMessage($h, 0x0006, [IntPtr]1, [IntPtr]::Zero)   # WM_ACTIVATE / WA_ACTIVE
[void][WK]::PostMessage($h, 0x001C, [IntPtr]1, [IntPtr]::Zero)   # WM_ACTIVATEAPP
[void][WK]::RedrawWindow($h, [IntPtr]::Zero, [IntPtr]::Zero, 0x0181)
"wake sent; foreground=$([WK]::GetForegroundWindow()) app=$h"
