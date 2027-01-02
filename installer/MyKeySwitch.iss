; MyKeySwitch per-user installer. Build with tools\build-installer.ps1.
; AppId must match UNINSTALL_KEY in src\update.rs.

#ifndef MyAppVersion
  #define MyAppVersion "0.5.0"
#endif

[Setup]
AppId={{76D5D4F0-5DE7-4D31-AB66-25D41BF1BFFC}
AppName=MyKeySwitch
AppVerName=MyKeySwitch {#MyAppVersion}
AppVersion={#MyAppVersion}
AppPublisher=MyKeySwitch
DefaultDirName={localappdata}\Programs\MyKeySwitch
DefaultGroupName=MyKeySwitch
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=MyKeySwitch-Setup
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\MyKeySwitch.exe
UninstallDisplayName=MyKeySwitch
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
UsePreviousAppDir=yes
CloseApplications=yes
RestartApplications=no
VersionInfoCompany=MyKeySwitch
VersionInfoDescription=MyKeySwitch setup
VersionInfoProductName=MyKeySwitch
VersionInfoProductVersion={#MyAppVersion}

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать значок на рабочем столе"; GroupDescription: "Дополнительно:"; Flags: unchecked
Name: "autostart"; Description: "Запускать MyKeySwitch при входе в Windows"; GroupDescription: "Дополнительно:"; Flags: unchecked

[Files]
Source: "..\target\release\mykeyswitch.exe"; DestDir: "{app}"; DestName: "MyKeySwitch.exe"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\USER_GUIDE.pdf"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\dict\FrequencyWords-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\dict\NOTICE.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\flags\LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MyKeySwitch"; Filename: "{app}\MyKeySwitch.exe"
Name: "{autoprograms}\Удалить MyKeySwitch"; Filename: "{uninstallexe}"
Name: "{autodesktop}\MyKeySwitch"; Filename: "{app}\MyKeySwitch.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "MyKeySwitch"; ValueData: """{app}\MyKeySwitch.exe"" --autostart"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\MyKeySwitch.exe"; Description: "Запустить MyKeySwitch"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\MyKeySwitch\updates"
