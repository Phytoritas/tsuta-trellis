; The installer of Tsuta Trellis. pack.ps1 builds it and hands over the version.

#define Name "Tsuta Trellis"
#define Program "tsuta-trellis.exe"
#define Page "https://github.com/Phytoritas/tsuta-trellis"

[Setup]
AppId={{5B0C2C52-3F0B-4B0E-9C5E-7D3A6E1F42B8}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher=Phytoritas
AppPublisherURL={#Page}
AppSupportURL={#Page}/issues
AppUpdatesURL={#Page}/releases
AppCopyright=Copyright (c) 2026 Phytoritas
VersionInfoVersion={#Version}
SetupArchitecture=x64
MinVersion=10.0.19041
; Only for the user who installs it, so Windows asks for no administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#Name}
DisableProgramGroupPage=yes
DisableReadyPage=yes
; Trellis is asked to end by itself, see below.
CloseApplications=no
UninstallDisplayName={#Name}
UninstallDisplayIcon={app}\{#Program}
SetupIconFile=..\crates\app\icon\tsuta-trellis.ico
WizardStyle=modern dynamic windows11
WizardImageFile=pictures\side-light.png
WizardImageFileDynamicDark=pictures\side-dark.png
WizardSmallImageFile=pictures\logo.png
WizardSmallImageFileDynamicDark=pictures\logo.png
ShowLanguageDialog=no
Compression=lzma2/ultra64
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=Tsuta-Trellis-Setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
en.StillAtWork=Tsuta Trellis is still working on files. Wait until it is done, then go back and try again.
ko.StillAtWork=Tsuta Trellis가 아직 파일 작업을 하고 있습니다. 작업이 끝난 뒤 뒤로 가서 다시 시도해 주세요.
en.StillAtWorkRemoving=Tsuta Trellis is still working on files. Wait until it is done, then uninstall it again.
ko.StillAtWorkRemoving=Tsuta Trellis가 아직 파일 작업을 하고 있습니다. 작업이 끝난 뒤 다시 제거해 주세요.
en.RemoveSettings=Do you also want to delete the favorites, tags and other settings of Tsuta Trellis?
ko.RemoveSettings=Tsuta Trellis의 즐겨찾기, 태그, 설정도 함께 지울까요?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "startup"; Description: "{cm:AutoStartProgram,{#Name}}"; Flags: unchecked

[InstallDelete]
Type: files; Name: "{app}\*.old"

[Files]
Source: "..\target\release\{#Program}"; DestDir: "{app}"; BeforeInstall: SetAside; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\{#Program}"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\{#Program}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#Name}"; ValueData: """{app}\{#Program}"" --tray"; Tasks: startup

[Run]
Filename: "{app}\{#Program}"; Parameters: "{code:AsBefore}"; Description: "{cm:LaunchProgram,{#Name}}"; Flags: nowait postinstall skipifsilent
; An update without questions puts Trellis back beside the clock.
Filename: "{app}\{#Program}"; Parameters: "--tray --last-tabs"; Flags: nowait skipifnotsilent; Check: WasRunning

[UninstallDelete]
Type: files; Name: "{app}\*.old"

[Code]
const
  Paths = 'Software\Microsoft\Windows\CurrentVersion\App Paths\{#Program}';
  Run = 'Software\Microsoft\Windows\CurrentVersion\Run';
  Approved = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';

var
  Running: Boolean;

function WasRunning: Boolean;
begin
  Result := Running;
end;

{ After an update the tabs are open again. }
function AsBefore(Param: String): String;
begin
  if Running then
    Result := '--last-tabs'
  else
    Result := '';
end;

{ An open Trellis saves its tabs and ends. While it copies or moves files it stays, and this returns False. }
function EndTrellis: Boolean;
var
  Code: Integer;
  Installed: String;
begin
  Installed := ExpandConstant('{app}\{#Program}');
  Result := not FileExists(Installed) or (Exec(Installed, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Running := CheckForMutexes('Local\TsutaTrellis');
  if not EndTrellis then
    Result := CustomMessage('StillAtWork');
end;

{ Windows can hold the file of an ended program for some time. It gives way under another name. }
procedure SetAside;
var
  Installed: String;
begin
  Installed := ExpandConstant('{app}\{#Program}');
  if FileExists(Installed) and not DeleteFile(Installed) then
    RenameFile(Installed, Installed + GetDateTimeString('-yyyymmddhhnnss', #0, #0) + '.old');
end;

function InitializeUninstall: Boolean;
begin
  Result := EndTrellis;
  if not Result then
    SuppressibleMsgBox(CustomMessage('StillAtWorkRemoving'), mbError, MB_OK, IDOK);
end;

{ Trellis writes these itself. Another copy of it elsewhere on the PC keeps its own. }
function PointsHere(Key, Name: String): Boolean;
var
  Text: String;
begin
  Result := RegQueryStringValue(HKCU, Key, Name, Text) and (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Text)) > 0);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Settings: String;
begin
  if Step <> usPostUninstall then
    Exit;
  if PointsHere(Paths, '') then
    RegDeleteKeyIncludingSubkeys(HKCU, Paths);
  if PointsHere(Run, '{#Name}') then
  begin
    RegDeleteValue(HKCU, Run, '{#Name}');
    RegDeleteValue(HKCU, Approved, '{#Name}');
  end;
  Settings := ExpandConstant('{userappdata}\{#Name}');
  if DirExists(Settings) and not UninstallSilent and (MsgBox(CustomMessage('RemoveSettings'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    DelTree(Settings, True, True, True);
end;
