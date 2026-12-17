[Setup]
AppName=LiveWall
AppVersion=0.2.0
AppPublisher=Not-RK
DefaultDirName={localappdata}\LiveWall
DefaultGroupName=LiveWall
OutputDir=..\dist
OutputBaseFilename=LiveWall-Setup
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\livewall.exe

[Tasks]
Name: "desktopicon"; Description: "Create a Desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "..\target\release\livewall.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\LiveWall"; Filename: "{app}\livewall.exe"
Name: "{group}\Uninstall LiveWall"; Filename: "{uninstallexe}"
Name: "{userdesktop}\LiveWall"; Filename: "{app}\livewall.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\livewall.exe"; Description: "Launch LiveWall"; Flags: nowait postinstall skipifsilent
