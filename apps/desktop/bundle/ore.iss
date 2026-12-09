; Ore's installer for Windows, built with Inno Setup 6 by scripts/release/windows.sh:
;   ISCC /DVersion=0.1.0 /DProgram=path\to\ore.exe /DNotices=path\to\ThirdPartyNotices.txt /DArch=x64
;        /O<folder> apps\desktop\bundle\ore.iss
; It installs Ore for the person alone, without asking for an administrator: ore.exe in
; %LOCALAPPDATA%\Programs\Ore, with its uninstaller and third-party notices beside it, where Ore's
; updater (crates/ore-update/src/windows.rs) finds it and later puts each newer ore.exe, and its
; notices, in their place.

#ifndef Version
  #error Pass the version: /DVersion=0.1.0
#endif
#ifndef Program
  #error Pass the program to install: /DProgram=target\x86_64-pc-windows-msvc\release\ore.exe
#endif
#ifndef Notices
  #error Pass the program's third-party notices: /DNotices=path\to\ThirdPartyNotices.txt (scripts/release/notices.sh)
#endif
#ifndef Arch
  #define Arch "x64"
#endif

[Setup]
; Ore's id among installed programs. Never change it: a new one installs a second Ore.
AppId={{ACF9B1AC-526F-456D-927F-9DE3E259AC88}
AppName=Ore
AppVersion={#Version}
AppVerName=Ore {#Version}
AppPublisher=Khon Labs
AppCopyright=Copyright (C) Khon Labs
VersionInfoVersion={#Version}
VersionInfoProductName=Ore
; For the person alone: {autopf} is then %LOCALAPPDATA%\Programs. The updater looks for ore.exe
; in a folder named Ore, so the folder isn't asked.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Ore
DisableDirPage=yes
DisableProgramGroupPage=yes
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
MinVersion=10.0.17763
SetupIconFile=Ore.ico
UninstallDisplayIcon={app}\ore.exe
UninstallDisplayName=Ore
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; An Ore that is open closes for the install, and isn't opened again: the last page offers it.
CloseApplications=yes
RestartApplications=no
OutputBaseFilename=Ore-{#Version}-windows-{#Arch}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "ore.exe"; Flags: ignoreversion
Source: "{#Notices}"; DestDir: "{app}"; DestName: "ThirdPartyNotices.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Ore"; Filename: "{app}\ore.exe"
Name: "{autodesktop}\Ore"; Filename: "{app}\ore.exe"; Tasks: desktopicon

[Registry]
; Ore as a mail app Windows offers in Settings › Apps › Default apps: email links (mailto:) open
; ore.exe with the link, which Rune hands to App::open_url (or to the Ore already open).
Root: HKCU; Subkey: "Software\Classes\Ore.mailto"; ValueType: string; ValueName: ""; ValueData: "Email Link"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Ore.mailto"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Ore.mailto\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\ore.exe,0"
Root: HKCU; Subkey: "Software\Classes\Ore.mailto\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\ore.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Khon Labs\Ore\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Ore"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Khon Labs\Ore\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Mail and calendar, kept on this PC"
Root: HKCU; Subkey: "Software\Khon Labs\Ore\Capabilities\URLAssociations"; ValueType: string; ValueName: "mailto"; ValueData: "Ore.mailto"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Ore"; ValueData: "Software\Khon Labs\Ore\Capabilities"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\ore.exe"; Description: "{cm:LaunchProgram,Ore}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update left beside ore.exe, which Ore clears on its next launch.
Type: files; Name: "{app}\.ore.exe.*"
