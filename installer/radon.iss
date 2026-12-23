; Builds RadonSetup.exe. Run "cargo build --release" first, then:
;   ISCC /DExe=..\target\release\radon.exe installer\radon.iss
#ifndef Exe
  #define Exe "..\target\release\radon.exe"
#endif
#define Version GetVersionNumbersString(Exe)
#define Short Copy(Version, 1, RPos(".", Version) - 1)

[Setup]
AppId={{6F0B0C4E-6B52-4E0C-9C0B-52AD0B1D7A11}
AppName=Radon
AppVersion={#Short}
AppVerName=Radon {#Short}
AppPublisher=hxypa
AppPublisherURL=https://github.com/hxypa/radon
AppSupportURL=https://github.com/hxypa/radon/issues
AppUpdatesURL=https://github.com/hxypa/radon/releases
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Radon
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
OutputBaseFilename=RadonSetup
SetupIconFile=..\assets\radon.ico
UninstallDisplayIcon={app}\radon.exe
UninstallDisplayName=Radon
WizardStyle=modern dark
Compression=lzma2/ultra64
SolidCompression=yes

[Tasks]
Name: startup; Description: "Start Radon with Windows"
Name: desktop; Description: "Desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "radon.exe"; Flags: ignoreversion
Source: "..\assets\fonts\*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Radon"; Filename: "{app}\radon.exe"; Comment: "Widgets, taskbar and Start menu"
Name: "{userdesktop}\Radon"; Filename: "{app}\radon.exe"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Radon"; ValueData: """{app}\radon.exe"""; Tasks: startup
; Radon's own switch writes the same value, so it always goes when Radon does.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Radon"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\radon.exe"; Description: "Start Radon"; Flags: nowait postinstall skipifsilent
Filename: "{app}\radon.exe"; Flags: nowait skipifnotsilent; Check: WasRunning

[UninstallRun]
; Gives the Windows taskbar back even if Radon had been stopped by force.
Filename: "{app}\radon.exe"; Parameters: "--restore"; RunOnceId: "Restore"

[Code]
var
  Running: Boolean;

function WasRunning: Boolean;
begin
  Result := Running;
end;

{ Asks a running Radon to close and waits until it has. }
function CloseRadon(const Exe: String): Boolean;
var
  Code, Tries: Integer;
begin
  Tries := 0;
  if CheckForMutexes('RadonSingleInstance') then
  begin
    Running := True;
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    while CheckForMutexes('RadonSingleInstance') and (Tries < 50) do
    begin
      Sleep(200);
      Tries := Tries + 1;
    end;
    { Its helper process lets go of the file a moment later. }
    Sleep(1000);
  end;
  Result := not CheckForMutexes('RadonSingleInstance');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  ExtractTemporaryFile('radon.exe');
  if CloseRadon(ExpandConstant('{tmp}\radon.exe')) then
    Result := ''
  else
    Result := 'Radon is still running. Right-click its icon near the clock, choose Quit, and try again.';
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseRadon(ExpandConstant('{app}\radon.exe'));
  if not Result then
    SuppressibleMsgBox('Radon is still running. Right-click its icon near the clock, choose Quit, and try again.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Dir: String;
begin
  Dir := GetEnv('USERPROFILE') + '\.radon';
  if (Step = usPostUninstall) and DirExists(Dir) then
    if SuppressibleMsgBox('Also delete your Radon settings, presets and added fonts?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Dir, True, True, True);
end;
