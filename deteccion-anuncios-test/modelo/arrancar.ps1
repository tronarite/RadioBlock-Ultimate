<#
Arranca (en asuka o en el PC shinji) lo que tiene que estar siempre corriendo, si no lo esta ya, y fija su prioridad:
  servicio -> normal  (uno por emisora: graba, silencia y emite; no debe perder audio)
  ciclo    -> baja    (solo usa CPU que nadie mas quiere)

  powershell -NoProfile -ExecutionPolicy Bypass -File arrancar.ps1                     # arranca lo que falte y corrige prioridades
  powershell -NoProfile -ExecutionPolicy Bypass -File arrancar.ps1 -Reiniciar          # ademas relanza el ciclo (tras un git pull)
  powershell -NoProfile -ExecutionPolicy Bypass -File arrancar.ps1 -ReiniciarServicio  # ademas relanza los servicios (corta la emision unos segundos)

El servicio sustituye a capture.py: si queda un capture.py corriendo, el servicio no se arranca
(se avisa; parar el antiguo con parar.ps1).
Los logs quedan en esta carpeta: servicio_<radio>.log (uno por emisora) y ciclo.log.
El juez necesita la clave gratuita de Gemini en <datos>\juez.env (RB_JUEZ_KEY=...); si el archivo no existe se crea vacio.
#>
param([switch]$Reiniciar, [switch]$ReiniciarServicio)

$modelo = $PSScriptRoot
# Lo unico que cambia de un equipo a otro. asuka: el servidor. shinji (el PC): pruebas, con los datos de
# produccion en data\produccion para no tocar el banco de pruebas de data\.
if (Test-Path (Join-Path $modelo '..\..\.venv-capture\Scripts\python.exe')) {
    $equipo = 'asuka'; $py = '..\..\.venv-capture\Scripts\python.exe'; $ffmpeg = 'C:\Otros archivos de programa\ffmpeg\bin'
    $ip = '100.72.42.80'; $datos = Join-Path $modelo 'data'
} else {
    $equipo = 'shinji'; $py = '..\.venv\Scripts\python.exe'; $ffmpeg = ''   # ffmpeg: el del PATH o el de winget (servicio.find_ffmpeg)
    $ip = "$(& 'C:\Program Files\Tailscale\tailscale.exe' ip -4 2>$null | Select-Object -First 1)".Trim()
    if (-not $ip) { $ip = '100.78.74.20' }   # al iniciar sesion Tailscale puede no estar listo: su IP fija
    $datos = Join-Path $modelo 'data\produccion'
}
New-Item -ItemType Directory -Force $datos | Out-Null
$envJuez = Join-Path $datos 'juez.env'
if (-not (Test-Path $envJuez)) {
    "# Clave gratuita de Google AI Studio (https://aistudio.google.com/apikey). Este archivo no va al repo.`r`nRB_JUEZ_KEY=`r`n" |
        Set-Content -Encoding ascii -NoNewline $envJuez
}
if (-not (@(Get-Content $envJuez) -match '^\s*RB_JUEZ_KEY\s*=\s*\S')) {
    "AVISO: falta la clave de Gemini en $envJuez; sin ella el juez no confirma anuncios nuevos"
}
"equipo $equipo; datos en $datos; emision en http://${ip}:8070/ (cadena_ser)"

function Servicio([string]$radio) {
    @{ script = 'servicio.py'; radio = $radio; args = "--radio $radio --host $ip"; log = "servicio_$radio.log"
       prio = 'Normal'; reiniciar = [bool]$ReiniciarServicio; excluye = 'capture.py' }
}

$tareas = @(
    (Servicio 'cadena_ser'),   # otra emisora: copia esta linea con su clave de radios.py y anade la clave a --radios del ciclo
    @{ script = 'ciclo_catalogo.py'; radio = $null; args = '--radios cadena_ser --cada 120 --horas 36 --retener-dias 3 --caducar-dias 30'; log = 'ciclo.log'
       prio = 'Idle'; reiniciar = [bool]$Reiniciar; excluye = $null }
)
$codigo = @{ Normal = 32; Idle = 64; BelowNormal = 16384 }   # Win32_ProcessStartup.PriorityClass

# cmd y python de un script; con $radio, solo los de '--radio <radio>' (no casa con --radios ni con otra clave que empiece igual)
function Procesos([string]$script, [string]$radio) {
    $patron = [regex]::Escape($script)
    if ($radio) { $patron += '.*--radio\s+' + [regex]::Escape($radio) + '(?=[\s"]|$)' }
    @(Get-CimInstance Win32_Process | Where-Object {
        $_.Name -in 'cmd.exe', 'python.exe' -and $_.CommandLine -match $patron -and $_.ProcessId -ne $PID })
}

foreach ($t in $tareas) {
    $nombre = if ($t.radio) { "$($t.script) --radio $($t.radio)" } else { $t.script }
    $ps = Procesos $t.script $t.radio
    $bloqueado = $false
    if ($t.excluye -and (Procesos $t.excluye).Count) {   # no pueden correr los dos sobre la misma emisora
        $bloqueado = $true
        "AVISO: $($t.excluye) esta corriendo; $nombre no se arranca ni se relanza. Paralo antes con parar.ps1."
    }
    if ($ps.Count -and $t.reiniciar -and -not $bloqueado) {
        $ps | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Seconds 3
        "${nombre}: parado para relanzarlo"
        $ps = @()
    }
    if (-not $ps.Count -and -not $bloqueado) {
        $ruta = if ($ffmpeg) { "set `"PATH=$ffmpeg;%PATH%`" && " } else { '' }
        $cmd = "cmd /c cd /d `"$modelo`" && $ruta" + "set `"RB_DATA=$datos`" && $py -u $($t.script) $($t.args) >> $($t.log) 2>&1"
        $si = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{ PriorityClass = [uint32]$codigo[$t.prio] }
        $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
            CommandLine = $cmd; CurrentDirectory = $modelo; ProcessStartupInformation = $si }
        "${nombre}: arrancado (pid $($r.ProcessId), resultado $($r.ReturnValue))"
        Start-Sleep -Seconds 5
    }
    foreach ($p in Procesos $t.script $t.radio) {   # corrige tambien lo que ya corria
        $g = Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue
        if ($g -and "$($g.PriorityClass)" -ne $t.prio) {
            try { $g.PriorityClass = $t.prio } catch { "  no se pudo cambiar la prioridad de $($p.ProcessId): $_" }
        }
    }
    $ahora = @(Procesos $t.script $t.radio | ForEach-Object { "$((Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).PriorityClass)" })
    "{0}: {1} procesos ({2})" -f $nombre, $ahora.Count, (($ahora | Sort-Object -Unique) -join ', ')
}
