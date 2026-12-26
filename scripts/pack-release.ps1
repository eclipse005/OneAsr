<#
.SYNOPSIS
  Build a single OneAsr release (wgpu GPU + CPU in one binary).

.DESCRIPTION
  One product package:

    release\OneAsr_<ver>_windows_setup.exe
    release\OneAsr_<ver>_windows_portable.zip
    release\OneAsr_<ver>_windows_cli.zip    (separate CLI download)

  Install / portable layout:
    OneAsr/
      oneasr.exe          # GUI subsystem (no black console); assets embedded
      bin/ffmpeg.exe
      dxcompiler.dll      # DX12 着色器编译器（不带它 = 退 FXC，装载慢两个数量级）
      dxil.dll            # 上面那枚的 DXIL 签名器
      licenses/           # 第三方许可文本（DXC、FFmpeg GPL、字体 OFL；FFmpeg 来源见 FFMPEG-SOURCE.txt）
      fonts/              # 内置字幕字体（SIL OFL 1.1）；也可自行放入 .ttf / .otf
      models/ output/ runs/

  No assets/ folder — SVG/WAV are compile-time embedded.

版本号只从 Cargo.toml 的 [workspace.package] version 读，本脚本不写它。
（以前可以传 -Version，脚本会把版本号写回 Cargo.toml —— 那是两处真相：
产物名、README 下载链接、git tag 可以互相对不上而没人察觉。现在改版本 =
改 Cargo.toml 一处，CI 再断言 tag / 两份 README 与它一致。）

ffmpeg 来自本项目 FFmpeg 构建仓库 eclipse005/oneasr-ffmpeg 的版本化 tag（7.1.2-gpl
统一 GPL 预编译版），URL 与哈希都只声明在 scripts/ffmpeg-checksums.txt 里。这里下的
是**归档**，放进产物前会强制校验归档的 sha256，再只解出需要的那枚 ffmpeg（不匹配
直接失败，绝不放行）。直接使用该 Release 的预编译归档，不重编译、不二次下载；
GPL 文本（licenses\FFMPEG-GPLv2.txt）与来源说明随 GUI、CLI 两份产物一起分发。

.PARAMETER SkipBuild
  Re-use existing target\release\oneasr.exe (and oneasr-cli.exe).

.PARAMETER SkipInstaller
  只暂存 dist\OneAsr，不产出 setup.exe。这是显式放弃安装器；不加这个开关时，
  缺 ISCC.exe 或缺 setup.exe 都直接失败，不再 Write-Warning 之后「成功」退出。

.EXAMPLE
  .\scripts\pack-release.ps1
.EXAMPLE
  .\scripts\pack-release.ps1 -SkipBuild
#>
param(
  [switch]$SkipBuild,
  [switch]$SkipInstaller
)

$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $Root

# 版本号的唯一来源：根 Cargo.toml 的 [workspace.package] version。
# 读不到直接失败，不再回退到 "0.1.0" —— 那样产物名会和仓库版本悄悄脱节。
function Get-WorkspaceVersion {
  $toml = Join-Path $Root "Cargo.toml"
  $m = Select-String -Path $toml -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
  if (-not $m) { throw "[workspace.package] version not found in $toml" }
  return $m.Matches[0].Groups[1].Value
}

# ffmpeg 的来源 URL 只声明在清单文件里（`# base-url <URL>` 一行），本脚本不再抄一份。
#
# 整行必须严格是 `# base-url <https://…>`，后面多一个字符都不接受。
# 清单里任何以「# base-url …」开头的说明文字都会被误当成指令，把散文当 URL。
# （unix 那边真的踩过：报成 `curl: (3) URL using bad/illegal format`。）
# 这里额外检查「同一行有多余内容」并直接指出，而不是静默取到错误值。
function Get-FfmpegBase {
  $manifest = Join-Path $Root "scripts\ffmpeg-checksums.txt"
  if (-not (Test-Path -LiteralPath $manifest)) {
    throw "Checksum manifest missing: $manifest"
  }
  $entry = Select-String -Path $manifest -Pattern '^\s*#\s*base-url\s+(\S+)\s*$' | Select-Object -First 1
  if (-not $entry) { throw "No '# base-url <URL>' line (alone on its line) in $manifest" }

  $bad = Select-String -Path $manifest -Pattern '^\s*#\s*base-url\s+\S+\s+\S+' | Select-Object -First 1
  if ($bad) {
    throw "Malformed '# base-url' line at $($bad.LineNumber) in $manifest (must be exactly: '# base-url <URL>')"
  }

  $url = $entry.Matches[0].Groups[1].Value
  if ($url -notmatch '^https://') {
    throw "base-url must be an https:// URL, got '$url' in $manifest"
  }
  return $url
}

# 校验某个文件与 scripts/ffmpeg-checksums.txt 里该归档钉的 sha256 是否一致。
# 清单缺失、清单里没有这个归档、内容不匹配 —— 全部 throw；绝不放行。
# 为什么：GitHub 的 release 资产默认仍可被重新上传，URL 不保证内容，
# 唯一可信的锚点是哈希。
function Assert-Checksum([string]$Path, [string]$Asset, [string]$ManifestName = "ffmpeg-checksums.txt", [string]$Regen = "python scripts/verify-ffmpeg-manifest.py --print-manifest") {
  $manifest = Join-Path $Root "scripts\$ManifestName"
  if (-not (Test-Path -LiteralPath $manifest)) {
    throw "Checksum manifest missing: $manifest"
  }
  if (-not (Test-Path -LiteralPath $Path)) {
    throw "Cannot checksum missing file: $Path"
  }
  $pattern = "^\s*([0-9a-fA-F]{64})\s+" + [regex]::Escape($Asset) + "\s*$"
  $entry = Select-String -Path $manifest -Pattern $pattern | Select-Object -First 1
  if (-not $entry) {
    throw "No sha256 for '$Asset' in $manifest"
  }
  $want = $entry.Matches[0].Groups[1].Value.ToLower()
  $got = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLower()
  if ($got -ne $want) {
    throw ("Checksum mismatch for {0}`n  file:     {1}`n  expected: {2}`n  actual:   {3}`n" +
      "The file does not match scripts\{4}. Either it is not the pinned file, or`n" +
      "the upstream asset behind it was re-uploaded. Do not ship it. Delete the cached`n" +
      "copy and re-run; if upstream legitimately changed, refresh the manifest:`n" +
      "  {5}") -f $Asset, $Path, $want, $got, $ManifestName, $Regen
  }
  Write-Host "    sha256 ok  $Asset  $want"
}

# 取一份**已校验**的 ffmpeg 归档（优先用缓存）。
# 缓存命中与否不影响正确性：内容哈希才是可信凭证，所以命中也照样校验一次，
# 不对就删掉重下。缓存省的是重复打包时那 60~80 MB 下载。
function Get-FfmpegArchive([string]$Asset) {
  $cacheDir = Join-Path $Root "dist\ffmpeg-cache"
  $archive = Join-Path $cacheDir $Asset
  New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
  if (Test-Path -LiteralPath $archive) {
    try {
      Assert-Checksum $archive $Asset
      Write-Host "    cached   $Asset"
      return $archive
    } catch {
      Write-Host "    cached copy rejected, re-downloading"
      Remove-Item -Force -LiteralPath $archive
    }
  }
  Write-Host "==> downloading $Asset"
  $url = "$(Get-FfmpegBase)/$Asset"
  & curl.exe -L --fail --retry 3 -o $archive $url
  if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $archive)) {
    throw "Failed to download $url"
  }
  # 快速失败：先校验再解压/编译，不让后续几分钟的构建白做。
  Assert-Checksum $archive $Asset
  return $archive
}

# 从归档里解出 ffmpeg.exe 到 $Dest。
# 按文件名精确匹配而不是假设它在归档根目录：上游改归档布局时不会静默解错文件。
# 一个归档里有 ffmpeg / ffplay / ffprobe，产物只需要 ffmpeg —— 顺手只取它。
function Expand-Ffmpeg([string]$Archive, [string]$Dest) {
  $extractDir = Join-Path $env:TEMP ("oneasr-ffmpeg-" + [System.IO.Path]::GetRandomFileName())
  try {
    Expand-Archive -LiteralPath $Archive -DestinationPath $extractDir -Force
    $found = @(Get-ChildItem -LiteralPath $extractDir -Recurse -File -Filter "ffmpeg.exe")
    if ($found.Count -ne 1) {
      throw "Expected exactly one ffmpeg.exe inside $Archive, found $($found.Count)"
    }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Dest) | Out-Null
    Copy-Item -LiteralPath $found[0].FullName -Destination $Dest -Force
    Write-Host "    extracted ffmpeg.exe -> $Dest"
  } finally {
    Remove-Item -Recurse -Force -LiteralPath $extractDir -ErrorAction SilentlyContinue
  }
}

# 把 FFmpeg 的 GPL 文本与来源说明放进产物 licenses/（GUI 与 CLI 都要）。
# 说明里的 Release 链接从清单 base-url 推导（/releases/download/<tag> 换成
# /releases/tag/<tag>），不另写一份 URL —— 清单是唯一出处，换 tag 只改清单。
# GPL 文本缺失直接失败：GPL 二进制不带许可文本不能分发，静默跳过等于漏带。
function Copy-FfmpegLicense([string]$StageDir, [string]$Asset) {
  $src = Join-Path $Root "licenses\FFMPEG-GPLv2.txt"
  if (-not (Test-Path -LiteralPath $src)) {
    throw "FFmpeg GPL text missing: $src (extract COPYING.GPLv2 from the FFmpeg source tarball)"
  }
  $base = Get-FfmpegBase
  if ($base -notmatch '^(.+)/releases/download/([^/]+)$') {
    throw "Unexpected ffmpeg base-url shape: $base"
  }
  $repoUrl = $Matches[1]
  $tag = $Matches[2]
  $version = ($tag -split '-')[0]
  $destDir = Join-Path $StageDir "licenses"
  New-Item -ItemType Directory -Force -Path $destDir | Out-Null
  Copy-Item -LiteralPath $src -Destination (Join-Path $destDir "FFMPEG-GPLv2.txt") -Force
  $note = @"
FFmpeg source note
==================

This package includes a prebuilt FFmpeg binary (bin\ffmpeg.exe), distributed
under the GNU General Public License version 2. The full licence text is
FFMPEG-GPLv2.txt in this folder.

OneAsr does not build FFmpeg. At pack time it downloads the prebuilt archive
below, verifies its SHA-256 against scripts/ffmpeg-checksums.txt, and
extracts only the ffmpeg binary from it:

  Archive: $base/$Asset

Release (derived from the same manifest base-url):
  $repoUrl/releases/tag/$tag

Corresponding FFmpeg source (ffmpeg-$version.tar.xz, published on that
release page):
  $base/ffmpeg-$version.tar.xz
"@
  $utf8NoBomLocal = New-Object System.Text.UTF8Encoding $false
  [System.IO.File]::WriteAllText((Join-Path $destDir "FFMPEG-SOURCE.txt"), $note, $utf8NoBomLocal)
  Write-Host "    ffmpeg license + source note -> $destDir"
}

# 内置字幕字体：清单是 scripts/fonts-checksums.txt。这里只负责装进 GUI 产物。
# python3 在本机可能是商店别名（退出码 9009），那种情况再试 python。
function Invoke-Python {
  param([Parameter(ValueFromRemainingArguments = $true)][string[]]$PyArgs)
  foreach ($name in @("python3", "python")) {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if (-not $cmd) { continue }
    & $cmd.Source @PyArgs
    if ($LASTEXITCODE -eq 0) { return }
    if ($LASTEXITCODE -eq 9009) { continue }
    throw "python failed ($name, exit $LASTEXITCODE)"
  }
  throw "python3/python not found (need 3.11+ for scripts/verify-fonts-manifest.py)"
}

function Install-BundledFonts([string]$StageDir) {
  $script = Join-Path $Root "scripts\verify-fonts-manifest.py"
  $dest = Join-Path $StageDir "fonts"
  $cache = Join-Path $Root "dist\fonts-cache"
  $licenses = Join-Path $StageDir "licenses"
  Invoke-Python $script --install $dest --cache $cache --licenses-dir $licenses
  Write-Host "    bundled fonts -> $dest"
}

# DXC（DirectX Shader Compiler）的来源同样只声明在清单里（scripts/dxc-checksums.txt）。
#
# 为什么产物要带它：D3D12 的着色器编译是**应用的责任**，不在驱动里（Vulkan 相反）。
# Windows 只自带冻结在 SM 5.1 的 FXC；wgpu 找不到 dxcompiler.dll 就静默退 FXC，
# 而我们的 72 条管线在 FXC 上首次装载实测 1051 s（17.5 分钟）—— 同一份二进制带上
# 这两枚 DLL 之后是 4.7–5.6 s。见清单里的实测表与许可说明。
function Get-DxcBase {
  $manifest = Join-Path $Root "scripts\dxc-checksums.txt"
  if (-not (Test-Path -LiteralPath $manifest)) {
    throw "Checksum manifest missing: $manifest"
  }
  $entry = Select-String -Path $manifest -Pattern '^\s*#\s*base-url\s+(\S+)\s*$' | Select-Object -First 1
  if (-not $entry) { throw "No '# base-url <URL>' line (alone on its line) in $manifest" }

  $bad = Select-String -Path $manifest -Pattern '^\s*#\s*base-url\s+\S+\s+\S+' | Select-Object -First 1
  if ($bad) {
    throw "Malformed '# base-url' line at $($bad.LineNumber) in $manifest (must be exactly: '# base-url <URL>')"
  }

  $url = $entry.Matches[0].Groups[1].Value
  if ($url -notmatch '^https://') {
    throw "base-url must be an https:// URL, got '$url' in $manifest"
  }
  return $url
}

# 从清单 base-url 尾部 NuGet 版本号拼出包名（与 verify-dxc-manifest.py 同源）。
# 换版本只改清单，打包脚本不再重复维护版本号。
function Get-DxcAsset {
  $base = Get-DxcBase
  if ($base -notmatch '^https://api\.nuget\.org/v3-flatcontainer/microsoft\.direct3d\.dxc/([0-9]+(?:\.[0-9]+){2,3})$') {
    throw "Unexpected DXC base-url shape (want NuGet flat container + version): $base"
  }
  return "microsoft.direct3d.dxc.$($Matches[1]).nupkg"
}

# 取一份**已校验**的 DXC NuGet 包（缓存优先）。与 ffmpeg 一样：缓存命中与否都要
# 过哈希，内容哈希才是可信凭证。
function Get-DxcPackage([string]$Asset) {
  $manifestName = "dxc-checksums.txt"
  $regen = "python scripts/verify-dxc-manifest.py --print-manifest"
  $cacheDir = Join-Path $Root "dist\dxc-cache"
  $package = Join-Path $cacheDir $Asset
  New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
  if (Test-Path -LiteralPath $package) {
    try {
      Assert-Checksum $package $Asset $manifestName $regen
      Write-Host "    cached   $Asset"
      return $package
    } catch {
      Write-Host "    cached copy rejected, re-downloading"
      Remove-Item -Force -LiteralPath $package
    }
  }
  Write-Host "==> downloading $Asset"
  $url = "$(Get-DxcBase)/$Asset"
  & curl.exe -L --fail --retry 3 -o $package $url
  if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $package)) {
    throw "Failed to download $url"
  }
  Assert-Checksum $package $Asset $manifestName $regen
  return $package
}

# 从 nupkg 里只取出产物需要的成员，并逐枚比对清单里 `# extract` 钉的哈希。
# 用 ZipFile 而不是 Expand-Archive：后者的路径必须是 .zip，nupkg 会被拒。
function Expand-Dxc([string]$Package, [string]$DestDir) {
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $members = [ordered]@{
    "build/native/bin/x64/dxcompiler.dll" = "dxcompiler.dll"
    "build/native/bin/x64/dxil.dll"       = "dxil.dll"
    "LICENSE-LLVM.txt"                    = "licenses\DXC-LICENSE-LLVM.txt"
    "LICENSE-MS.txt"                      = "licenses\DXC-LICENSE-MS.txt"
    "LICENCE-MIT.txt"                     = "licenses\DXC-LICENCE-MIT.txt"
  }
  $zip = [System.IO.Compression.ZipFile]::OpenRead($Package)
  try {
    foreach ($member in $members.Keys) {
      $entry = $zip.GetEntry($member)
      if ($null -eq $entry) { throw "Expected member '$member' inside $Package" }
      $dest = Join-Path $DestDir $members[$member]
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dest) | Out-Null
      [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $dest, $true)
    }
  } finally {
    $zip.Dispose()
  }
  # 包哈希证明「下到的是那个包」；这两行证明「取出来的是那两枚」。
  Assert-ExtractedDxc (Join-Path $DestDir "dxcompiler.dll") "build/native/bin/x64/dxcompiler.dll"
  Assert-ExtractedDxc (Join-Path $DestDir "dxil.dll") "build/native/bin/x64/dxil.dll"
  Write-Host "    extracted dxcompiler.dll + dxil.dll (+ licenses)"
}

function Assert-ExtractedDxc([string]$Path, [string]$Member) {
  $manifest = Join-Path $Root "scripts\dxc-checksums.txt"
  if (-not (Test-Path -LiteralPath $manifest)) {
    throw "Checksum manifest missing: $manifest"
  }
  $pattern = "^\s*#\s*extract\s+" + [regex]::Escape($Member) + "\s+([0-9a-fA-F]{64})\s*$"
  $entry = Select-String -Path $manifest -Pattern $pattern | Select-Object -First 1
  if (-not $entry) { throw "No '# extract $Member <sha256>' line in $manifest" }
  $want = $entry.Matches[0].Groups[1].Value.ToLower()
  $got = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLower()
  if ($got -ne $want) {
    throw ("Extracted {0} does not match {1}`n  expected: {2}`n  actual:   {3}`n" +
      "The package hash matched but the member did not — do not ship it.") -f $Member, $manifest, $want, $got
  }
}

function Find-Iscc {
  $candidates = @(
    "$env:LocalAppData\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
  )
  foreach ($c in $candidates) {
    if (Test-Path -LiteralPath $c) { return $c }
  }
  $fromPath = Get-Command iscc -ErrorAction SilentlyContinue
  if ($fromPath) { return $fromPath.Source }
  return $null
}

# PE Optional Header Subsystem: 2 = IMAGE_SUBSYSTEM_WINDOWS_GUI, 3 = CONSOLE.
function Get-PeSubsystem([string]$ExePath) {
  $bytes = [System.IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $ExePath))
  if ($bytes.Length -lt 0x40) {
    throw "PE too small to parse: $ExePath"
  }
  if ($bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
    throw "Not an MZ executable: $ExePath"
  }
  $pe = [BitConverter]::ToInt32($bytes, 0x3C)
  if ($pe -lt 0 -or ($pe + 0x5E) -ge $bytes.Length) {
    throw "Invalid PE e_lfanew=$pe for $ExePath"
  }
  $sig = [BitConverter]::ToUInt32($bytes, $pe)
  if ($sig -ne 0x00004550) {
    throw "Missing PE signature at offset $pe for $ExePath"
  }
  return [BitConverter]::ToUInt16($bytes, $pe + 0x5C)
}

function Assert-GuiSubsystem([string]$ExePath) {
  $sub = Get-PeSubsystem $ExePath
  if ($sub -ne 2) {
    throw "Refusing to pack console binary (subsystem=$sub, want 2/GUI): $ExePath. Build with cargo build -p oneasr --release."
  }
  Write-Host "    PE subsystem=GUI (2)  $ExePath"
}

function Assert-ConsoleSubsystem([string]$ExePath) {
  $sub = Get-PeSubsystem $ExePath
  if ($sub -ne 3) {
    throw "Refusing to pack GUI binary as CLI (subsystem=$sub, want 3/CONSOLE): $ExePath. Build with cargo build -p oneasr-core --release --bin oneasr-cli."
  }
  Write-Host "    PE subsystem=CONSOLE (3)  $ExePath"
}

# 高压缩 zip：优先 7-Zip 的 -mx=9；没有 7-Zip 时退回 .NET 的 Optimal。
# 不用 Compress-Archive：它只有有限的压缩级别，CLI/GUI 拆包后想把主包压得更小。
# CreateFromDirectory 的 overloaded 形式在 PowerShell 5.1 与 pwsh 都存在。
function New-ZipArchive([string]$SourceDir, [string]$ZipPath) {
  $sevenZip = Get-Command 7z -ErrorAction SilentlyContinue
  if ($sevenZip) {
    $sevenZipExe = $sevenZip.Source
  } else {
    $sevenZipExe = Join-Path $env:ProgramFiles "7-Zip\7z.exe"
    if (-not (Test-Path -LiteralPath $sevenZipExe)) { $sevenZipExe = $null }
  }
  if ($sevenZipExe) {
    if (Test-Path -LiteralPath $ZipPath) { Remove-Item -Force -LiteralPath $ZipPath }
    & $sevenZipExe a -tzip -mx=9 $ZipPath (Join-Path $SourceDir "*")
    if ($LASTEXITCODE -ne 0) { throw "7z failed (exit $LASTEXITCODE): $ZipPath" }
    return
  }
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  if (Test-Path -LiteralPath $ZipPath) { Remove-Item -Force -LiteralPath $ZipPath }
  [System.IO.Compression.ZipFile]::CreateFromDirectory(
    $SourceDir, $ZipPath, [System.IO.Compression.CompressionLevel]::Optimal, $false)
}

$Version = (Get-WorkspaceVersion).Trim()
if ($Version -notmatch '^\d+\.\d+\.\d+([\-+][0-9A-Za-z\.-]+)?$') {
  throw "Invalid [workspace.package] version in Cargo.toml: '$Version'"
}
Write-Host "==> OneAsr pack-release  version=$Version  (from Cargo.toml; single installer)"

# ffmpeg 是随产物分发的第三方二进制，来自本项目 FFmpeg 构建仓库
# eclipse005/oneasr-ffmpeg 的 7.1.2-gpl 版本化 tag（统一 GPL 预编译版）——
# 归档下多少次都不保证内容，所以信任锚点是 scripts/ffmpeg-checksums.txt 里的 sha256。
#
# 产物里那枚 ffmpeg **一律从已校验的归档现场解出**，不复用 bin\ffmpeg.exe：这样
# 「产物里那枚就是钉住的那一枚」不依赖任何本地状态（旧的 bin\ffmpeg.exe 可能是上一版
# 归档解出来的，也可能被人动过）。bin\ffmpeg.exe 随后被刷新成同一枚，供从源码直接
# 跑应用时用（app_root/bin 是第一查找位置）。
$ffmpegAsset = "ffmpeg-windows-x64.zip"
$archive = Get-FfmpegArchive $ffmpegAsset
$verifiedFfmpeg = Join-Path $Root "dist\ffmpeg-cache\ffmpeg.exe"
Expand-Ffmpeg $archive $verifiedFfmpeg
$ffmpeg = Join-Path $Root "bin\ffmpeg.exe"
New-Item -ItemType Directory -Force -Path (Join-Path $Root "bin") | Out-Null
Copy-Item -LiteralPath $verifiedFfmpeg -Destination $ffmpeg -Force

# DXC 同样从已校验的包现场取出（见 scripts/dxc-checksums.txt）。两枚 DLL 进产物
# 根目录 —— wgpu 用 LoadLibrary("dxcompiler.dll") 按**可执行文件所在目录**找它，
# 放 bin\ 找不到。dxil.dll 也得跟它同目录（编译器自己按同一条规则加载签名器）。
$dxcAsset = Get-DxcAsset
$dxcPackage = Get-DxcPackage $dxcAsset
# UI assets are embedded in the binary; only need source assets at compile time.
$ico = Join-Path $Root "assets\icons\app-icon.ico"
if (-not (Test-Path -LiteralPath $ico)) {
  Write-Host "==> generating app-icon.ico"
  python (Join-Path $Root "scripts\gen-app-icon.py")
  if ($LASTEXITCODE -ne 0) { throw "gen-app-icon.py failed" }
}

# ── Build (wgpu GPU + CPU in one binary) ─────────────────────────────
$exeSrc = Join-Path $Root "target\release\oneasr.exe"
$cliSrc = Join-Path $Root "target\release\oneasr-cli.exe"
if (-not $SkipBuild) {
  # --locked：Cargo.lock 已入库，发布构建必须严格按锁定的版本编译。
  # 不加 --locked 时，锁文件与 Cargo.toml 一旦不同步，cargo 会静默重新
  # 解析依赖 —— 同一个 tag 的两台机器可能装上两套不同的依赖。
  Write-Host "==> cargo build --locked -p oneasr --release"
  cargo build --locked -p oneasr --release
  if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
  Write-Host "==> cargo build --locked -p oneasr-core --release --bin oneasr-cli"
  cargo build --locked -p oneasr-core --release --bin oneasr-cli
  if ($LASTEXITCODE -ne 0) { throw "cargo build oneasr-cli failed (exit $LASTEXITCODE)" }
}
if (-not (Test-Path -LiteralPath $exeSrc)) {
  throw "Release binary not found: $exeSrc"
}
if (-not (Test-Path -LiteralPath $cliSrc)) {
  throw "CLI binary not found: $cliSrc"
}
Assert-GuiSubsystem $exeSrc
Assert-ConsoleSubsystem $cliSrc

# ── Stage ────────────────────────────────────────────────────────────
$stage = Join-Path $Root "dist\OneAsr"
Write-Host "==> Staging $stage"
if (Test-Path -LiteralPath $stage) {
  Remove-Item -Recurse -Force -LiteralPath $stage
}
New-Item -ItemType Directory -Force -Path $stage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "bin") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "models") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "output") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "runs") | Out-Null

Copy-Item -LiteralPath $exeSrc -Destination (Join-Path $stage "oneasr.exe") -Force
Copy-Item -LiteralPath $ffmpeg -Destination (Join-Path $stage "bin\ffmpeg.exe") -Force
# DX12 用到的着色器编译器（含许可文本）。wgpu 找不到它就会退到 Windows 自带的
# FXC，首次装载从几秒变成十几分钟，所以它跟 exe 必须同层。
Expand-Dxc $dxcPackage $stage
Copy-FfmpegLicense $stage $ffmpegAsset
Install-BundledFonts $stage
Assert-GuiSubsystem (Join-Path $stage "oneasr.exe")

# CLI 是单独发布的资产，不进主安装目录（也不进 setup.exe / portable.zip）。
$cliStage = Join-Path $Root "dist\OneAsr_cli"
if (Test-Path -LiteralPath $cliStage) {
  Remove-Item -Recurse -Force -LiteralPath $cliStage
}
New-Item -ItemType Directory -Force -Path $cliStage | Out-Null
Copy-Item -LiteralPath $cliSrc -Destination (Join-Path $cliStage "oneasr-cli.exe") -Force
Assert-ConsoleSubsystem (Join-Path $cliStage "oneasr-cli.exe")
# CLI 单独发布也必须自带 ffmpeg（与 GUI 同一枚已校验二进制），否则没装 GUI 就跑不起来。
New-Item -ItemType Directory -Force -Path (Join-Path $cliStage "bin") | Out-Null
Copy-Item -LiteralPath $ffmpeg -Destination (Join-Path $cliStage "bin\ffmpeg.exe") -Force
Copy-FfmpegLicense $cliStage $ffmpegAsset

"" | Set-Content -Path (Join-Path $stage "models\.keep") -Encoding ascii
"" | Set-Content -Path (Join-Path $stage "output\.keep") -Encoding ascii
"" | Set-Content -Path (Join-Path $stage "runs\.keep") -Encoding ascii

$readme = @"
OneAsr $Version
================

Local A/V → SRT (Qwen3-ASR + ForcedAligner)

Layout
------
  oneasr.exe      main app (icons/sfx embedded)
  bin\ffmpeg.exe  media convert
  dxcompiler.dll  HLSL shader compiler for the DX12 backend (keep next to the exes)
  dxil.dll        DXIL signing for the above
  licenses\       third-party licence texts (DXC, FFmpeg, font OFL - see FFMPEG-SOURCE.txt)
  fonts\          built-in subtitle fonts (SIL OFL 1.1); drop extra .ttf/.otf files here
  models\         ASR / Aligner weights (Settings -> download models)
  output\         exported *.srt
  runs\           intermediate work files (safe to delete)

First run
---------
1. Start oneasr.exe
2. Settings -> download ASR + Aligner models
3. Backend Auto/GPU uses the graphics driver (no CUDA Toolkit)
4. Add media -> Start all

Keep the install folder somewhere you can write and models, output and settings
land next to the app. Installed somewhere read-only? They then go to your user
data directory instead; the exact path is shown in Settings and in the startup log.

CLI / Python
------------
  oneasr-cli.exe is distributed separately as OneAsr_<ver>_windows_cli.zip.
  Extract it into this folder beside oneasr.exe and bin\ffmpeg.exe (or pass
  --app-root), then:

    oneasr-cli.exe transcribe --input video.mp4 --language zh --backend auto --output out.srt

  Default --app-root is this folder (bin/ffmpeg + models/). Download models via the GUI first.

"@
$utf8NoBom = New-Object System.Text.UTF8Encoding $false
[System.IO.File]::WriteAllText((Join-Path $stage "README.txt"), $readme, $utf8NoBom)

$cliReadme = @"
OneAsr $Version - CLI
=====================

This package is standalone: it already includes bin\ffmpeg.exe, so no GUI
install is required. Download a model first with
'oneasr-cli.exe download --model 0.6b', then run commands like below.
Pass --app-root <folder> only if your models live in another install folder.
The FFmpeg GPL licence text and source note ship in licenses\FFMPEG-SOURCE.txt.

  oneasr-cli.exe transcribe --input video.mp4 --language zh --backend auto --output out.srt

See 'oneasr-cli.exe --help' for all commands.
"@
[System.IO.File]::WriteAllText((Join-Path $cliStage "README-cli.txt"), $cliReadme, $utf8NoBom)

Write-Host "    staged:"
Get-ChildItem -Recurse $stage -File | ForEach-Object {
  $rel = $_.FullName.Substring($stage.Length + 1)
  Write-Host ("      {0,12:N0}  {1}" -f $_.Length, $rel)
}

# ── Portable zip + Installer ─────────────────────────────────────────
$releaseDir = Join-Path $Root "release"
New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null

$portableZip = Join-Path $releaseDir "OneAsr_${Version}_windows_portable.zip"
Write-Host "==> Portable zip $portableZip"
if (Test-Path -LiteralPath $portableZip) {
  Remove-Item -Force -LiteralPath $portableZip
}
# Zip folder contents so extract yields oneasr.exe at top level of the folder.
$zipStage = Join-Path $Root "dist\OneAsr_portable_stage"
if (Test-Path -LiteralPath $zipStage) {
  Remove-Item -Recurse -Force -LiteralPath $zipStage
}
New-Item -ItemType Directory -Force -Path $zipStage | Out-Null
Copy-Item -Recurse -Force -Path (Join-Path $stage "*") -Destination $zipStage
New-ZipArchive $zipStage $portableZip
Remove-Item -Recurse -Force -LiteralPath $zipStage
Write-Host "    portable: $portableZip  ($([math]::Round((Get-Item $portableZip).Length/1MB, 1)) MB)"

$cliZip = Join-Path $releaseDir "OneAsr_${Version}_windows_cli.zip"
Write-Host "==> CLI zip $cliZip"
New-ZipArchive $cliStage $cliZip
Write-Host "    cli: $cliZip  ($([math]::Round((Get-Item $cliZip).Length/1MB, 1)) MB)"

if (-not $SkipInstaller) {
  $iscc = Find-Iscc
  if (-not $iscc) {
    throw ("Inno Setup 6 (ISCC.exe) not found. Install it from https://jrsoftware.org/isinfo.php, " +
      "or pass -SkipInstaller if you only want dist\OneAsr staged. A release without " +
      "OneAsr_${Version}_windows_setup.exe is not a release.")
  }
  $iss = Join-Path $Root "installer\OneAsr.iss"
  Write-Host "==> ISCC $iscc"
  & $iscc "/DMyAppVersion=$Version" $iss
  if ($LASTEXITCODE -ne 0) { throw "ISCC failed (exit $LASTEXITCODE)" }
  # ISCC 退出码为 0 不等于产物存在（源目录缺失等情况以前会走到这里）。
  $setup = Join-Path $releaseDir "OneAsr_${Version}_windows_setup.exe"
  if (-not (Test-Path -LiteralPath $setup)) {
    throw "ISCC exited 0 but no installer was produced: $setup"
  }
  Write-Host "    installer: $setup"
}

Write-Host ""
Write-Host "==> Done."
Write-Host "    Portable stage: dist\OneAsr\"
# 只报告真正产出的东西：以前缺安装器也照样打印它的路径，本地很容易误判成成功。
if (-not (Test-Path -LiteralPath $portableZip)) {
  throw "Portable zip missing after packaging: $portableZip"
}
Write-Host "    Portable zip:   $portableZip"
if (-not (Test-Path -LiteralPath $cliZip)) {
  throw "CLI zip missing after packaging: $cliZip"
}
Write-Host "    CLI zip:        $cliZip"
$setupPath = Join-Path $releaseDir "OneAsr_${Version}_windows_setup.exe"
if (Test-Path -LiteralPath $setupPath) {
  Write-Host "    Installer:      $setupPath"
} else {
  Write-Host "    Installer:      skipped (-SkipInstaller)"
}
