#ifndef AppVersion
  #define AppVersion "0.6.0"
#endif

[Setup]
AppId={{9A03262C-D951-466A-9980-08A18BDA645A}
AppName=Unfold
AppVersion={#AppVersion}
AppPublisher=Unfold
VersionInfoDescription=Unfold Archive Utility Setup
VersionInfoProductName=Unfold
VersionInfoVersion={#AppVersion}.0
SetupIconFile=..\assets\unfold.ico
DefaultDirName={localappdata}\Programs\Unfold
DefaultGroupName=Unfold
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableProgramGroupPage=yes
UsePreviousGroup=no
UninstallDisplayIcon={app}\unfold.exe
OutputDir=..\dist
OutputBaseFilename=Unfold-Setup-{#AppVersion}-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no
SetupLogging=yes
InfoAfterFile=..\THIRD-PARTY-NOTICES.txt

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\target\release\unfold.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\unfold_shell.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace
Source: "..\target\package\shell-identity\*"; DestDir: "{app}\shell-identity"; Flags: ignoreversion recursesubdirs
Source: "..\scripts\modern-menu.ps1"; DestDir: "{app}\scripts"; Flags: ignoreversion
Source: "..\target\package\engine\*"; DestDir: "{app}\engine"; Flags: ignoreversion recursesubdirs
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\licenses\Apache-2.0.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{group}\Unfold"; Filename: "{app}\unfold.exe"; Parameters: "--settings"
Name: "{group}\Uninstall Unfold"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Unfold"; Filename: "{app}\unfold.exe"; Parameters: "--settings"; Tasks: desktopicon

[Run]
Filename: "{app}\unfold.exe"; Parameters: "--settings"; Description: "Open Unfold settings"; Flags: nowait postinstall skipifsilent

[Code]
var
  LegacyWasOurs: Boolean;

procedure ReleaseModernExtension();
var
  ResultCode: Integer;
  Script: String;
begin
  Script := ExpandConstant('{app}\scripts\modern-menu.ps1');
  if FileExists(Script) then
    if not Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
      '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + Script + '" -Action Disable -InstallationDirectory "' + ExpandConstant('{app}') + '"',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
      RaiseException('Could not release the existing Unfold shell extension. Close its Explorer menu and retry.');
end;

procedure RemoveLegacyRegistration();
var
  ResultCode: Integer;
  LegacyCommand: String;
begin
  LegacyWasOurs := FileExists(ExpandConstant('{app}\zip.exe')) and
    RegQueryStringValue(HKCU, 'Software\Classes\Zip.Extract\shell\open\command', '', LegacyCommand) and
    (CompareText(LegacyCommand, '"' + ExpandConstant('{app}\zip.exe') + '" "%1"') = 0);
  if LegacyWasOurs then
    if not Exec(ExpandConstant('{app}\zip.exe'), '--unregister', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
      RaiseException('Could not migrate the previous ZIP installation. Close the old app and retry.');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
begin
  if CurStep = ssInstall then
  begin
    ReleaseModernExtension();
    RemoveLegacyRegistration();
  end;
  if CurStep = ssPostInstall then
  begin
    if not Exec(ExpandConstant('{app}\unfold.exe'), '--register', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
      RaiseException('Could not register Unfold. Open Unfold settings and save to retry.');
    if LegacyWasOurs then
    begin
      DeleteFile(ExpandConstant('{app}\zip.exe'));
      DeleteFile(ExpandConstant('{userprograms}\Zip\Zip.lnk'));
      DeleteFile(ExpandConstant('{userprograms}\Zip\Uninstall Zip.lnk'));
      RemoveDir(ExpandConstant('{userprograms}\Zip'));
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  if CurUninstallStep = usUninstall then
    if FileExists(ExpandConstant('{app}\unfold.exe')) then
      if not Exec(ExpandConstant('{app}\unfold.exe'), '--unregister', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
        RaiseException('Could not remove Unfold Explorer registrations. Uninstallation stopped so you can retry.');
end;
