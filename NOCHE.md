# Trabajo sin supervisión (rama `noche/2026-12-09`)

## Resumen

**Hecho y comprobado**
- Vuelta 1: nueva prueba `deteccion-anuncios-test/modelo/pruebas/prueba_juez.py`. Prueba el juez sin
  conexión ni clave, con un servidor falso que hace de Gemini. Tiene 19 comprobaciones y pasan todas.
  Era la parte sin probar más delicada: el juez con Gemini nunca se ha ejecutado de verdad.
- Vuelta 2: **fallo arreglado en la web.** Se perdía el primer silencio en «bloques tapados hoy» y en
  «minutos sin anuncios hoy». El registro de silencios no tiene cabecera y `servicio.py` descartaba
  siempre su primera línea. Pasaba mientras el archivo pesara menos de 64 KB, o sea, las primeras semanas.
  Lo reproduce y lo comprueba la prueba nueva `pruebas/prueba_http.py` (22 comprobaciones, todas correctas).
- Vuelta 3: **la opción `-Ffmpeg` de `arrancar.ps1` no hacía nada.** En PowerShell `$Ffmpeg` y `$ffmpeg`
  son la misma variable y `comun.ps1` la vaciaba antes de leerla. Ahora se respeta, y si la carpeta no tiene
  `ffmpeg.exe` da error en vez de usar otro sin avisar. Además, los mensajes mandaban ejecutar un
  `instalar.ps1` que no existe; ahora dicen cómo crear el entorno.
  Lo comprobé cargando `comun.ps1` con 6 combinaciones de opciones, sin arrancar nada.

**A medias:** nada.

**Bloqueado o pendiente de ti** (no lo puedo hacer yo)
- La clave gratuita de Gemini en `modelo\data\produccion\juez.env` (`RB_JUEZ_KEY=`). Con ella habría
  que repetir la prueba a ciegas (`pruebas\juez_ciegas.py`).
- Escuchar el servicio unos días (T7-1, T10) y decidir dónde desplegarlo.
- La web en Vercel quedó cancelada a petición tuya: no se ha tocado.

**Sin verificar:** el juez contra el Gemini real; el servicio en directo durante días.

**Decidido por mi cuenta:** no hacer push. Esta tarea lo prohíbe, aunque normalmente todo va a `beta`.
Para integrarlo: `git merge noche/2026-12-09` estando en `beta`.

**Sin verificar (vuelta 3):** `arrancar.ps1` no se ha ejecutado de punta a punta. Si algo fallara,
arrancaría el servicio de verdad. Solo se ha probado `comun.ps1`, que es donde estaba el fallo.

**Siguiente paso:** revisar `ciclo_catalogo.py` ante fallos de disco o bases bloqueadas, y la
documentación (README, GUIA_IA) frente al código.

## Estado de las pruebas al empezar (9-dic)

Todas correctas, sobre los datos del banco de pruebas:
- `reglas.py`: autoprueba correcta.
- `pruebas/prueba_motor.py`: correcta.
- `cobertura.py --bd data/base-t0/catalogo.db`: mismas cifras que el registro (20/123 y 37/123 bloques).
- `py_compile` de todos los `.py`: compila.

No se ha arrancado el servicio ni el ciclo. `data/produccion` es el despliegue de prueba del PC y no se toca.

## Registro de vueltas

| Vuelta | Qué | Resultado |
|---|---|---|
| 1 | Prueba del juez sin conexión (`prueba_juez.py`) | 19/19. Cubre: ruta `/chat/completions`, clave (`RB_JUEZ_KEY` manda sobre `GEMINI_API_KEY`), modelo por defecto, respuesta limpia y entre texto, veredictos desconocidos, sin veredictos y HTTP 429/500. De punta a punta sobre una copia temporal: sin clave no hace nada, guarda un veredicto por entrada con su fuente, las `dudosa` no se repiten, y con el modelo caído avisa y no guarda. Commit `ed42939`. |
| 2 | Prueba del servidor HTTP (`prueba_http.py`) y arreglo de `Estado._silencios` | Antes del arreglo la prueba falla (`bloques_hoy=1` con 2 silencios); después pasa: 22/22. `prueba_motor` sigue correcta. Commit `c2600de`. |
| 3 | `comun.ps1` y `arrancar.ps1` con entradas raras | Fallo: `-Ffmpeg` se ignoraba siempre (choque de mayúsculas en PowerShell). Arreglado; además, error si la carpeta no tiene `ffmpeg.exe`. Mensajes de `instalar.ps1` (no existe) corregidos. Comprobado con 6 combinaciones (por defecto, datos con espacios, datos relativos, IP dada, ffmpeg inexistente y ffmpeg válido) y sin errores de sintaxis en los 4 `.ps1`. Commit `d9b474a`. |
