; OneAsr Windows installer (Inno Setup 6)
; Single product package — wgpu GPU + CPU in one binary.
; Stage payload: scripts/pack-release.ps1 → dist\OneAsr\
;
;   iscc /DMyAppVersion=0.1.0 installer\OneAsr.iss

#define MyAppName "OneAsr"
; 版本号只有一个出处：根 Cargo.toml 的 [workspace.package] version。
; 打包脚本读它，再用 /DMyAppVersion=<ver> 传进来。这里不再给默认值 ——
; 以前缺参数会静默按 0.1.0 打包，产物名与仓库版本对不上却照样成功。
#ifndef MyAppVersion
  #error MyAppVersion is not defined. Build through scripts/pack-release.ps1 (it reads Cargo.toml), or pass /DMyAppVersion=<version> to ISCC explicitly.
#endif
#define MyAppPublisher "OneAsr"
#define MyAppExeName "oneasr.exe"
#define MyAppId "{{A7C3E2B1-4D5F-4A8E-9C1D-2E3F4A5B6C7D}"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
; Models download into {app} next to the exe, so the default must stay in
; the user profile even for elevated installs - C:\Program Files would make
; every model download fail with access denied (os error 5).
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\release
OutputBaseFilename=OneAsr_{#MyAppVersion}_windows_setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
; Per-user only: the old dialog radio ("install for all users") sent {autopf}
; to C:\Program Files where the app cannot write models/.
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 不写这条时，卸载项显示的是 AppVerName（带版本号「OneAsr 2.0.0」）。
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupIconFile=..\assets\icons\app-icon.ico
; auto：首次安装仍可选目录；覆盖安装（同一个 AppId 再跑一遍安装包，Inno 没有独立的
; 「升级」路径）沿用上次目录，不再重复问一次。
DisableDirPage=auto
SetupLogging=yes

[Languages]
; Chinese first (vendored — not in stock Inno "Languages" install).
; English from the compiler install.
Name: "chinesesimplified"; MessagesFile: "languages\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\OneAsr\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Dirs]
Name: "{app}\models"; Flags: uninsalwaysuninstall
Name: "{app}\output"; Flags: uninsalwaysuninstall
Name: "{app}\runs"; Flags: uninsalwaysuninstall

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; 卸载只清理程序自产的设置与日志（Inno 默认不碰 [Files] 之外的文件，这里要显式列）。
; models / output / history / hotword.json / stats.jsonl 是用户数据，留在原地：
; 重装后模型（本机实测 7.5 GB）与热词库可直接复用，不必重新下载。
Type: files; Name: "{app}\settings.json"
Type: files; Name: "{app}\oneasr-error.log"
Type: files; Name: "{app}\oneasr-error.log.old"
Type: files; Name: "{app}\oneasr-serve.log"
Type: files; Name: "{app}\oneasr-task-*.log"
