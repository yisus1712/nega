# Compila la app de Android (Nega-Android.apk) sin Gradle.
#
# Solo usa las herramientas del SDK: aapt2, javac, d8, zipalign y apksigner.
# La app es una ventana que carga la web que sirve el PC, así que los cambios de
# la web llegan solos y el APK casi nunca hay que volver a compilarlo.
#
#   .\scripts\build-android.ps1                       -> android\Nega-Android.apk
#   .\scripts\build-android.ps1 -VersionCode 2 -VersionName 1.0.1
#
# Requiere: JDK 17 en %LOCALAPPDATA%\Android\jdk17 y el SDK en %LOCALAPPDATA%\Android\Sdk
# (platforms;android-34 y build-tools;34.0.0). La clave de firma vive en datos\ y
# no se sube al repositorio: sin ella no se pueden publicar actualizaciones.
[CmdletBinding()]
param(
  [int]$VersionCode = 0,
  [string]$VersionName = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$android = Join-Path $root "android"
$work = Join-Path $root "dist\android-build"
$out = Join-Path $android "Nega-Android.apk"

function Fail($msg) { throw "ANDROID: $msg" }

if (-not $VersionCode -or -not $VersionName) {
  $verFile = Join-Path $android "version.json"
  if (Test-Path $verFile) {
    $v = Get-Content $verFile -Raw | ConvertFrom-Json
    if (-not $VersionCode) { $VersionCode = [int]$v.versionCode }
    if (-not $VersionName) { $VersionName = [string]$v.versionName }
  }
  if (-not $VersionCode) { $VersionCode = 1 }
  if (-not $VersionName) { $VersionName = "1.0.0" }
}

# ---------------------------------------------------------------- herramientas
$sdk = $env:ANDROID_SDK_ROOT
if (-not $sdk) { $sdk = $env:ANDROID_HOME }
if (-not $sdk) { $sdk = Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$bt = Join-Path $sdk "build-tools\34.0.0"
$androidJar = Join-Path $sdk "platforms\android-34\android.jar"
if (-not (Test-Path $androidJar)) { Fail "falta $androidJar (instala platforms;android-34)" }
foreach ($tool in @("aapt2.exe", "aapt.exe", "zipalign.exe", "apksigner.bat", "d8.bat")) {
  if (-not (Test-Path (Join-Path $bt $tool))) { Fail "falta $tool en $bt" }
}

$jdk = Get-ChildItem (Join-Path $env:LOCALAPPDATA "Android\jdk17") -Directory -EA 0 |
  Where-Object { Test-Path (Join-Path $_.FullName "bin\javac.exe") } |
  Sort-Object Name -Descending | Select-Object -First 1
if (-not $jdk) { Fail "falta el JDK 17 en %LOCALAPPDATA%\Android\jdk17" }
$javac = Join-Path $jdk.FullName "bin\javac.exe"
$jarTool = Join-Path $jdk.FullName "bin\jar.exe"
$keytool = Join-Path $jdk.FullName "bin\keytool.exe"
$env:JAVA_HOME = $jdk.FullName

Write-Host "== Nega para Android $VersionName ($VersionCode) =="

# ---------------------------------------------------------------- firma
$dataDir = Join-Path $root "datos"
$ks = Join-Path $dataDir "nega-android.jks"
$passFile = Join-Path $dataDir "nega-android.pass"
if (-not (Test-Path $ks) -or -not (Test-Path $passFile)) {
  New-Item -ItemType Directory -Force -Path $dataDir | Out-Null
  $chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".ToCharArray()
  $pass = -join (1..28 | ForEach-Object { $chars[(Get-Random -Maximum $chars.Length)] })
  Set-Content -Path $passFile -Value $pass -NoNewline -Encoding ascii
  Write-Host "  creando clave de firma en datos\nega-android.jks (no se sube)"
  & $keytool -genkeypair -keystore $ks -storepass $pass -keypass $pass -alias nega `
    -keyalg RSA -keysize 2048 -validity 10000 `
    -dname "CN=Nega, O=Nega, C=ES" | Out-Null
  if ($LASTEXITCODE -ne 0) { Fail "keytool fallo" }
}
$pass = (Get-Content $passFile -Raw).Trim()

# ---------------------------------------------------------------- recursos
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force -Path $work | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $work "gen") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $work "classes") | Out-Null

Write-Host "  compilando recursos"
& (Join-Path $bt "aapt2.exe") compile --dir (Join-Path $android "res") -o (Join-Path $work "res.zip")
if ($LASTEXITCODE -ne 0) { Fail "aapt2 compile fallo" }

$baseApk = Join-Path $work "base.apk"
& (Join-Path $bt "aapt2.exe") link -o $baseApk `
  -I $androidJar `
  --manifest (Join-Path $android "AndroidManifest.xml") `
  -R (Join-Path $work "res.zip") `
  --java (Join-Path $work "gen") `
  --min-sdk-version 24 --target-sdk-version 34 `
  --version-code $VersionCode --version-name $VersionName `
  --auto-add-overlay
if ($LASTEXITCODE -ne 0) { Fail "aapt2 link fallo" }

# ---------------------------------------------------------------- java
Write-Host "  compilando Java"
$sources = @(Get-ChildItem (Join-Path $android "src") -Recurse -Filter *.java | ForEach-Object { $_.FullName })
$sources += @(Get-ChildItem (Join-Path $work "gen") -Recurse -Filter *.java | ForEach-Object { $_.FullName })
& $javac -encoding UTF-8 -source 17 -target 17 -nowarn `
  -classpath $androidJar -d (Join-Path $work "classes") @sources
if ($LASTEXITCODE -ne 0) { Fail "javac fallo" }

$classesJar = Join-Path $work "classes.jar"
Push-Location (Join-Path $work "classes")
try {
  & $jarTool cf $classesJar .
  if ($LASTEXITCODE -ne 0) { Fail "jar fallo" }
} finally { Pop-Location }

New-Item -ItemType Directory -Force -Path (Join-Path $work "dex") | Out-Null
& (Join-Path $bt "d8.bat") --lib $androidJar --min-api 24 --output (Join-Path $work "dex") $classesJar
if ($LASTEXITCODE -ne 0) { Fail "d8 fallo" }
if (-not (Test-Path (Join-Path $work "dex\classes.dex"))) { Fail "d8 no genero classes.dex" }

# ---------------------------------------------------------------- empaquetar
Write-Host "  empaquetando y firmando"
$unsigned = Join-Path $work "unsigned.apk"
Copy-Item $baseApk $unsigned -Force
Push-Location (Join-Path $work "dex")
try {
  & (Join-Path $bt "aapt.exe") add $unsigned classes.dex | Out-Null
  if ($LASTEXITCODE -ne 0) { Fail "aapt add fallo" }
} finally { Pop-Location }

$aligned = Join-Path $work "aligned.apk"
& (Join-Path $bt "zipalign.exe") -f 4 $unsigned $aligned
if ($LASTEXITCODE -ne 0) { Fail "zipalign fallo" }

& (Join-Path $bt "apksigner.bat") sign --ks $ks --ks-key-alias nega `
  --ks-pass "pass:$pass" --key-pass "pass:$pass" `
  --out $out $aligned
if ($LASTEXITCODE -ne 0) { Fail "apksigner fallo" }

& (Join-Path $bt "apksigner.bat") verify $out | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "la firma no verifica" }

# ---------------------------------------------------------------- datos de versión
$h = Get-FileHash $out -Algorithm SHA256
$size = (Get-Item $out).Length
$meta = [ordered]@{
  versionCode = $VersionCode
  versionName = $VersionName
  sha256      = $h.Hash.ToLower()
  size        = $size
  builtAt     = (Get-Date -Format o)
}
# Sin BOM: el servidor y la app leen este JSON tal cual
$json = $meta | ConvertTo-Json -Depth 3
$utf8 = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $android "latest.json"), $json, $utf8)
[System.IO.File]::WriteAllText((Join-Path $android "version.json"), $json, $utf8)

Write-Host ("Listo: {0} ({1:N1} MB) SHA256={2}" -f $out, ($size / 1MB), $h.Hash.ToLower())
