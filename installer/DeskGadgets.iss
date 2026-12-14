; DeskGadgets installer (Inno Setup 6). Built by build.ps1:
;   ISCC.exe /DAppVersion=0.3.0 installer\DeskGadgets.iss
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{A3EA02B2-6D4A-4BA5-A907-2058958FAE9C}}
AppName=DeskGadgets
AppVersion={#AppVersion}
AppVerName=DeskGadgets {#AppVersion}
AppPublisher=DeskGadgets contributors
AppPublisherURL=https://github.com/deimisq/deskgadgets
AppSupportURL=https://github.com/deimisq/deskgadgets/issues
; asks "only for me" (no admin, %LOCALAPPDATA%\Programs) or "for all users" (admin, Program Files)
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
DefaultDirName={autopf}\DeskGadgets
DefaultGroupName=DeskGadgets
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; a running app is closed by [Code] below (it is a tray app: nothing to save)
CloseApplications=no
SetupIconFile=..\host\assets\icon.ico
UninstallDisplayIcon={app}\DeskGadgets.exe
UninstallDisplayName=DeskGadgets
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=DeskGadgets-Setup-{#AppVersion}
; autostart lives in HKCU on purpose: it is the app's own per-user setting
UsedUserAreasWarning=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.Startup=Iniciar DeskGadgets con Windows
en.Startup=Start DeskGadgets with Windows

[Tasks]
Name: "startup"; Description: "{cm:Startup}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\DeskGadgets.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
; AppUserModelID: Windows only shows a desktop app's notifications when a Start menu shortcut carries its id (toast.rs)
Name: "{autoprograms}\DeskGadgets"; Filename: "{app}\DeskGadgets.exe"; AppUserModelID: "DeskGadgets.App"
Name: "{autodesktop}\DeskGadgets"; Filename: "{app}\DeskGadgets.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "DeskGadgets"; ValueData: """{app}\DeskGadgets.exe"""; Tasks: startup; Flags: uninsdeletevalue

[Run]
Filename: "{app}\DeskGadgets.exe"; Description: "{cm:LaunchProgram,DeskGadgets}"; Flags: nowait postinstall skipifsilent
; updates started from the app run silent with /UPDATE=1: reopen the app afterwards
Filename: "{app}\DeskGadgets.exe"; Flags: nowait runasoriginaluser; Check: IsAppUpdate

[Code]
const
  AppMutexName = 'DeskGadgets.SingleInstance';

// Asks the running app to quit (its main window quits on WM_CLOSE) and waits up to 5 s.
function CloseRunningApp(): Boolean;
var
  Wnd: HWND;
  I, Code: Integer;
begin
  Result := True;
  if not CheckForMutexes(AppMutexName) then exit;
  Wnd := FindWindowByClassName('DeskGadgetsMain');
  if Wnd <> 0 then
    PostMessage(Wnd, 16 { WM_CLOSE }, 0, 0);
  for I := 1 to 50 do
  begin
    if not CheckForMutexes(AppMutexName) then exit;
    Sleep(100);
  end;
  // versions before 0.4 ignore WM_CLOSE: end the process (settings are saved as they change)
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM DeskGadgets.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for I := 1 to 30 do
  begin
    if not CheckForMutexes(AppMutexName) then exit;
    Sleep(100);
  end;
  Result := False;
end;

function IsAppUpdate(): Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if CloseRunningApp() then
    Result := ''
  else
    Result := 'Cierra DeskGadgets (icono de la bandeja > Salir) y vuelve a intentarlo.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := CloseRunningApp();
  if not Result then
    SuppressibleMsgBox('Cierra DeskGadgets (icono de la bandeja > Salir) y vuelve a intentarlo.', mbError, MB_OK, IDOK);
end;

// The app can turn autostart on by itself: remove it on uninstall even if the task was not chosen.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'DeskGadgets');
    // notification identity the app registers for itself (toast.rs)
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\AppUserModelId\DeskGadgets.App');
  end;
end;
