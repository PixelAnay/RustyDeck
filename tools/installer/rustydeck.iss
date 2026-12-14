; RustyDeck per-user installer (Inno Setup 6). BLUEPRINT M11.3. No admin rights, nothing system-wide.
;
; Build (after tools\release\package.ps1):
;   iscc /DAppVersion=0.1.0 /DSourceDir=..\..\dist\rustydeck-0.1.0-windows-x64 tools\installer\rustydeck.iss
; or:  .\tools\installer\build.ps1
; Output: dist\rustydeck-<version>-setup.exe
;
; No logo or icon is set on purpose: the project has none yet (AGENTS.md). Add SetupIconFile and [Icons] IconFilename
; entries when the owner supplies one.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\rustydeck-" + AppVersion + "-windows-x64"
#endif

[Setup]
; Fixed GUID: it identifies this app for upgrades and uninstall. Never change it.
AppId={{6E1D3A52-7C4B-4F0E-9B38-2F5A8C41D7E6}
AppName=RustyDeck
AppVersion={#AppVersion}
AppPublisher=RustyDeck
AppPublisherURL=https://github.com/PixelAnay/RustyDeck
AppSupportURL=https://github.com/PixelAnay/RustyDeck/issues
DefaultDirName={autopf}\RustyDeck
DefaultGroupName=RustyDeck
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#SourceDir}\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=rustydeck-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName=RustyDeck
; Close a running agent before files are replaced, and do not restart other programs.
CloseApplications=yes
RestartApplications=no
CloseApplicationsFilter=rustydeck-agent.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "autostart"; Description: "Start RustyDeck when I sign in to Windows"; Flags: unchecked

[Files]
Source: "{#SourceDir}\rustydeck-agent.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\panel\*"; DestDir: "{app}\panel"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceDir}\editor\*"; DestDir: "{app}\editor"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceDir}\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
; The phone app is optional in the package (package.ps1 -SkipAndroid leaves it out).
Source: "{#SourceDir}\rustydeck.apk"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\RustyDeck"; Filename: "{app}\rustydeck-agent.exe"; WorkingDir: "{app}"
Name: "{group}\RustyDeck demo mode"; Filename: "{app}\rustydeck-agent.exe"; Parameters: "--demo"; WorkingDir: "{app}"
Name: "{group}\Uninstall RustyDeck"; Filename: "{uninstallexe}"
Name: "{userdesktop}\RustyDeck"; Filename: "{app}\rustydeck-agent.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
; Same value the agent writes itself (AUTOSTART_NAME "RustyDeck"), so the editor toggle and the installer agree.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "RustyDeck"; ValueData: """{app}\rustydeck-agent.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\rustydeck-agent.exe"; Description: "Start RustyDeck now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop the agent so its files can be removed. Fails quietly when it is not running.
Filename: "{sys}\taskkill.exe"; Parameters: "/IM rustydeck-agent.exe /F"; Flags: runhidden; RunOnceId: "StopAgent"

[UninstallDelete]
; Files the agent creates next to itself (self-update swap). User settings in %APPDATA%\RustyDeck are NOT removed.
Type: files; Name: "{app}\rustydeck-agent.exe.old"

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    if not UninstallSilent then
      MsgBox('RustyDeck is removed. Your settings and paired devices stay in ' + ExpandConstant('{userappdata}\RustyDeck') + '. Delete that folder to remove them too.', mbInformation, MB_OK);
end;
