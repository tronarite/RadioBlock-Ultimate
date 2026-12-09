<#
Comun a arrancar.ps1 y estado.ps1: donde esta cada cosa en este equipo. No hay nada de un equipo concreto:
lo que no se pase como parametro se busca solo.
  -Datos   carpeta de datos (por defecto modelo\data\produccion; relativa a modelo\ o absoluta)
  -Ip      IP en la que se emite (por defecto la de Tailscale; si no hay, 127.0.0.1 = solo este equipo)
  -Ffmpeg  carpeta con ffmpeg.exe (por defecto <datos>\ffmpeg\bin si existe; si no, el del PATH, el de winget o C:\ffmpeg\bin y similares)
  -EsperaIp segundos que se espera a que Tailscale de su IP (para el arranque automatico)
#>
param([string]$Datos, [string]$Ip, [string]$Ffmpeg, [int]$EsperaIp = 0)

$modelo = $PSScriptRoot

# Python: el entorno ..\.venv (python -m venv ..\.venv; pip install -r ..\requirements.txt) o, en instalaciones antiguas, ..\..\.venv-capture
$py = @('..\.venv\Scripts\python.exe', '..\..\.venv-capture\Scripts\python.exe', '..\..\.venv\Scripts\python.exe') |
    ForEach-Object { Join-Path $modelo $_ } | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($py) { $py = (Resolve-Path $py).Path }

# Datos
if (-not $Datos) { $Datos = 'data\produccion' }
$datos = if ([System.IO.Path]::IsPathRooted($Datos)) { $Datos } else { Join-Path $modelo $Datos }

# ffmpeg: '' si ya lo encuentra servicio.py (PATH o winget); si no, una carpeta para anadir al PATH.
# Si la carpeta de datos trae su propio ffmpeg (<datos>\ffmpeg\bin), manda ese: la huella depende de la
# version de ffmpeg y el catalogo solo reconoce el audio decodificado con la misma con la que se hizo.
# PowerShell no distingue mayusculas: $Ffmpeg (el parametro) y $ffmpeg son la misma variable; se guarda antes.
$ffmpegDado = $Ffmpeg
$ffmpeg = ''
if ($ffmpegDado) {
    $ffmpeg = $ffmpegDado
    if (-not (Test-Path (Join-Path $ffmpeg 'ffmpeg.exe'))) { $faltaFfmpeg = $true }   # no usar otro sin avisar
} elseif (Test-Path (Join-Path $datos 'ffmpeg\bin\ffmpeg.exe')) {
    $ffmpeg = Join-Path $datos 'ffmpeg\bin'
} elseif (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue) -and
          -not (Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\Gyan.FFmpeg*\*\bin\ffmpeg.exe" -ErrorAction SilentlyContinue)) {
    $ffmpeg = @('C:\ffmpeg\bin', 'C:\Program Files\ffmpeg\bin', 'C:\Otros archivos de programa\ffmpeg\bin') |
        Where-Object { Test-Path (Join-Path $_ 'ffmpeg.exe') } | Select-Object -First 1
    if (-not $ffmpeg) { $ffmpeg = ''; $faltaFfmpeg = $true }
}

# IP: la de Tailscale (esperando si hace falta) o, si no hay, solo este equipo
$ip = $Ip
if (-not $ip) {
    $ts = @((Get-Command tailscale -ErrorAction SilentlyContinue).Source, 'C:\Program Files\Tailscale\tailscale.exe') |
        Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    $hasta = (Get-Date).AddSeconds($EsperaIp)
    do {
        if ($ts) { $ip = "$(& $ts ip -4 2>$null | Select-Object -First 1)".Trim() }
        if (-not $ip -and (Get-Date) -lt $hasta) { Start-Sleep -Seconds 10 }
    } while (-not $ip -and (Get-Date) -lt $hasta)
    if (-not $ip) { $ip = '127.0.0.1'; $sinTailscale = $true }
}
