; LiteLaunch x64 installer (Inno Setup 6).
; Build: installer\build.ps1  (or: cargo build --release, then ISCC installer\litelaunch.iss)
; Per-user install into %LOCALAPPDATA%\Programs\LiteLaunch, no admin rights needed.

#define AppName "LiteLaunch"
#define AppExe "litelaunch.exe"
#define SrcExe "..\target\release\litelaunch.exe"
; Plugin DLLs from scripts\build-plugins.ps1.
#define Plugins "..\target\plugins\out"
#ifndef AppVersion
  #define AppVersion GetVersionNumbersString(SrcExe)
#endif

[Setup]
AppId={{6F3C2A1E-9B7D-4E58-A2C4-1D8E5F0B7A93}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Slava Gusak
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\installer
OutputBaseFilename=LiteLaunch-{#AppVersion}-x64-setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=no
MinVersion=10.0

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ru.Autostart=Запускать при входе в Windows
en.Autostart=Start with Windows
ru.DeleteData=Удалить также настройки, плагины и их данные (%APPDATA%\LiteLaunch)?%n%nЕсли оставить, при повторной установке LiteLaunch всё вернётся как было.
en.DeleteData=Also delete settings, plugins and their data (%APPDATA%\LiteLaunch)?%n%nIf you keep them, reinstalling LiteLaunch brings everything back.
ru.TypeDefault=Обычная установка
en.TypeDefault=Default installation
ru.TypeCustom=Выборочная установка
en.TypeCustom=Custom installation
ru.Main=LiteLaunch: программы, калькулятор, процессы, Steam, буфер обмена
en.Main=LiteLaunch: apps, calculator, processes, Steam, clipboard
ru.Plugins=Плагины
en.Plugins=Plugins
ru.PluginVd=vd — скачивание видео (yt-dlp, нужен Python)
en.PluginVd=vd — video downloader (yt-dlp, needs Python)
ru.PluginYad=yad — скачивание с Яндекс Музыки (нужны Python и токен)
en.PluginYad=yad — Yandex Music downloader (needs Python and a token)
ru.PluginZapret=z — запуск zapret-discord-youtube (права администратора)
en.PluginZapret=z — zapret-discord-youtube launcher (needs admin rights)

[Types]
Name: "default"; Description: "{cm:TypeDefault}"
Name: "custom"; Description: "{cm:TypeCustom}"; Flags: iscustom

[Components]
Name: "main"; Description: "{cm:Main}"; Types: default custom; Flags: fixed
Name: "plugins"; Description: "{cm:Plugins}"; Types: default custom
Name: "plugins\vd"; Description: "{cm:PluginVd}"; Types: default custom
Name: "plugins\yad"; Description: "{cm:PluginYad}"
Name: "plugins\zapret"; Description: "{cm:PluginZapret}"

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SrcExe}"; DestDir: "{app}"; Flags: ignoreversion; Components: main
Source: "..\target\release\optional\steam.dll"; DestDir: "{app}\optional"; Flags: ignoreversion; Components: main
Source: "..\target\release\optional\steam.png"; DestDir: "{app}\optional"; Flags: ignoreversion; Components: main
Source: "..\target\release\optional\steam.json"; DestDir: "{app}\optional"; Flags: ignoreversion; Components: main
; Plugins live where the launcher looks for them; their data (tokens, libraries) goes next to them,
; in %APPDATA%\LiteLaunch\<id>. Uninstalling keeps them all (with the ones installed from the plugin manager),
; unless the user answers yes to deleting the data, which removes the whole %APPDATA%\LiteLaunch.
Source: "{#Plugins}\vd\vd.dll"; DestDir: "{userappdata}\{#AppName}\plugins\vd"; Flags: ignoreversion uninsneveruninstall; Components: plugins\vd
Source: "{#Plugins}\yad\yad.dll"; DestDir: "{userappdata}\{#AppName}\plugins\yad"; Flags: ignoreversion uninsneveruninstall; Components: plugins\yad
Source: "{#Plugins}\zapret\zapret.dll"; DestDir: "{userappdata}\{#AppName}\plugins\zapret"; Flags: ignoreversion uninsneveruninstall; Components: plugins\zapret

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Same value the tray menu's "Автозапуск" toggles.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"""; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; The launcher's own updates run setup with /SILENT /restart=1: start it again afterwards.
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: RestartAfterUpdate

[UninstallDelete]
Type: filesandordirs; Name: "{app}"

[Code]
function RestartAfterUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:restart|0}') = '1');
end;

// Close a running instance (litelaunch --exit) and the plugin manager window (the same exe,
// litelaunch --plugins) so the exe can be replaced or removed.
procedure ExitRunning(const Exe: String);
var
  Code, I: Integer;
  Manager: HWND;
begin
  if not FileExists(Exe) then Exit;
  Manager := FindWindowByClassName('LiteLaunchPlugins');
  if Manager <> 0 then PostMessage(Manager, $0010 {WM_CLOSE}, 0, 0);
  // Only when it runs: before 0.1.2, `--exit` with no launcher running started one (and the wait
  // here never ended).
  if FindWindowByClassName('LiteLaunchWindow') <> 0 then
    Exec(Exe, '--exit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  // The running instance needs a moment to quit and release the file.
  for I := 1 to 20 do begin
    if RenameFile(Exe, Exe + '.old') then begin
      RenameFile(Exe + '.old', Exe);
      Break;
    end;
    Sleep(150);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  ExitRunning(ExpandConstant('{app}\{#AppExe}'));
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  // Unticked autostart on reinstall: drop a value left by an earlier install or the tray menu.
  if (CurStep = ssPostInstall) and not WizardIsTaskSelected('autostart') then
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', '{#AppName}');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data, Plugins, Kept: String;
begin
  Data := ExpandConstant('{userappdata}\{#AppName}');
  Plugins := Data + '\plugins';
  Kept := Data + '\plugins.keep';
  if CurUninstallStep = usUninstall then begin
    ExitRunning(ExpandConstant('{app}\{#AppExe}'));
    // The tray menu may have set autostart without the installer knowing.
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', '{#AppName}');
    // Plugins stay with the data. Installers before 0.1.2 logged their DLLs for removal, and the
    // uninstall log keeps those entries: move the folder out of their way until the answer.
    RenameFile(Plugins, Kept);
  end;
  if CurUninstallStep = usPostUninstall then begin
    if (not UninstallSilent) and (MsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      DelTree(Data, True, True, True)
    else if DirExists(Kept) then begin
      DelTree(Plugins, True, True, True);
      RenameFile(Kept, Plugins);
    end;
  end;
end;
