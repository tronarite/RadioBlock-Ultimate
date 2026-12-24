# Arranca RadioBlock. La primera vez instala lo que falte, descarga los modelos y compila (tarda un rato).
#
#   .\arrancar.ps1                       la SER, en http://localhost:8070
#   .\arrancar.ps1 ser cope              varias emisoras
#   .\arrancar.ps1 ser --host 0.0.0.0    para oirlo desde otros aparatos de casa
#   .\arrancar.ps1 probar audio.mp3      que silenciaria en una grabacion
#
# Si Windows no deja ejecutar scripts:  powershell -ExecutionPolicy Bypass -File .\arrancar.ps1 ser
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$gnu = 'stable-x86_64-pc-windows-gnu'
$paquetes = "$env:LOCALAPPDATA\Microsoft\WinGet\Packages"

function Install-Winget([string]$id, [string]$nombre) {
    if (-not (Get-Command winget.exe -ErrorAction SilentlyContinue)) {
        throw "Falta $nombre y no hay winget: instalalo a mano y vuelve a ejecutar arrancar.ps1."
    }
    Write-Host "Instalando $nombre (winget install $id)..."
    & winget.exe install -e --id $id --accept-source-agreements --accept-package-agreements | Out-Host
}

function Find-Ffmpeg {
    $c = Get-Command ffmpeg.exe -ErrorAction SilentlyContinue
    if ($c) { return $c.Source }
    Get-ChildItem "$paquetes\Gyan.FFmpeg*" -Recurse -Filter ffmpeg.exe -ErrorAction SilentlyContinue |
        Select-Object -First 1 -ExpandProperty FullName
}

# Carpeta de un gcc de 64 bits: el del PATH que lo sea (puede haber antes uno de 32) o el de WinLibs.
function Find-Gcc {
    $todos = @(Get-Command gcc.exe -All -ErrorAction SilentlyContinue | ForEach-Object { $_.Source })
    $todos += @(Get-ChildItem "$paquetes\BrechtSanders.WinLibs*\mingw64\bin\gcc.exe" -ErrorAction SilentlyContinue |
        ForEach-Object { $_.FullName })
    foreach ($g in $todos) {
        if ((& $g -dumpmachine) -eq 'x86_64-w64-mingw32') { return Split-Path $g }
    }
}

# Las DLL oficiales de whisper.cpp y onnxruntime las necesitan.
function Test-VisualCpp {
    foreach ($d in 'msvcp140.dll', 'msvcp140_1.dll', 'vcruntime140_1.dll', 'vcomp140.dll') {
        if (-not (Test-Path "$env:SystemRoot\System32\$d")) { return $false }
    }
    return $true
}

# rustup oficial, en la carpeta del usuario.
function Install-Rust {
    $url = 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-gnu/rustup-init.exe'
    $dir = Join-Path $env:TEMP ('rb-rustup-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $dir | Out-Null
    Write-Host "Instalando Rust ($url)..."
    foreach ($f in 'rustup-init.exe', 'rustup-init.exe.sha256') {
        $de = $url + $f.Substring('rustup-init.exe'.Length)
        & "$env:SystemRoot\System32\curl.exe" -fsSL --retry 3 -o "$dir\$f" $de
        if ($LASTEXITCODE -ne 0) { throw "No se pudo descargar $de" }
    }
    $huella = (Get-Content "$dir\rustup-init.exe.sha256" -Raw).Trim().Split()[0]
    if ((Get-FileHash "$dir\rustup-init.exe" -Algorithm SHA256).Hash -ne $huella) {
        throw 'La huella de rustup-init.exe no coincide; no se usa'
    }
    & "$dir\rustup-init.exe" -y --profile minimal --default-host x86_64-pc-windows-gnu --default-toolchain stable
    if ($LASTEXITCODE -ne 0) { throw 'No se pudo instalar Rust' }
    Remove-Item -Recurse -Force $dir
}

# 1. Lo que hace falta en el equipo (nada de esto pide administrador salvo Visual C++, que casi siempre esta).
if (-not (Test-VisualCpp)) {
    Install-Winget 'Microsoft.VCRedist.2015+.x64' 'Visual C++ Redistributable (pide permiso de administrador)'
    if (-not (Test-VisualCpp)) {
        throw 'Falta Microsoft Visual C++ Redistributable (x64): https://aka.ms/vs/17/release/vc_redist.x64.exe'
    }
}

$ffmpeg = Find-Ffmpeg
if (-not $ffmpeg) {
    Install-Winget 'Gyan.FFmpeg' 'ffmpeg'
    $ffmpeg = Find-Ffmpeg
    if (-not $ffmpeg) { throw 'No se encuentra ffmpeg. Abre otra ventana y vuelve a ejecutar arrancar.ps1.' }
}
$env:PATH = "$(Split-Path $ffmpeg);$env:PATH"

$gcc = Find-Gcc
if (-not $gcc) {
    Install-Winget 'BrechtSanders.WinLibs.POSIX.UCRT' 'el compilador de C (MinGW-w64)'
    $gcc = Find-Gcc
    if (-not $gcc) { throw 'No hay gcc de 64 bits (MinGW-w64): https://winlibs.com/ y pon su carpeta bin en el PATH.' }
}
$env:PATH = "$gcc;$env:PATH"

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:PATH = "$cargoHome\bin;$env:PATH"
if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) { Install-Rust }
$toolchain = @()
if (Get-Command rustup.exe -ErrorAction SilentlyContinue) {
    if (-not ((& rustup.exe toolchain list) -match $gnu)) {
        & rustup.exe toolchain install $gnu --profile minimal
        if ($LASTEXITCODE -ne 0) { throw "No se pudo instalar $gnu" }
    }
    $toolchain = @("+$gnu")
}

# 2. whisper.cpp, onnxruntime y los modelos (lo que ya esta no se vuelve a bajar).
$modelo = 'small'
for ($i = 0; $i -lt $args.Count; $i++) {
    if ("$($args[$i])" -match '^--modelo(=(.+))?$') { $modelo = if ($Matches[2]) { $Matches[2] } else { $args[$i + 1] } }
}
if ('base', 'small', 'small-q5_1' -notcontains $modelo) { $modelo = 'small' }
& .\preparar.ps1 -Modelo $modelo

# 3. Compilar (si no ha cambiado nada es un segundo) y arrancar.
& cargo.exe @toolchain build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$destino = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
& (Join-Path $destino 'release\radioblock.exe') @args
exit $LASTEXITCODE
