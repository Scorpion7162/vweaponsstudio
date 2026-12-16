#ifndef Payload
#define Payload "..\target\release\vweapons-studio.exe"
#endif
[Setup]
#ifdef Smoke
#define Classes "Software\" + Smoke
#define Menu "{app}\test-menu"
#define Desktop "{app}\test-desktop"
AppId={#Smoke}
#else
#define Classes "Software\Classes"
#define Menu "{group}"
#define Desktop "{autodesktop}"
AppId=VWeaponsStudio
#endif
AppName=vWeapons Studio
AppVersion={#Version}
AppPublisher=Scorpion7162
AppPublisherURL=https://github.com/Scorpion7162/vweaponsstudio
DefaultDirName={localappdata}\Programs\vWeapons Studio
DefaultGroupName=vWeapons Studio
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
WizardStyle=modern
DisableProgramGroupPage=yes
DisableWelcomePage=no
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\vweapons-studio.exe
ChangesAssociations=yes
OutputDir=..\dist
OutputBaseFilename=vweapons-studio-v{#Version}-windows-x64-setup
Compression=lzma2
SolidCompression=yes

[Tasks]
Name: desktop; Description: "Create a desktop shortcut"; Flags: unchecked
Name: associate; Description: "Open .vws projects with vWeapons Studio"

[Files]
Source: "{#Payload}"; DestName: "vweapons-studio.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{#Menu}\vWeapons Studio"; Filename: "{app}\vweapons-studio.exe"
Name: "{#Desktop}\vWeapons Studio"; Filename: "{app}\vweapons-studio.exe"; Tasks: desktop

[Registry]
#ifdef Smoke
Root: HKCU; Subkey: "{#Classes}"; Flags: uninsdeletekey
#endif
Root: HKCU; Subkey: "{#Classes}\.vws\OpenWithProgids"; ValueType: string; ValueName: "VWeaponsStudio.Project"; ValueData: ""; Tasks: associate; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#Classes}\VWeaponsStudio.Project"; ValueType: string; ValueData: "vWeapons Studio project"; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Classes}\VWeaponsStudio.Project\DefaultIcon"; ValueType: string; ValueData: """{app}\vweapons-studio.exe"",0"; Tasks: associate
Root: HKCU; Subkey: "{#Classes}\VWeaponsStudio.Project\shell\open\command"; ValueType: string; ValueData: """{app}\vweapons-studio.exe"" ""%1"""; Tasks: associate
Root: HKCU; Subkey: "{#Classes}\SystemFileAssociations\.vws\shell\VWeaponsStudio"; ValueType: string; ValueData: "Open with vWeapons Studio"; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Classes}\SystemFileAssociations\.vws\shell\VWeaponsStudio\command"; ValueType: string; ValueData: """{app}\vweapons-studio.exe"" ""%1"""; Tasks: associate

[Run]
Filename: "{app}\vweapons-studio.exe"; Description: "Launch vWeapons Studio"; Flags: postinstall nowait skipifsilent
