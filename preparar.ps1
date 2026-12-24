# Descarga lo que RadioBlock (Rust) necesita para funcionar: whisper.cpp, onnxruntime y los modelos.
# Sin administrador; solo fuentes oficiales, con la huella SHA256 comprobada. Lo que ya esta no se vuelve a bajar.
#
#   .\preparar.ps1                      en %LOCALAPPDATA%\radioblock (o en $env:RADIOBLOCK_NATIVO)
#   .\preparar.ps1 -Modelo base         otro modelo de voz: base, small, small-q5_1
#   .\preparar.ps1 -SinCuda             no bajar las DLL de la grafica NVIDIA (~650 MB)
param(
    [ValidateSet('base', 'small', 'small-q5_1')][string]$Modelo = 'small',
    [switch]$SinCuda
)
$ErrorActionPreference = 'Stop'
$raiz = if ($env:RADIOBLOCK_NATIVO) { $env:RADIOBLOCK_NATIVO } else { Join-Path $env:LOCALAPPDATA 'radioblock' }

$whisper = 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907'    # = v1.9.6 (ver nativo/rb_whisper.c)
$e5 = 'https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78'
$voz = @{
    'base'       = '60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe'
    'small'      = '1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b'
    'small-q5_1' = 'ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb'
}

# Baja a una carpeta nueva y vacia y comprueba la huella.
function Get-Verificado([string]$url, [string]$sha256) {
    $dir = Join-Path $env:TEMP ('rb-dl-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $dir | Out-Null
    $f = Join-Path $dir ($url -split '/')[-1]
    Write-Host "Descargando $url"
    $ErrorActionPreference = 'Continue'    # curl escribe el progreso en stderr; se mira $LASTEXITCODE
    & "$env:SystemRoot\System32\curl.exe" -fL --retry 3 -o $f $url
    if ($LASTEXITCODE -ne 0) { throw "No se pudo descargar $url" }
    if ((Get-FileHash $f -Algorithm SHA256).Hash -ne $sha256) { throw "La huella de $f no coincide; no se usa" }
    return $f
}

function Install-Archivo([string]$destino, [string]$url, [string]$sha256) {
    if (Test-Path $destino) { return }
    $f = Get-Verificado $url $sha256
    New-Item -ItemType Directory -Force (Split-Path $destino) | Out-Null
    Move-Item $f $destino
    Remove-Item -Recurse -Force (Split-Path $f)
}

# Saca de un zip las DLL de su carpeta $subcarpeta. $testigo es la ultima en copiarse: si esta, esta todo.
function Install-Dlls([string]$destino, [string]$testigo, [string]$url, [string]$sha256, [string]$subcarpeta) {
    if (Test-Path (Join-Path $destino $testigo)) { return }
    $zip = Get-Verificado $url $sha256
    $fuera = Join-Path (Split-Path $zip) 'contenido'
    New-Item -ItemType Directory $fuera | Out-Null
    & "$env:SystemRoot\System32\tar.exe" -xf $zip -C $fuera
    if ($LASTEXITCODE -ne 0) { throw "No se pudo abrir $zip" }
    New-Item -ItemType Directory -Force $destino | Out-Null
    $dlls = Get-ChildItem (Join-Path $fuera $subcarpeta) -Filter *.dll
    $dlls | Where-Object Name -ne $testigo | Move-Item -Destination $destino -Force
    $dlls | Where-Object Name -eq $testigo | Move-Item -Destination $destino -Force
    Remove-Item -Recurse -Force (Split-Path $zip)
}

Install-Dlls "$raiz\whisper-cpu" 'whisper.dll' "$whisper/whisper-bin-x64.zip" `
    'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b' 'Release'
if (-not $SinCuda -and (Get-Command nvidia-smi -ErrorAction SilentlyContinue)) {
    Install-Dlls "$raiz\whisper-cuda" 'whisper.dll' "$whisper/whisper-bin-win-cuda-12.4.0-x64.zip" `
        '34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039' 'Release'
}
Install-Dlls "$raiz\onnxruntime" 'onnxruntime.dll' `
    'https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip' `
    'aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127' 'onnxruntime-win-x64-1.32.0\lib'

Install-Archivo "$raiz\modelos\ggml-$Modelo.bin" `
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-$Modelo.bin" $voz[$Modelo]
Install-Archivo "$raiz\modelos\ggml-silero-v6.2.0.bin" `
    'https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v6.2.0.bin' `
    '2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987'
Install-Archivo "$raiz\modelos\e5\tokenizer.json" "$e5/tokenizer.json" `
    '0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39'
Install-Archivo "$raiz\modelos\e5\model_quantized.onnx" "$e5/onnx/model_quantized.onnx" `
    'f80102d3f2a1229f387d3c81909990d8945513e347b0eab049f7de3c6f98c193'

# Lo que no se baja aqui: ffmpeg y las bibliotecas de Visual C++ que usan las DLL oficiales.
if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) { Write-Warning 'Falta ffmpeg: winget install Gyan.FFmpeg' }
if (-not (Test-Path "$env:SystemRoot\System32\vcomp140.dll")) {
    Write-Warning 'Falta Microsoft Visual C++ Redistributable 2015-2022 (x64): https://aka.ms/vs/17/release/vc_redist.x64.exe'
}
Write-Host "Listo: $raiz"
