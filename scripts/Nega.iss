; Instalador de Nega (Inno Setup 6)
#define MyAppName "Nega"
; la versión la pasa build-setup.ps1 leyéndola de nega/__init__.py
#ifndef MyAppVersion
  #define MyAppVersion "1.2.0"
#endif
#define MyAppPublisher "Nega"
#define MyAppExeName "Nega.exe"
; raíz del proyecto: la carpeta padre de este script (funciona en cualquier equipo)
#define SourceRoot AddBackslash(SourcePath) + ".."
#ifndef OutputBaseName
  #define OutputBaseName "Nega-Setup"
#endif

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
OutputDir={#SourceRoot}\dist
OutputBaseFilename={#OutputBaseName}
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
Name: "autostart"; Description: "Ejecutar Nega al iniciar sesión en Windows"; GroupDescription: "Inicio:"; Flags: unchecked
Name: "sendto"; Description: "Añadir ""Enviar a -> Nega (móvil)"" en el Explorador"; GroupDescription: "Integración:"

[Files]
Source: "{#SourceRoot}\Nega.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\nega.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\LEEME.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\requirements.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\nega\*"; DestDir: "{app}\nega"; Excludes: "__pycache__\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\web\*"; DestDir: "{app}\web"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\scripts\*"; DestDir: "{app}\scripts"; Excludes: "build-setup.ps1,build-setup-perf.ps1,Nega.iss,NegaLauncher.cs,prepare-runtime.ps1,*.cs"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\isla\*"; DestDir: "{app}\isla"; Excludes: "node_modules\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\isla\node_modules\*"; DestDir: "{app}\isla\node_modules"; Flags: recursesubdirs createallsubdirs restartreplace
Source: "{#SourceRoot}\runtime\*"; DestDir: "{app}\runtime"; Excludes: "__pycache__\*,*.pyc"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
Type: filesandordirs; Name: "{app}\nega\__pycache__"
Type: filesandordirs; Name: "{app}\.venv"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"
Name: "{group}\Desinstalar {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"; Tasks: desktopicon
Name: "{userstartup}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"; Tasks: autostart
Name: "{usersendto}\Nega (móvil)"; Filename: "powershell.exe"; Parameters: "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File ""{app}\scripts\al-estante.ps1"""; IconFilename: "{app}\nega.ico"; Tasks: sendto

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Abrir {#MyAppName} ahora"; Flags: nowait postinstall skipifsilent

[Code]
procedure StopRunningNega(const AppDirRaw: String);
var
  ResultCode: Integer;
  AppDir, AppDirPs, PsCmd: String;
begin
  AppDir := AddBackslash(AppDirRaw);
  AppDirPs := AppDir;
  StringChangeEx(AppDirPs, '''', '''''', True);
  PsCmd :=
    '-NoProfile -WindowStyle Hidden -Command "' +
    '$app = ''' + AppDirPs + '''; ' +
    '$p = $app.ToLowerInvariant(); ' +
    '$port = 8765; ' +
    '$cfgPath = Join-Path $app ''datos\config.json''; ' +
    'if (Test-Path $cfgPath) { try { $cp = [int](Get-Content $cfgPath -Raw -EA 0 | ConvertFrom-Json).port; if ($cp -ge 1024 -and $cp -le 65535) { $port = $cp } } catch {} }; ' +
    'try { ' +
      '$body = (@{a=''quit''} | ConvertTo-Json -Compress); ' +
      'Invoke-RestMethod -Uri (''http://127.0.0.1:'' + $port + ''/api/local/action'') -Method Post -ContentType ''application/json'' -Body $body -TimeoutSec 3 | Out-Null ' +
    '} catch {}; ' +
    'function Get-NegaProcs([bool]$includeWatchdog) { ' +
      '@(Get-CimInstance Win32_Process -EA 0 | Where-Object { ' +
        'if ($_.ProcessId -eq $PID) { return $false }; ' +
        '$exe = if ($_.ExecutablePath) { $_.ExecutablePath.ToLowerInvariant() } else { '''' }; ' +
        '$cl = if ($_.CommandLine) { $_.CommandLine.ToLowerInvariant() } else { '''' }; ' +
        'if ($exe -eq ($p + ''nega.exe'')) { return $true }; ' +
        'if ($exe -eq ($p + ''isla\node_modules\electron\dist\electron.exe'') -and $cl -match ''--port='') { return $true }; ' +
        'if ($exe -eq ($p + ''runtime\python.exe'') -or $exe -eq ($p + ''runtime\pythonw.exe'') -or $exe -eq ($p + ''.venv\scripts\python.exe'') -or $exe -eq ($p + ''.venv\scripts\pythonw.exe'')) { ' +
          'if ($cl -match ''-m\s+nega\.watchdog'') { return $includeWatchdog }; ' +
          'if ($cl -match ''-m\s+nega(\s|$)'') { return $true }; ' +
        '}; ' +
        '$false ' +
      '}) ' +
    '}; ' +
    'for ($w = 0; $w -lt 20; $w++) { ' +
      'if (@(Get-NegaProcs $false).Count -eq 0) { break }; ' +
      'Start-Sleep -Milliseconds 200 ' +
    '}; ' +
    'foreach ($pr in (Get-NegaProcs $false)) { Stop-Process -Id $pr.ProcessId -Force -EA 0 }; ' +
    'Start-Sleep -Milliseconds 250; ' +
    '$pyR = Join-Path $app ''runtime\pythonw.exe''; ' +
    'if (-not (Test-Path $pyR)) { $pyR = Join-Path $app ''.venv\Scripts\pythonw.exe'' }; ' +
    'if (Test-Path $pyR) { try { Start-Process -FilePath $pyR -ArgumentList @(''-m'',''nega.watchdog'',''--restore-now'') -WorkingDirectory $app -WindowStyle Hidden -Wait -EA 0 } catch {} }; ' +
    'for ($i = 0; $i -lt 15; $i++) { ' +
      '$left = @(Get-NegaProcs $true); ' +
      'if ($left.Count -eq 0) { break }; ' +
      'foreach ($pr in $left) { Stop-Process -Id $pr.ProcessId -Force -EA 0 }; ' +
      'Start-Sleep -Milliseconds 200 ' +
    '}"';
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
