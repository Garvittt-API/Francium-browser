#ifndef AppVersion
  #define AppVersion "0.1.1"
#endif

[Setup]
AppName=Francium
AppVersion={#AppVersion}
AppVerName=Francium v{#AppVersion}
AppPublisher=Francium contributors
AppId={{5A9E4A57-9E6B-4A88-85F1-DC4AA10509A1}}
AppSupportURL=https://github.com/Garvittt-API/Francium-browser
AppUpdatesURL=https://github.com/Garvittt-API/Francium-browser/releases
DefaultDirName={localappdata}\Programs\Francium
DefaultGroupName=Francium
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
SetupIconFile=..\assets\icon.ico
OutputDir=..\dist
OutputBaseFilename=Francium-Setup-v{#AppVersion}-win-x64
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\Francium.exe
VersionInfoVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop icon"; \
  GroupDescription: "Additional icons:"; Flags: unchecked
Name: "deleteuserdata"; Description: "Delete Francium settings, session, and history data"; \
  GroupDescription: "User data:"; Flags: unchecked

[Files]
Source: "..\Francium.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\logo.png"; DestDir: "{app}\docs"; Flags: ignoreversion
#ifexist "..\docs\screenshot.png"
Source: "..\docs\screenshot.png"; DestDir: "{app}\docs"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\Francium"; Filename: "{app}\Francium.exe"
Name: "{autodesktop}\Francium"; Filename: "{app}\Francium.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Francium.exe"; Description: "Launch Francium"; \
  Flags: postinstall nowait skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\Francium"; Tasks: deleteuserdata
