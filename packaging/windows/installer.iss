[Setup]
AppId={{7F6A3C29-9A61-4C4D-9F63-8E5D7E4A1001}
AppName=Photo Resizer & Renamer
AppVersion={#MyAppVersion}
AppPublisher=furcy75
AppPublisherURL=https://github.com/furcy75/photo-resizer-renamer
DefaultDirName={autopf}\Photo Resizer & Renamer
DefaultGroupName=Photo Resizer & Renamer
DisableProgramGroupPage=yes
LicenseFile=..\..\LICENSE
SetupIconFile=..\..\assets\app.ico
OutputDir=..\..\dist
OutputBaseFilename=photo-resizer-renamer-setup-x64
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\release\photo-resizer-renamer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Photo Resizer & Renamer"; Filename: "{app}\photo-resizer-renamer.exe"
Name: "{autodesktop}\Photo Resizer & Renamer"; Filename: "{app}\photo-resizer-renamer.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\photo-resizer-renamer.exe"; Description: "{cm:LaunchProgram,Photo Resizer & Renamer}"; Flags: nowait postinstall skipifsilent
