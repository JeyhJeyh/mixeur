#ifndef Version
  #define Version "0.2.0"
#endif

[Setup]
AppId={{7C1E5B0A-3F42-4E0B-9C57-6B1D2A8E94F3}
AppName=Mixeur
AppVersion={#Version}
AppPublisher=JeyhJeyh
AppPublisherURL=https://github.com/JeyhJeyh/mixeur
AppSupportURL=https://github.com/JeyhJeyh/mixeur/issues
DefaultDirName={localappdata}\Programs\Mixeur
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\assets\icone.ico
UninstallDisplayIcon={app}\Mixeur.exe
UninstallDisplayName=Mixeur
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=no
OutputDir=..\sortie
OutputBaseFilename=Mixeur-Installation

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "bureau"; Description: "{cm:CreateDesktopIcon}"
Name: "demarrage"; Description: "{cm:AutoStartProgram,Mixeur}"; Flags: unchecked

[Files]
Source: "..\target\release\mixeur.exe"; DestDir: "{app}"; DestName: "Mixeur.exe"; Flags: ignoreversion
Source: "..\LICENCES-TIERCES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Mixeur"; Filename: "{app}\Mixeur.exe"
Name: "{autodesktop}\Mixeur"; Filename: "{app}\Mixeur.exe"; Tasks: bureau

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Mixeur"; ValueData: """{app}\Mixeur.exe"" --reduit"; Tasks: demarrage
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Mixeur"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\Mixeur.exe"; Description: "{cm:LaunchProgram,Mixeur}"; Flags: nowait postinstall skipifsilent

[Code]
procedure ArreterMixeur;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM Mixeur.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  if Code = 0 then
    Sleep(1000);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  ArreterMixeur;
  Result := '';
end;

function InitializeUninstall: Boolean;
begin
  ArreterMixeur;
  Result := True;
end;
