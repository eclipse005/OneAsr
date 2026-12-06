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
; /ONEASRPROMPT 让卸载程序先弹出「只卸程序 / 全部清理」。/SILENT 只是
; 关掉 Inno 自带的那句「彻底删除全部组件」，避免和上面的选择矛盾。
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"; Parameters: "/SILENT /ONEASRPROMPT"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; 日志不是用户的作品，两种卸载都删。
; settings.json / hotword.json / stats.jsonl / models / output / tasks
; 默认留下，重装到同一目录可以继续用。「全部清理」在 [Code] 里删 —— 安装目录与
; 用户数据目录（%LOCALAPPDATA%\OneAsr）两处都清，数据根可能不在安装目录里。
Type: files; Name: "{app}\oneasr-error.log"
Type: files; Name: "{app}\oneasr-error.log.old"
Type: files; Name: "{app}\oneasr-serve.log"
Type: files; Name: "{app}\oneasr-task-*.log"

; 直接双击 unins000.exe（没带 /SILENT）时，Inno 还会再问一次。
; 这句不能再说「删除全部组件」，否则和「只卸载程序」相反。
[Messages]
chinesesimplified.ConfirmUninstall=即将卸载 %1。%n%n若选择了只卸载程序，模型、热词和设置会留在安装目录或用户数据目录里。确定继续吗？
english.ConfirmUninstall=%1 will be uninstalled.%n%nIf you chose to uninstall the program only, models and settings stay in the install folder or in the user data folder. Continue?

[CustomMessages]
; 两个按钮渲染成 Windows 命令链接（TASKDIALOG_BUTTON）：标题太长会被截断、挤成几行，
; 所以按钮只放短标签，解释性的句子全部写在 UninstallChoiceText 里。
chinesesimplified.UninstallChoiceHeading=卸载 OneAsr
chinesesimplified.UninstallChoiceText=选择卸载时怎么处理已经下载的模型和设置。%n%n只卸载程序：保留模型、热词、统计、任务记录、输出和设置，重装到同一目录可以继续用，不用重新下载。%n%n全部清理：连它们一起删掉，删了就要重新下载，而且不能恢复。
chinesesimplified.UninstallKeepButton=只卸载程序（推荐）
chinesesimplified.UninstallWipeButton=全部清理
chinesesimplified.UninstallWipeHeading=确定全部清理？
chinesesimplified.UninstallWipeText=模型、热词、统计、任务记录、输出和设置会被删除，不能恢复。
chinesesimplified.UninstallWipeYes=全部清理
chinesesimplified.UninstallWipeNo=返回
english.UninstallChoiceHeading=Uninstall OneAsr
english.UninstallChoiceText=Choose what to do with downloaded models and settings.%n%nUninstall program only: keeps models, hotwords, statistics, task history, output and settings, so reinstalling into the same folder reuses them without downloading again.%n%nRemove everything: deletes them too. This cannot be undone, and the next install downloads the models again.
english.UninstallKeepButton=Uninstall program only (recommended)
english.UninstallWipeButton=Remove everything
english.UninstallWipeHeading=Remove everything?
english.UninstallWipeText=Models, hotwords, statistics, task history, output and settings will be deleted. This cannot be undone.
english.UninstallWipeYes=Remove everything
english.UninstallWipeNo=Go back

[Code]
var
  WipeUserData: Boolean;
  HadOneAsrBinary: Boolean;

function PromptSwitchPresent: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/ONEASRPROMPT') = 0 then
    begin
      Result := True;
      Exit;
    end;
end;

{ 两个按钮就必须用 MB_YESNO：TaskDialogMsgBox 的 ButtonLabels 要和按钮数一一对应，
  MB_YESNOCANCEL 只配两条标签，运行时会直接报参数错误，卸载流程走不下去。 }
function AskUninstallChoice: Integer;
begin
  Result := TaskDialogMsgBox(
    ExpandConstant('{cm:UninstallChoiceHeading}'),
    ExpandConstant('{cm:UninstallChoiceText}'),
    mbInformation, MB_YESNO, [
    ExpandConstant('{cm:UninstallKeepButton}'),
    ExpandConstant('{cm:UninstallWipeButton}')],
    IDYES);
end;

function ConfirmWipe: Integer;
begin
  Result := TaskDialogMsgBox(
    ExpandConstant('{cm:UninstallWipeHeading}'),
    ExpandConstant('{cm:UninstallWipeText}'),
    mbConfirmation, MB_YESNO, [
    ExpandConstant('{cm:UninstallWipeYes}'),
    ExpandConstant('{cm:UninstallWipeNo}')],
    IDNO);
end;

function InitializeUninstall: Boolean;
var
  Choice: Integer;
begin
  WipeUserData := False;
  { 卸载开始时记下安装目录里确实有本程序的主程序：走到 usPostUninstall 时 oneasr.exe
    已经被 Inno 删掉，那时候再判断这个目录是不是本程序的就来不及了。 }
  HadOneAsrBinary := FileExists(AddBackslash(ExpandConstant('{app}')) + '{#MyAppExeName}');
  Result := True;
  { 脚本、winget 走 QuietUninstallString，不带 /ONEASRPROMPT：只卸程序。 }
  if UninstallSilent and (not PromptSwitchPresent) then
  begin
    Log('Silent uninstall: keeping models and settings');
    Exit;
  end;

  while True do
  begin
    Choice := AskUninstallChoice;
    { 关掉对话框（Esc 或右上角的 X）返回 0，按取消处理。 }
    if (Choice <> IDYES) and (Choice <> IDNO) then
    begin
      Result := False;
      Exit;
    end;
    if Choice = IDYES then
    begin
      Log('Uninstall: keep models and settings');
      Exit;
    end;
    if ConfirmWipe = IDYES then
    begin
      WipeUserData := True;
      Log('Uninstall: remove models and settings');
      Exit;
    end;
  end;
end;

procedure DeleteTree(const Path: String);
begin
  if DirExists(Path) then
    if not DelTree(Path, True, True, True) then
      Log('Could not fully delete ' + Path);
end;

function ShellDir(const Constant: String): String;
begin
  Result := '';
  try
    Result := RemoveBackslash(ExpandConstant(Constant));
  except
    Result := '';
  end;
end;

{ 盘符根目录、用户主目录或「本地应用数据」根上不能递归删：安装目录和数据目录都过这一道。 }
function InstallDirIsProtected(const Dir: String): Boolean;
var
  Root: String;
begin
  Root := AddBackslash(ExtractFileDrive(Dir));
  Result :=
    (Dir = '') or
    (CompareText(AddBackslash(Dir), Root) = 0) or
    (CompareText(Dir, ShellDir('{%USERPROFILE}')) = 0) or
    (CompareText(Dir, ShellDir('{localappdata}')) = 0) or
    (CompareText(Dir, ShellDir('{userdocs}')) = 0);
end;

{ 只删 OneAsr 自己写出来的东西，不递归删整个目录：目标目录可能是跟别的软件共用的。 }
procedure DeleteDataAt(const Dir: String);
var
  Base: String;
begin
  if Dir = '' then
    Exit;
  Base := AddBackslash(Dir);
  DeleteTree(Base + 'models');
  DeleteTree(Base + 'output');
  DeleteTree(Base + 'runs');
  DeleteTree(Base + 'tasks');
  DeleteFile(Base + 'settings.json');
  DeleteFile(Base + 'hotword.json');
  DeleteFile(Base + 'stats.jsonl');
end;

{ 数据根不一定就是安装目录：装到不可写的目录（/ALLUSERS 装进 C:\Program Files）时，应用把
  models/output/runs/tasks 和 settings.json 放在 %LOCALAPPDATA%\OneAsr；设了
  ONEASR_DATA_DIR 时则由用户指定。只清安装目录的话，这两处的模型和设置会原样留着。 }
procedure DeleteUserData;
var
  App, Dir: String;
begin
  App := RemoveBackslash(ExpandConstant('{app}'));
  DeleteDataAt(App);

  Dir := ShellDir('{localappdata}');
  if Dir <> '' then
  begin
    Dir := AddBackslash(Dir) + '{#MyAppName}';
    if (CompareText(Dir, App) <> 0) and (not InstallDirIsProtected(Dir)) then
      DeleteDataAt(Dir);
  end;

  Dir := RemoveBackslash(Trim(GetEnv('ONEASR_DATA_DIR')));
  if (Dir <> '') and (CompareText(Dir, App) <> 0) and (not InstallDirIsProtected(Dir)) then
    DeleteDataAt(Dir);
end;

{ 走到这里时卸载程序已经从临时目录运行，安装目录里的 unins000 也删掉了。 }
procedure RemoveInstallDir;
var
  App: String;
begin
  App := RemoveBackslash(ExpandConstant('{app}'));
  if InstallDirIsProtected(App) then
  begin
    Log('Not removing the install folder itself: ' + App);
    Exit;
  end;
  { 只有「目录名就是 OneAsr」而且卸载开始时里面确实有本程序的主程序，才当独立目录整棵删。
    装到 D:\Apps 这种跟别的软件共用的目录时（目录名不是 OneAsr），DelTree 会把别人的东西
    一起带走 —— 那种情况只 RemoveDir：它只在目录空了时才收掉，非空就原样留着。 }
  if HadOneAsrBinary and (CompareText(ExtractFileName(App), '{#MyAppName}') = 0) then
  begin
    if not DelTree(App, True, True, True) then
      Log('Could not fully remove ' + App);
    Exit;
  end;
  if DirExists(App) and (not RemoveDir(App)) then
    Log('Install folder is not empty; leaving it: ' + App);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and WipeUserData then
  begin
    try
      DeleteUserData;
      RemoveInstallDir;
    except
      Log('Cleanup failed: ' + GetExceptionMessage);
    end;
  end;
end;

{ 「应用」里的卸载项不走开始菜单快捷方式，得把同样的参数写进 UninstallString。 }
procedure ArmUninstallPrompt;
var
  Root: Integer;
  Key, S: String;
begin
  { 卸载登记写在 64 位视图。HKCU/HKLM 在脚本里仍可能落到 32 位视图，会查不到刚写好的项。 }
  if IsAdminInstallMode then
    Root := HKLM64
  else
    Root := HKCU64;
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#MyAppId}_is1';
  { #define 里的 {{ 只给脚本指令转义。原样贴进字符串会多一个左花括号，登记就对不上。 }
  StringChange(Key, '{{', '{');
  if not RegQueryStringValue(Root, Key, 'UninstallString', S) then
  begin
    Log('UninstallString not found; Apps entry keeps the stock prompt');
    Exit;
  end;
  if Pos('/ONEASRPROMPT', UpperCase(S)) > 0 then
    Exit;
  if not RegWriteStringValue(Root, Key, 'UninstallString', S + ' /SILENT /ONEASRPROMPT') then
    Log('Could not update UninstallString');
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    ArmUninstallPrompt;
end;
