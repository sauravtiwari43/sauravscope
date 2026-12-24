; Builds SauravScope-Setup-<version>.exe with Inno Setup 6.
; Run installer\build.ps1 rather than compiling this directly.

#ifndef AppVersion
  #error Pass /DAppVersion=x.y.z
#endif

[Setup]
AppId={{7B0E6C52-3C1D-4B7E-9A5F-5A0C1E8D42B7}
AppName=SauravScope
AppVersion={#AppVersion}
AppVerName=SauravScope {#AppVersion}
AppPublisher=Saurav Tiwari
VersionInfoVersion={#AppVersion}
VersionInfoDescription=SauravScope installer
; Installs for one person with no administrator prompt, unless they choose otherwise.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\SauravScope
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\sauravscope.exe
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
OutputDir=..\dist
OutputBaseFilename=SauravScope-Setup-{#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\sauravscope.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\SauravScope"; Filename: "{app}\sauravscope.exe"
Name: "{autodesktop}\SauravScope"; Filename: "{app}\sauravscope.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\sauravscope.exe"; Description: "{cm:LaunchProgram,SauravScope}"; Flags: nowait postinstall skipifsilent
; "Check for updates" in the app installs quietly and then starts it again.
Filename: "{app}\sauravscope.exe"; Flags: nowait runasoriginaluser; Check: IsUpdate

[UninstallRun]
; Ends the part beside the clock and takes the app out of sign-in and Explorer.
Filename: "{app}\sauravscope.exe"; Parameters: "--forget"; Flags: runhidden; RunOnceId: "Forget"

[UninstallDelete]
; The app's own files. Nothing else is ever written.
Type: files; Name: "{userappdata}\SauravScope\settings.txt"
Type: files; Name: "{userappdata}\SauravScope\watch.txt"
Type: files; Name: "{userappdata}\SauravScope\history\*.scan"
Type: dirifempty; Name: "{userappdata}\SauravScope\history"
Type: files; Name: "{localappdata}\SauravScope\names.index"
Type: filesandordirs; Name: "{localappdata}\SauravScope\update"
Type: dirifempty; Name: "{localappdata}\SauravScope"
Type: dirifempty; Name: "{userappdata}\SauravScope"

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

{ The copy beside the clock would keep the old file in use. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
  Old: String;
  Settings: AnsiString;
begin
  Old := ExpandConstant('{app}\sauravscope.exe');
  { Version 0.2.0 and older would take this word for a folder to scan. }
  if LoadStringFromFile(ExpandConstant('{userappdata}\SauravScope\settings.txt'), Settings) then;
  if FileExists(Old) and ((Pos('anywhere=', String(Settings)) > 0) or
     FileExists(ExpandConstant('{localappdata}\SauravScope\names.index')) or
     RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'SauravScope')) then
    Exec(Old, '--stop', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
