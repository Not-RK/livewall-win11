[Setup]
AppId={{8E4C9A12-3F7B-4C8A-9D1E-5B6A2E1F4C90}
AppName=FerroPane
AppVersion=0.5.2
AppPublisher=Not-RK
DefaultDirName={localappdata}\LiveWall
DefaultGroupName=FerroPane
OutputDir=..\dist
OutputBaseFilename=LiveWall-Setup
SetupIconFile=..\assets\icon.ico
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\livewall.exe
CloseApplications=yes
CloseApplicationsFilter=livewall.exe
RestartApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a Desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "..\target\release\livewall.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\FerroPane"; Filename: "{app}\livewall.exe"
Name: "{group}\Uninstall FerroPane"; Filename: "{uninstallexe}"
Name: "{userdesktop}\FerroPane"; Filename: "{app}\livewall.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\livewall.exe"; Description: "Launch FerroPane"; Flags: nowait postinstall skipifsilent

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/F /IM livewall.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);
  Result := '';
end;
