[Setup]
AppId={{8E4C9A12-3F7B-4C8A-9D1E-5B6A2E1F4C90}
AppName=DeskPresent
AppVersion=0.7.1
AppPublisher=Not-RK
DefaultDirName={localappdata}\DeskPresent
DefaultGroupName=DeskPresent
OutputDir=..\dist
OutputBaseFilename=DeskPresent-Setup
SetupIconFile=..\assets\icon.ico
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\DeskPresent.exe
CloseApplications=yes
CloseApplicationsFilter=DeskPresent.exe,livewall.exe
RestartApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a Desktop shortcut"; GroupDescription: "Additional icons:"; Flags: unchecked

[Files]
Source: "..\target\release\DeskPresent.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\DeskPresent"; Filename: "{app}\DeskPresent.exe"
Name: "{group}\Uninstall DeskPresent"; Filename: "{uninstallexe}"
Name: "{userdesktop}\DeskPresent"; Filename: "{app}\DeskPresent.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\DeskPresent.exe"; Description: "Launch DeskPresent"; Flags: nowait postinstall

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/F /IM DeskPresent.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM livewall.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);
  Result := '';
end;
