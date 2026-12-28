# Compila softcam y la app, deja todo en .\dist y registra la camara virtual.
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$commit = "35349254167528884873e41c0b7e6b1939c74d26"

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vswhere)) { throw "Faltan las Build Tools de Visual Studio." }
$msbuild = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find "MSBuild\**\Bin\MSBuild.exe" | Select-Object -First 1
if (-not $msbuild) { throw "Falta la carga de trabajo de C++ en las Build Tools." }
$version = & $vswhere -latest -products * -property installationVersion
$toolset = if ($version -like "18.*") { "v145" } else { "v143" }

$softcam = "vendor\softcam-$commit"
if (-not (Test-Path $softcam)) {
    New-Item -ItemType Directory -Force vendor | Out-Null
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest "https://github.com/tshino/softcam/archive/$commit.zip" -OutFile vendor\softcam.zip -UseBasicParsing
    Expand-Archive vendor\softcam.zip -DestinationPath vendor -Force
}

& $msbuild "$softcam\softcam.sln" /t:softcam /p:Configuration=Release /p:Platform=x64 /p:PlatformToolset=$toolset /m /v:minimal
if ($LASTEXITCODE -ne 0) { throw "Fallo la compilacion de softcam." }

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Fallo la compilacion de la app." }

$dll = Get-ChildItem $softcam -Recurse -Filter softcam.dll | Select-Object -First 1
if (-not $dll) { throw "No se encontro softcam.dll." }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\micamara.exe dist\ -Force
if (-not (Test-Path dist\softcam.dll)) { Copy-Item $dll.FullName dist\ }

$registro = Start-Process regsvr32.exe -ArgumentList "/s", "`"$PSScriptRoot\dist\softcam.dll`"" -Verb RunAs -Wait -PassThru
if ($registro.ExitCode -ne 0) { throw "No se pudo registrar la camara (codigo $($registro.ExitCode))." }
Write-Host "Listo. Ejecuta dist\micamara.exe"
