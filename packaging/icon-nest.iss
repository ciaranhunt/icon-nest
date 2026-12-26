; Compile with ISCC /DAppVersion=<Cargo version> after staging the portable files.
[Setup]
AppId=IconNest
AppName=Icon Nest
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Icon Nest
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\icon-nest.exe
OutputDir=..\package
OutputBaseFilename=icon-nest-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
CloseApplications=no
RestartApplications=no

[Files]
Source: "..\package\icon-nest.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\package\icon-nest-guard.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Icon Nest"; Filename: "{app}\icon-nest.exe"

[Code]
// Match the per-user mutex in single_instance.rs. Never force-stop takeover.
function AppClosed(): Boolean;
var
  User: String;
  I: Integer;
begin
  User := GetEnv('USERNAME');
  for I := 1 to Length(User) do
    if Pos(User[I], 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.') = 0 then
      User[I] := '_';
  Result := not CheckForMutexes('Local\IconNest-' + User);
  if not Result then
    SuppressibleMsgBox('Exit Icon Nest from the system tray first.', mbError, MB_OK, IDOK);
end;

function InitializeSetup(): Boolean;
begin
  Result := AppClosed();
end;

function InitializeUninstall(): Boolean;
begin
  Result := AppClosed();
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Key, Command: String;
begin
  if Step = usUninstall then begin
    Key := 'Software\Microsoft\Windows\CurrentVersion\Run';
    if RegQueryStringValue(HKCU, Key, 'IconNest', Command) and
       (CompareText(Command, ExpandConstant('"{app}\icon-nest.exe" --autostart')) = 0) then
      RegDeleteValue(HKCU, Key, 'IconNest');
  end;
end;
