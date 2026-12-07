param(
  [string]$AppArgs = "",
  [string]$Exe = "",
  [string]$WorkDir = ""
)

# Start OneAsr in the background: visible window, but never activated and kept at
# the bottom of the z-order. No SetCursorPos / mouse_event / SendKeys / SetForegroundWindow.

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class SB {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  public struct STARTUPINFO {
    public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
    public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
    public short wShowWindow, cbReserved2; public IntPtr lpReserved2;
    public IntPtr hStdInput, hStdOutput, hStdError;
  }
  [StructLayout(LayoutKind.Sequential)]
  public struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
  public static extern bool CreateProcess(string app, string cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
}
"@

$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if ($Exe -eq "") { $Exe = Join-Path $root "target\release\oneasr.exe" }
if ($WorkDir -eq "") { $WorkDir = $root }
if (-not (Test-Path $Exe)) { "EXE NOT FOUND: $Exe"; exit 2 }

$si = New-Object 'SB+STARTUPINFO'
$si.cb = [System.Runtime.InteropServices.Marshal]::SizeOf($si)
$si.dwFlags = 0x00000001          # STARTF_USESHOWWINDOW
$si.wShowWindow = 4               # SW_SHOWNOACTIVATE
$pi = New-Object 'SB+PROCESS_INFORMATION'
$cmd = '"' + $Exe + '" ' + $AppArgs
"cmdline=$cmd"

$ok = [SB]::CreateProcess($Exe, $cmd, [IntPtr]::Zero, [IntPtr]::Zero, $false, 0, [IntPtr]::Zero, $WorkDir, [ref]$si, [ref]$pi)
"create=$ok pid=$($pi.dwProcessId)"
if (-not $ok) { exit 3 }

for ($i = 0; $i -lt 30; $i++) {
  Start-Sleep -Milliseconds 200
  $p = Get-Process -Id $pi.dwProcessId -ErrorAction SilentlyContinue
  if ($p -and $p.MainWindowHandle -ne 0) {
    # HWND_BOTTOM + SWP_NOACTIVATE: exists, but does not cover the foreground and takes no focus.
    [void][SB]::SetWindowPos($p.MainWindowHandle, [IntPtr]1, 0, 0, 0, 0, 0x0013)
    "window=$($p.MainWindowHandle) background-ready"
    break
  }
}
