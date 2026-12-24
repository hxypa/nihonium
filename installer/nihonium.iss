; Builds NihoniumSetup.exe. Run "cargo build --release" first, then:
;   ISCC /DExe=..\target\release\nihonium.exe installer\nihonium.iss
#ifndef Exe
  #define Exe "..\target\release\nihonium.exe"
#endif
#define Version GetVersionNumbersString(Exe)
#define Short Copy(Version, 1, RPos(".", Version) - 1)

[Setup]
AppId={{6F0B0C4E-6B52-4E0C-9C0B-52AD0B1D7A11}
AppName=Nihonium
AppVersion={#Short}
AppVerName=Nihonium {#Short}
AppPublisher=hxypa
AppPublisherURL=https://github.com/hxypa/nihonium
AppSupportURL=https://github.com/hxypa/nihonium/issues
AppUpdatesURL=https://github.com/hxypa/nihonium/releases
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Nihonium
; Version 1.0 was called Radon and lives in a folder of that name.
UsePreviousAppDir=no
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
DisableWelcomePage=yes
; For this user only, so Windows never asks for an administrator.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
CloseApplications=no
OutputDir=out
OutputBaseFilename=NihoniumSetup
SetupIconFile=..\assets\nihonium.ico
UninstallDisplayIcon={app}\nihonium.exe
UninstallDisplayName=Nihonium
WizardStyle=modern dark
Compression=lzma2/ultra64
SolidCompression=yes

[Tasks]
Name: startup; Description: "Start Nihonium With Windows"
Name: desktop; Description: "Desktop Shortcut"; Flags: unchecked

[InstallDelete]
Type: files; Name: "{localappdata}\Programs\Radon\radon.exe"
Type: files; Name: "{localappdata}\Programs\Radon\unins000.*"
Type: files; Name: "{localappdata}\Programs\Radon\licenses\*.txt"
Type: dirifempty; Name: "{localappdata}\Programs\Radon\licenses"
Type: dirifempty; Name: "{localappdata}\Programs\Radon"
Type: files; Name: "{userprograms}\Radon.lnk"
Type: files; Name: "{userdesktop}\Radon.lnk"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "nihonium.exe"; Flags: ignoreversion
Source: "..\assets\fonts\*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Nihonium"; Filename: "{app}\nihonium.exe"; Comment: "Widgets, Taskbar And Start Menu"
Name: "{userdesktop}\Nihonium"; Filename: "{app}\nihonium.exe"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Nihonium"; ValueData: """{app}\nihonium.exe"""; Tasks: startup
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Radon"; Flags: deletevalue dontcreatekey
; Nihonium's own switch writes the same value, so it always goes when Nihonium does.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Nihonium"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\nihonium.exe"; Description: "Start Nihonium"; Flags: nowait postinstall skipifsilent
Filename: "{app}\nihonium.exe"; Flags: nowait skipifnotsilent; Check: WasRunning

[UninstallRun]
; Gives the Windows taskbar back even if Nihonium had been stopped by force.
Filename: "{app}\nihonium.exe"; Parameters: "--restore"; RunOnceId: "Restore"

[Code]
var
  Running: Boolean;

function WasRunning: Boolean;
begin
  Result := Running;
end;

{ Asks a running Nihonium to close and waits until it has. }
function CloseNihonium(const Exe: String): Boolean;
var
  Code, Tries: Integer;
begin
  Tries := 0;
  if CheckForMutexes('NihoniumSingleInstance') then
  begin
    Running := True;
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    while CheckForMutexes('NihoniumSingleInstance') and (Tries < 50) do
    begin
      Sleep(200);
      Tries := Tries + 1;
    end;
    { Its helper process lets go of the file a moment later. }
    Sleep(1000);
  end;
  Result := not CheckForMutexes('NihoniumSingleInstance');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Old: String;
  Code, Tries: Integer;
begin
  { The same app under its old name. }
  Old := ExpandConstant('{localappdata}\Programs\Radon\radon.exe');
  Tries := 0;
  if CheckForMutexes('RadonSingleInstance') and FileExists(Old) then
  begin
    Running := True;
    Exec(Old, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    while CheckForMutexes('RadonSingleInstance') and (Tries < 50) do
    begin
      Sleep(200);
      Tries := Tries + 1;
    end;
    Sleep(1000);
  end;
  if CheckForMutexes('RadonSingleInstance') then
  begin
    Result := 'Radon, the old name of this app, is still running. Right-click its icon near the clock, choose Quit, and try again.';
    Exit;
  end;
  ExtractTemporaryFile('nihonium.exe');
  if CloseNihonium(ExpandConstant('{tmp}\nihonium.exe')) then
    Result := ''
  else
    Result := 'Nihonium is still running. Right-click its icon near the clock, choose Quit, and try again.';
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseNihonium(ExpandConstant('{app}\nihonium.exe'));
  if not Result then
    SuppressibleMsgBox('Nihonium is still running. Right-click its icon near the clock, choose Quit, and try again.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Dir: String;
begin
  Dir := GetEnv('USERPROFILE') + '\.nihonium';
  if (Step = usPostUninstall) and DirExists(Dir) then
    if SuppressibleMsgBox('Also delete your Nihonium settings, presets and added fonts?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Dir, True, True, True);
end;
