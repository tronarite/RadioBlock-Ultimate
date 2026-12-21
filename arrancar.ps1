<#
Prepara lo que falte la primera vez y arranca RadioBlock. Se para con Ctrl+C.

  .\arrancar.ps1                              # Cadena SER en http://localhost:8070/
  .\arrancar.ps1 ser cope                     # varias a la vez
  .\arrancar.ps1 ser --host 0.0.0.0           # para oirla tambien desde el movil
#>
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$py = '.venv\Scripts\python.exe'
if (-not (Test-Path $py)) { python -m venv .venv; if ($LASTEXITCODE) { exit 1 } }
$ErrorActionPreference = 'Continue'
& $py -c 'import faster_whisper, scipy, onnxruntime, tokenizers' 2>$null
if ($LASTEXITCODE) { & $py -m pip install -r requirements.txt; if ($LASTEXITCODE) { exit 1 } }
& $py -m radioblock @args
