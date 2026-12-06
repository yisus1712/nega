; Instalador de Nega (Inno Setup 6)
#define MyAppName "Nega"
; la versiÃ³n la pasa build-setup.ps1 leyÃ©ndola de nega/__init__.py
#ifndef MyAppVersion
  #define MyAppVersion "1.2.0"
#endif
#define MyAppPublisher "Nega"
#define MyAppExeName "Nega.exe"
; raÃ­z del proyecto: la carpeta padre de este script (funciona en cualquier equipo)
#define SourceRoot AddBackslash(SourcePath) + ".."

[Setup]
AppId={{8F4B2C1A-9E3D-4A7B-B6C5-1D2E3F4A5B6C}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=D:\APP\dist\perf
OutputBaseFilename=Nega-Setup-perf
SetupIconFile={#SourceRoot}\nega.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=no

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear acceso directo en el Escritorio"; GroupDescription: "Accesos:"
Name: "autostart"; Description: "Ejecutar Nega al iniciar sesiÃ³n en Windows"; GroupDescription: "Inicio:"; Flags: unchecked
Name: "sendto"; Description: "AÃ±adir ""Enviar a -> Nega (mÃ³vil)"" en el Explorador"; GroupDescription: "IntegraciÃ³n:"

[Files]
Source: "{#SourceRoot}\Nega.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\nega.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\LEEME.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\requirements.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\nega\*"; DestDir: "{app}\nega"; Excludes: "__pycache__\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\web\*"; DestDir: "{app}\web"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\scripts\*"; DestDir: "{app}\scripts"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\isla\*"; DestDir: "{app}\isla"; Excludes: "node_modules\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\isla\node_modules\*"; DestDir: "{app}\isla\node_modules"; Flags: recursesubdirs createallsubdirs restartreplace
Source: "{#SourceRoot}\.venv\*"; DestDir: "{app}\.venv"; Excludes: "__pycache__\*,*.pyc"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
Type: filesandordirs; Name: "{app}\nega\__pycache__"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"
Name: "{group}\Desinstalar {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"; Tasks: desktopicon
Name: "{userstartup}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"; Tasks: autostart
Name: "{usersendto}\Nega (mÃ³vil)"; Filename: "powershell.exe"; Parameters: "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File ""{app}\scripts\al-estante.ps1"""; IconFilename: "{app}\nega.ico"; Tasks: sendto

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Abrir {#MyAppName} ahora"; Flags: nowait postinstall skipifsilent

[Code]
procedure StopRunningNega(const AppDirRaw: String);
var
  ResultCode: Integer;
  AppDir, PsCmd: String;
begin
  AppDir := AddBackslash(AppDirRaw);
  PsCmd :=
    '-NoProfile -WindowStyle Hidden -Command "' +
    '$p = ''' + AppDir + '''.ToLowerInvariant(); ' +
    'try { ' +
      '$body = (@{a=''quit''} | ConvertTo-Json -Compress); ' +
      'Invoke-RestMethod -Uri ''http://127.0.0.1:8765/api/local/action'' -Method Post -ContentType ''application/json'' -Body $body -TimeoutSec 2 | Out-Null; ' +
      'Start-Sleep -Milliseconds 900 ' +
    '} catch {}; ' +
    '$procs = @(Get-CimInstance Win32_Process -EA 0 | Where-Object { $_.ProcessId -ne $PID -and (($_.ExecutablePath -and $_.ExecutablePath.ToLowerInvariant().StartsWith($p)) -or ($_.CommandLine -and $_.CommandLine.ToLowerInvariant().Contains($p))) }); ' +
    'foreach ($pr in ($procs | Where-Object { $_.Name -notmatch ''electron'' })) { Stop-Process -Id $pr.ProcessId -Force -EA 0 }; ' +
    'Start-Sleep -Milliseconds 250; ' +
    'for ($i = 0; $i -lt 20; $i++) { ' +
      '$left = @(Get-CimInstance Win32_Process -EA 0 | Where-Object { $_.ProcessId -ne $PID -and (($_.ExecutablePath -and $_.ExecutablePath.ToLowerInvariant().StartsWith($p)) -or ($_.CommandLine -and $_.CommandLine.ToLowerInvariant().Contains($p))) }); ' +
      'if ($left.Count -eq 0) { break }; ' +
      'foreach ($pr in $left) { Stop-Process -Id $pr.ProcessId -Force -EA 0 }; ' +
      'Start-Sleep -Milliseconds 200 ' +
    '}; ' +
    'Start-Sleep -Milliseconds 300"';
  Exec('powershell.exe', PsCmd, '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function InitializeSetup(): Boolean;
begin
  StopRunningNega(ExpandConstant('{localappdata}\Programs\Nega\'));
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningNega(WizardDirValue());
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningNega(ExpandConstant('{app}'));
  Result := True;
end;

