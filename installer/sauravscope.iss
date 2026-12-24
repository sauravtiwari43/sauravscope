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

[UninstallDelete]
; The app's own preferences. Nothing else is ever written.
Type: files; Name: "{userappdata}\SauravScope\settings.txt"
Type: dirifempty; Name: "{userappdata}\SauravScope"
