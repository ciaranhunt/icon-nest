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

[Run]
Filename: "{app}\icon-nest.exe"; Description: "Start Icon Nest"; Flags: postinstall nowait skipifsilent

[Code]
function OpenForWrite(Name: String; Access, Share, Security, Creation, Flags, Template: LongWord): THandle;
  external 'CreateFileW@kernel32.dll stdcall';
function CloseFileHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';
function FindIpcWindow(ClassName, Title: String): HWND;
  external 'FindWindowW@user32.dll stdcall';
function RegisterIpcMessage(Name: String): LongWord;
  external 'RegisterWindowMessageW@user32.dll stdcall';

function BusyFile(Name: String): Boolean;
var
  Handle: THandle;
begin
  Result := False;
  if not FileExists(Name) then Exit;
  { OPEN_EXISTING, GENERIC_WRITE, no sharing. Never truncate either binary. }
  Handle := OpenForWrite(Name, $40000000, 0, 0, 3, 0, 0);
  Result := Handle = THandle(-1);
  if not Result then CloseFileHandle(Handle);
end;

function MainRunning(): Boolean;
var
  User: String;
  I: Integer;
begin
  User := GetEnv('USERNAME');
  for I := 1 to Length(User) do
    if Pos(User[I], 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.') = 0 then
      User[I] := '_';
  Result := CheckForMutexes('Local\IconNest-' + User) or
    (FindIpcWindow('IconNest.Ipc', 'IconNestIpc') <> 0);
end;

function Busy(): Boolean;
begin
  Result := MainRunning() or BusyFile(ExpandConstant('{app}\icon-nest.exe')) or
    BusyFile(ExpandConstant('{app}\icon-nest-guard.exe'));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Wnd: HWND;
  Msg: LongWord;
  I: Integer;
begin
  Result := '';
  if not Busy() then Exit;
  Result := 'Icon Nest or its guard is still running. Exit Icon Nest from the tray and retry.';
  if WizardSilent() then begin
    if ExpandConstant('{param:EXITICONNEST|0}') <> '1' then Exit;
  end else if MsgBox('Icon Nest or its guard is running. Close Icon Nest now to save your layout, restore the desktop and continue installation?' + #13#10 +
      'Choose No to leave it running. You can start Icon Nest again on the final page.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2) <> IDYES then Exit;

  { Same graceful IPC as --restore, without its timeout recovery fallback. }
  for I := 1 to 150 do begin
    Wnd := FindIpcWindow('IconNest.Ipc', 'IconNestIpc');
    if Wnd <> 0 then begin
      Msg := RegisterIpcMessage('IconNest.RestoreDesktop');
      if Msg <> 0 then PostMessage(Wnd, Msg, 0, 0);
      Break;
    end;
    if not MainRunning() then Break;
    Sleep(100);
  end;
  for I := 1 to 150 do begin
    if not Busy() then begin
      Result := '';
      Exit;
    end;
    Sleep(100);
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := not Busy();
  if not Result then
    SuppressibleMsgBox('Exit Icon Nest from the tray and wait for its guard before uninstalling.', mbError, MB_OK, IDOK);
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
