; Makes "Djer Setup.exe". Build Djer.exe first and put it beside this file, with a copy of Djer's bin folder.
[Setup]
AppId={{6B0B6E0B-6C0C-4D3E-9C55-4B1D0E7A9D31}
AppName=Djer
AppVersion=1.0.0
AppPublisher=TheWasabiBG
; For this user only, so Windows doesn't ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Djer
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\Djer.exe
WizardStyle=modern
SolidCompression=yes
OutputDir=dist
OutputBaseFilename=Djer Setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "Djer.exe"; DestDir: "{app}"; Flags: ignoreversion
; Djer looks for its tools here, and can update them without an administrator.
Source: "bin\*"; DestDir: "{localappdata}\Djer\bin"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\Djer"; Filename: "{app}\Djer.exe"
Name: "{autodesktop}\Djer"; Filename: "{app}\Djer.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Djer.exe"; Description: "{cm:LaunchProgram,Djer}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; The tools, also the ones Djer updated. The settings, history and downloaded songs stay.
Type: filesandordirs; Name: "{localappdata}\Djer\bin"
