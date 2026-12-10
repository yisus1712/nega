; Instalador de Nega (Inno Setup 6)
;
; Fuente unica para las dos variantes: los valores que cambian (AppId, carpeta de
; salida, nombre del ejecutable) llegan como /D desde scripts\build-setup.ps1,
; que a su vez lee scripts\packaging.json. Nega-perf.iss solo incluye este
; archivo con otros valores, para que no existan dos listas de contenido que se
; puedan desincronizar.
#define MyAppName "Nega"
#ifndef MyAppVersion
  #define MyAppVersion "1.2.0"
#endif
#ifndef MyAppId
  ; GUID del producto, SIN llaves: en [Setup] se escribe con llaves escapadas.
  ; Es el AppId historico del producto: las instalaciones existentes se
  ; actualizan en el sitio en vez de aparecer dos veces en Aplicaciones.
  #define MyAppId "8F4B2C1A-9E3D-4A7B-B6C5-1D2E3F4A5B6C"
#endif
#ifndef VariantLabel
  #define VariantLabel "Nega"
#endif
#ifndef OutputDir
  #define OutputDir "dist"
#endif
#ifndef OutputBaseName
  #define OutputBaseName "Nega-Setup"
#endif
#define MyAppPublisher "Nega"
#define MyAppExeName "Nega.exe"
#define AppIdBraced "{" + MyAppId + "}"
; raiz del proyecto: la carpeta padre de este script (funciona en cualquier equipo)
#define SourceRoot AddBackslash(SourcePath) + ".."

[Setup]
; '{{' es una llave literal en Inno; '}' se escribe tal cual.
; {{{#MyAppId}} -> Inno recibe {{8F4B...} -> AppId = {8F4B...} (el historico)
AppId={{{#MyAppId}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
VersionInfoVersion={#MyAppVersion}
VersionInfoDescription={#VariantLabel}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
; No reutilizar la carpeta de una instalacion anterior: la migracion se encarga
; de mover los datos a la carpeta nueva y de limpiar la vieja.
; No recordar las tareas de la instalación anterior: al actualizar, «Iniciar Nega con
; Windows» salía desmarcado porque se guardaba lo que se eligió una vez.
UsePreviousTasks=no
UsePreviousAppDir=no
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#SourceRoot}\{#OutputDir}
OutputBaseFilename={#OutputBaseName}
SetupIconFile={#SourceRoot}\nega.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName} {#MyAppVersion}
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=no

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear acceso directo en el Escritorio"; GroupDescription: "Accesos:"
Name: "sendto"; Description: "Añadir ""Enviar a -> Nega (móvil)"" en el Explorador"; GroupDescription: "Integración:"
Name: "autostart"; Description: "Iniciar Nega con Windows"; GroupDescription: "Inicio:"

[Files]
Source: "{#SourceRoot}\Nega.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\nega.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\LEEME.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\requirements.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceRoot}\nega\*"; DestDir: "{app}\nega"; Excludes: "__pycache__\*,*.pyc"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\web\*"; DestDir: "{app}\web"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\scripts\*"; DestDir: "{app}\scripts"; Excludes: "build-setup.ps1,build-setup-perf.ps1,Nega.iss,Nega-perf.iss,NegaLauncher.cs,prepare-runtime.ps1,packaging.json,migrate-legacy.ps1,*.cs"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\isla\*"; DestDir: "{app}\isla"; Excludes: "node_modules\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceRoot}\isla\node_modules\*"; DestDir: "{app}\isla\node_modules"; Flags: recursesubdirs createallsubdirs restartreplace
; Runtime Python autonomo: el instalador es autosuficiente (sin .venv, sin Python del sistema)
Source: "{#SourceRoot}\runtime\*"; DestDir: "{app}\runtime"; Excludes: "__pycache__\*,*.pyc"; Flags: ignoreversion recursesubdirs createallsubdirs
; App de Android: se sirve desde el PC para instalarla sin tiendas
Source: "{#SourceRoot}\android\Nega-Android.apk"; DestDir: "{app}\android"; Flags: ignoreversion
Source: "{#SourceRoot}\android\latest.json"; DestDir: "{app}\android"; Flags: ignoreversion
; La migracion se ejecuta desde {tmp}: no se instala en {app}
Source: "{#SourceRoot}\scripts\migrate-legacy.ps1"; DestDir: "{tmp}"; Flags: dontcopy

[InstallDelete]
Type: filesandordirs; Name: "{app}\nega\__pycache__"
Type: filesandordirs; Name: "{app}\.venv"
; Restos de la version anterior si la carpeta coincide (actualizacion en el sitio)
Type: filesandordirs; Name: "{app}\puente"
Type: files; Name: "{app}\Puente.exe"
Type: files; Name: "{app}\puente.ico"
Type: files; Name: "{app}\iniciar.bat"
Type: files; Name: "{app}\iniciar-con-consola.bat"
; Accesos directos del producto anterior (escritorio, inicio automatico y menu)
Type: files; Name: "{autodesktop}\Puente.lnk"
Type: files; Name: "{userstartup}\Puente.lnk"
Type: files; Name: "{group}\Puente.lnk"
Type: files; Name: "{group}\Desinstalar Puente.lnk"

[Registry]
; Inicio con Windows en la clave Run del usuario: aparece como «Nega» en el Administrador
; de tareas > Inicio > Aplicaciones de arranque (la tarea programada anterior no salía ahí).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Nega"; ValueData: """{app}\{#MyAppExeName}"" --sin-panel"; Flags: uninsdeletevalue; Tasks: autostart; Check: not IsNegaUpdate
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: binary; ValueName: "Nega"; ValueData: "02 00 00 00 00 00 00 00 00 00 00 00"; Tasks: autostart; Check: not IsNegaUpdate

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"
Name: "{group}\Desinstalar {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel"; IconFilename: "{app}\nega.ico"; Tasks: desktopicon
; (autostart se gestiona con una tarea programada, creada abajo)
Name: "{usersendto}\Nega (móvil)"; Filename: "powershell.exe"; Parameters: "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File ""{app}\scripts\al-estante.ps1"""; IconFilename: "{app}\nega.ico"; Tasks: sendto

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Abrir {#MyAppName} ahora"; Flags: nowait postinstall skipifsilent
; Actualización desde la propia app (/NEGAUPDATE=1, en silencio): Nega vuelve a abrirse sola
Filename: "{app}\{#MyAppExeName}"; Parameters: "--sin-panel --abrir-ajustes"; Flags: nowait skipifnotsilent; Check: IsNegaUpdate

[Code]
var
  MigrationRan: Boolean;

function PreviousInstallDir(): String;
var
  Value: String;
begin
  Result := '';
  if RegQueryStringValue(HKCU,
       'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppIdBraced}_is1',
       'Inno Setup: App Path', Value) then
    Result := Value;
end;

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
    { Cerrar por la API solo si el puerto lo ocupa ESTA instalacion (nunca otro Nega ajeno) }
    '$sendQuit = $false; ' +
    'try { ' +
      '$conn = Get-NetTCPConnection -LocalPort $port -State Listen -EA 0 | Select-Object -First 1; ' +
      'if ($conn) { $own = Get-Process -Id $conn.OwningProcess -EA 0; if ($own -and $own.Path -and $own.Path.ToLowerInvariant().StartsWith($p)) { $sendQuit = $true } } ' +
    '} catch {}; ' +
    'if ($sendQuit) { try { ' +
      '$body = (@{a=''quit''} | ConvertTo-Json -Compress); ' +
      'Invoke-RestMethod -Uri (''http://127.0.0.1:'' + $port + ''/api/local/action'') -Method Post -ContentType ''application/json'' -Body $body -TimeoutSec 3 | Out-Null ' +
    '} catch {} }; ' +
    'function Get-NegaProcs([bool]$includeWatchdog) { ' +
      '@(Get-CimInstance Win32_Process -EA 0 | Where-Object { ' +
        'if ($_.ProcessId -eq $PID) { return $false }; ' +
        '$exe = if ($_.ExecutablePath) { $_.ExecutablePath.ToLowerInvariant() } else { '''' }; ' +
        '$cl = if ($_.CommandLine) { $_.CommandLine.ToLowerInvariant() } else { '''' }; ' +
        'if ($exe -eq ($p + ''nega.exe'')) { return $true }; ' +
        { instalaciones antiguas: alias duro de python dentro de .venv\Scripts }
        'if ($exe -eq ($p + ''.venv\scripts\nega.exe'')) { return $true }; ' +
        'if ($exe -eq ($p + ''isla\node_modules\electron\dist\electron.exe'') -and $cl -match ''--port='') { return $true }; ' +
        'if ($exe -eq ($p + ''runtime\python.exe'') -or $exe -eq ($p + ''runtime\pythonw.exe'') -or $exe -eq ($p + ''.venv\scripts\python.exe'') -or $exe -eq ($p + ''.venv\scripts\pythonw.exe'')) { ' +
          'if ($cl -match ''-m\s+nega\.watchdog'') { return $includeWatchdog }; ' +
          { receptor de iconos de bandeja (1.3.1+): se cierra solo al morir Nega, pero no debe bloquear archivos }
          'if ($cl -match ''-m\s+nega\.traytap'') { return $true }; ' +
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

{ Migra desde una instalacion anterior: datos del usuario a la nueva, copia de
  seguridad y limpieza de los archivos del producto anterior. }
procedure RunMigration(const FromDirRaw: String);
var
  ResultCode: Integer;
  Args, Script, LogCopy, Json: String;
begin
  if MigrationRan then exit;
  MigrationRan := True;
  if FromDirRaw = '' then exit;
  if CompareText(AddBackslash(FromDirRaw), AddBackslash(ExpandConstant('{app}'))) = 0 then exit;

  ExtractTemporaryFile('migrate-legacy.ps1');
  Script := ExpandConstant('{tmp}\migrate-legacy.ps1');
  Args :=
    '-NoProfile -ExecutionPolicy Bypass -File "' + Script + '"' +
    ' -From "' + FromDirRaw + '"' +
    ' -To "' + ExpandConstant('{app}') + '"' +
    ' -Quiet';
  Log('Migracion desde: ' + FromDirRaw);
  if not Exec('powershell.exe', Args, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    MsgBox('No se pudo ejecutar la migración de datos de la versión anterior.' + #13#10 +
           'Tus datos siguen en su carpeta original: ' + FromDirRaw, mbError, MB_OK);
    exit;
  end;
  if ResultCode <> 0 then
    MsgBox('La migración de datos de la versión anterior no terminó bien.' + #13#10 +
           'Tus datos siguen en su carpeta original: ' + FromDirRaw, mbError, MB_OK);

  { Dejar rastro de la migracion dentro de la instalacion nueva }
  try
    Json := ExpandConstant('{app}\datos');
    ForceDirectories(Json);
    LogCopy := 'Migracion desde la version anterior: ' + FromDirRaw + ' -> ' + ExpandConstant('{app}') +
               ' (codigo ' + IntToStr(ResultCode) + ')' + #13#10;
    SaveStringToFile(Json + '\migracion-anterior.log', LogCopy, True);
  except
  end;
end;

function IsNegaUpdate(): Boolean;
begin
  Result := ExpandConstant('{param:negaupdate|0}') = '1';
end;

function InitializeSetup(): Boolean;
begin
  { No se para nada aquí: la instalación anterior (mismo AppId) se cierra en
    PrepareToInstall, y solo si es de este producto. Así un instalador de prueba
    o de otra copia no puede parar el Nega que el usuario tenga abierto. }
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  PrevDir, CustomDir: String;
begin
  StopRunningNega(WizardDirValue());
  { /MIGRARDE=<carpeta> permite probar la migracion con instalaciones
    temporales sin tocar el registro real. }
  CustomDir := ExpandConstant('{param:migrarde|}');
  if CustomDir <> '' then
    PrevDir := CustomDir
  else
    PrevDir := PreviousInstallDir();
  if (PrevDir <> '') and (CompareText(AddBackslash(PrevDir), AddBackslash(WizardDirValue())) <> 0) then
    StopRunningNega(PrevDir);
  RunMigration(PrevDir);
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningNega(ExpandConstant('{app}'));
  Result := True;
end;

{ Inicio con Windows: versiones anteriores usaban una tarea programada. Se borra para que
  Nega no arranque dos veces; el arranque ahora va en la clave Run (sección [Registry]). }
procedure RemoveOldLogonTask();
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/delete /tn Nega /f', '', SW_HIDE, ewWaitUntilTerminated, Code);
  DeleteFile(ExpandConstant('{userstartup}\Nega.lnk'));
end;

procedure CreateLogonTask();
var
  Xml, XmlPath, User, AppDir: String;
  Lines: TArrayOfString;
  Code: Integer;
begin
  AppDir := ExpandConstant('{app}');
  User := GetEnv('USERDOMAIN') + '\' + GetUserNameString();
  Xml :=
    '<?xml version="1.0" encoding="UTF-8"?>' + #13#10 +
    '<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">' +
    '<RegistrationInfo><Description>Nega</Description><Author>' + User + '</Author></RegistrationInfo>' +
    '<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>' + User + '</UserId></LogonTrigger></Triggers>' +
    '<Principals><Principal id="Author"><UserId>' + User + '</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>' +
    '<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>' +
    '<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>' +
    '<AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>true</StartWhenAvailable>' +
    '<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>' +
    '<IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>' +
    '<AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden>' +
    '<RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT0S</ExecutionTimeLimit>' +
    '<Priority>4</Priority></Settings>' +
    '<Actions Context="Author"><Exec><Command>' + AppDir + '\Nega.exe</Command><Arguments>--sin-panel</Arguments>' +
    '<WorkingDirectory>' + AppDir + '</WorkingDirectory></Exec></Actions></Task>';
  XmlPath := ExpandConstant('{tmp}\nega-inicio.xml');
  SetArrayLength(Lines, 1);
  Lines[0] := Xml;
  { schtasks necesita el XML en Unicode: con BOM, Inno escribe UTF-16 }
  if SaveStringToFile(XmlPath, #$FEFF + Xml, False) then
  begin
    if Exec(ExpandConstant('{sys}\schtasks.exe'), '/create /tn Nega /xml "' + XmlPath + '" /f', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
      DeleteFile(ExpandConstant('{userstartup}\Nega.lnk'));
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  { En la actualización desde la propia app no se toca: se respeta lo que el usuario eligió en Ajustes }
  if (CurStep = ssPostInstall) and (not IsNegaUpdate()) then
  begin
    DeleteFile(ExpandConstant('{userstartup}\Nega.lnk'));
    if WizardIsTaskSelected('autostart') then
      CreateLogonTask()   { arranca al iniciar sesión, antes que la clave Run }
    else
      RemoveOldLogonTask();
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
begin
  if CurUninstallStep = usUninstall then
    Exec(ExpandConstant('{sys}\schtasks.exe'), '/delete /tn Nega /f', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

