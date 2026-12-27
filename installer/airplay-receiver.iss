#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef OutputName
  #define OutputName "airplay-receiver-setup"
#endif

#define AppExe "airplay-receiver.exe"
#define AppName "AirPlay Receiver"
#define AppPublisher "jotaroxyz"

[Setup]
; Stable AppId: never change it, or upgrades and uninstall entries stop matching.
AppId={{7C1D0F2A-9E0B-4E5A-8B1E-2F6A9C3D4B11}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL=https://github.com/jotaroxyz/airplay-receiver
AppSupportURL=https://github.com/jotaroxyz/airplay-receiver/issues
AppUpdatesURL=https://github.com/jotaroxyz/airplay-receiver/releases
DefaultDirName={localappdata}\jotaroxyz\airplay-receiver
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename={#OutputName}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=yes
RestartApplications=no
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "startmenuicon"; Description: "Create a &Start menu shortcut"; GroupDescription: "Shortcuts:"
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Dirs]
; Keep the publisher directory after uninstall; only the app folder goes away.
Name: "{localappdata}\jotaroxyz"; Flags: uninsneveruninstall

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: startmenuicon
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Runtime state, logs and the app folder itself all go on uninstall.
Type: filesandordirs; Name: "{app}"

[Code]
const
  TrayWindowClass = 'AirPlayReceiverTray';
  WmClose = $0010;

function FindWindowW(lpClassName, lpWindowName: String): HWND;
  external 'FindWindowW@user32.dll stdcall';
function PostMessageW(hWnd: HWND; Msg: UINT; wParam, lParam: Longint): BOOL;
  external 'PostMessageW@user32.dll stdcall';

// Asks a running receiver to quit through its tray window, falling back to taskkill.
procedure CloseRunningReceiver;
var
  Window: HWND;
  Attempt: Integer;
  ErrorCode: Integer;
begin
  Window := FindWindowW(TrayWindowClass, '');
  if Window = 0 then
    Exit;
  PostMessageW(Window, WmClose, 0, 0);
  for Attempt := 1 to 30 do begin
    Sleep(100);
    if FindWindowW(TrayWindowClass, '') = 0 then
      Exit;
  end;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE,
    ewWaitUntilTerminated, ErrorCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseRunningReceiver;
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    CloseRunningReceiver;
end;
