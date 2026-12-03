<#
Parte de estado de RadioBlock en asuka o en el PC shinji (solo lectura): procesos y prioridad, disco, datos y logs del ciclo y del servicio.
  powershell -NoProfile -ExecutionPolicy Bypass -File estado.ps1
#>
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
$d = $datos
'equipo ' + $equipo + '; datos en ' + $d + '; emision en http://' + $ip + ':8070/'
'hora ' + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss') + '   encendido desde ' + (Get-CimInstance Win32_OperatingSystem).LastBootUpTime
Get-PSDrive C | ForEach-Object { 'disco C: libre {0:N1} GB de {1:N1} GB' -f ($_.Free / 1GB), (($_.Used + $_.Free) / 1GB) }
foreach ($s in 'clips', 'entradas', 'huecos') {
    $f = Get-ChildItem (Join-Path $d $s) -Recurse -File -ErrorAction SilentlyContinue
    '{0}: {1} archivos, {2:N2} GB' -f $s, $f.Count, (($f | Measure-Object Length -Sum).Sum / 1GB)
}
$c = Get-ChildItem (Join-Path $d 'clips\cadena_ser') -File -ErrorAction SilentlyContinue | Sort-Object Name
if ($c) { 'audio desde ' + $c[0].BaseName + ' hasta ' + $c[-1].BaseName }
'--- procesos'
Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'python.exe' -and $_.CommandLine -match 'servicio|ciclo_catalogo|capture|ia_transcribir' } | ForEach-Object {
    $q = Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue
    '{0,6} prio={1,-11} cpu={2,8:N0}s mem={3,6:N0}MB  {4}' -f $_.ProcessId, $q.PriorityClass, $q.CPU, ($q.WorkingSet64 / 1MB),
        ($_.CommandLine -replace '^.*?python\.exe"?\s+', '')
}
'--- vueltas del ciclo'
Get-Content (Join-Path $modelo 'ciclo.log') | Select-String '^=== |^vuelta terminada|^error en la vuelta' | Select-Object -Last 6
'--- ultimas lineas del ciclo'
Get-Content (Join-Path $modelo 'ciclo.log') -Tail 800 | Select-String -NotMatch '^transcrita|^  entrada [0-9]+:' | Select-Object -Last 8
foreach ($l in Get-ChildItem (Join-Path $modelo 'servicio_*.log') -ErrorAction SilentlyContinue) {   # uno por emisora
    "--- ultimas lineas de $($l.Name)"
    Get-Content $l.FullName -Tail 12
}
