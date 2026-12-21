; The Windows download: Tags-Setup-windows-x64.exe, made with Inno Setup 6 from the folder
; scripts/bundle_windows.sh builds (dist\Tags-windows-x64). Run from the repository root:
;   iscc /DAppVersion=0.0.6 packaging\windows\tags.iss
; Installs for the current user, without administrator rights, into
; %LOCALAPPDATA%\Programs\Tags, where Tags can update itself from the release's
; Tags-windows-x64.zip (src/update.rs). Adds Tags to the Start menu and to Settings › Apps,
; whose Uninstall keeps your library in %USERPROFILE%\.tags.

#ifndef AppVersion
  #error Pass /DAppVersion=<version>
#endif

[Setup]
AppId={{8F3C5E2A-6B1D-4C7E-9A2F-3D5B7E1C9A40}
AppName=Tags
AppVersion={#AppVersion}
AppVerName=Tags {#AppVersion}
AppPublisher=s41r4j
AppPublisherURL=https://s41r4j.github.io/TAGS/
AppSupportURL=https://github.com/s41r4j/TAGS/issues
AppUpdatesURL=https://github.com/s41r4j/TAGS/releases
DefaultDirName={localappdata}\Programs\Tags
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\..\dist
OutputBaseFilename=Tags-Setup-windows-x64
SetupIconFile=tags.ico
UninstallDisplayIcon={app}\Tags.exe
UninstallDisplayName=Tags
WizardStyle=modern
Compression=lzma2/normal
SolidCompression=yes
LZMAUseSeparateProcess=yes
; Closes a running Tags before replacing it, and offers to start it again afterwards.
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\dist\Tags-windows-x64\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Tags"; Filename: "{app}\Tags.exe"
Name: "{autodesktop}\Tags"; Filename: "{app}\Tags.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Tags.exe"; Description: "{cm:LaunchProgram,Tags}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop Tags if it is running in the background, so its files can be removed.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM Tags.exe"; Flags: runhidden; RunOnceId: "StopTags"

[Registry]
; "Open at login" (set from Tags' Settings) goes when Tags does.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Tags"; Flags: uninsdeletevalue dontcreatekey

[UninstallDelete]
; Files Tags made beside itself (update staging, a downloaded model). Your library is elsewhere.
Type: filesandordirs; Name: "{app}"
