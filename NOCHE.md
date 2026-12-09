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
- Vuelta 4: **un WAV borrado o roto paraba el aprendizaje.** Hacía fallar la vuelta entera del ciclo cada 2 h,
  hasta que el clip salía de la ventana de 36 h. Ahora ese clip cuenta como silencio y el log lo avisa una vez.
  Con audio real el resultado es idéntico: mismo md5 que con el código anterior en dos horas reales.
  La prueba nueva `pruebas/prueba_audio.py` falla con el código viejo y pasa con el nuevo.
  Hoy no pasaba: en producción no hay clips y en el banco de pruebas no falta ninguno.
- Vuelta 5: **README al día.** Los dos README decían que en el PC corría un «catálogo nuevo». En realidad
  tiene el del 6-nov con el ffmpeg de asuka, y está parado desde el 3-dic. También faltaban las pruebas
  nuevas. Repetí todos los comandos de prueba del README y sus cifras coinciden.
- Vuelta 6: **la web se quedaba congelada si `estado.json` no respondía.** Sin tiempo máximo, una petición
  colgada (por ejemplo, al cambiar de wifi a datos en el móvil) dejaba de pedir las siguientes. Ahora espera
  8 s, avisa «Sin conexión» y lo vuelve a intentar. Lo comprobé en el navegador con un servidor local que
  no responde: antes seguía en «Conectando…»; ahora avisa. Con datos normales pinta igual que antes.
- Vuelta 7: **el juez perdía el lote entero si el modelo cambiaba el formato.** Pasaba con las claves
  al revés, el número entre comillas o «Anuncio» con mayúscula. Con temperatura 0 el modelo repite el
  formato, así que el juez podría no confirmar nada nunca. Ahora lee la respuesta como JSON y, si no
  puede, usa la expresión de antes. `prueba_juez` da 4 fallos con el código viejo y pasa con el nuevo.
- Vuelta 8: **un audio de entrada roto paraba la transcripción de todas las demás.** Como siempre empieza
  por la misma entrada, el juez se habría quedado sin textos nuevos para siempre. Ahora avisa y sigue, y la
  rota se reintenta en la vuelta siguiente. La prueba nueva `pruebas/prueba_transcribir.py` falla con el
  código viejo y pasa con el nuevo.
- Vuelta 9: **las reglas de silenciado aguantan.** Las probé con 30 000 casos al azar: detecciones
  solapadas, desordenadas o de duración cero. No incumplieron ni una de las propiedades que deben
  cumplirse siempre. Queda como prueba fija `pruebas/prueba_reglas.py` (5000 casos, medio segundo).
  No cambié nada en `reglas.py`.
- Vuelta 10: **si el directo se atascaba sin cerrarse, el servicio se quedaba colgado para siempre.**
  La conexión seguía abierta pero no llegaba audio: no sonaba nada y la web decía «En directo». ffmpeg no
  tiene tiempo máximo por defecto; lo comprobé con los dos ffmpeg y a los 75 s seguían bloqueados. Ahora,
  con 30 s sin audio, el servicio lo da por cortado y reconecta. La prueba nueva `pruebas/prueba_corte.py`
  usa una radio local que se atasca: falla con el código viejo y pasa con el nuevo.
- Vuelta 11: **`estado.ps1` en una instalación nueva.** Antes de la primera vuelta del ciclo no existe
  `ciclo.log`, y el script mostraba dos errores en rojo. Ahora dice «todavía no hay ciclo.log». Lo
  probé con una copia del script en una carpeta sin logs y con datos vacíos. `parar.ps1` lo revisé
  leyéndolo, sin ejecutarlo: pararía también la instalación de prueba del PC. No encontré fallos.
- Vuelta 12: **`catalogo.py` con el catálogo vacío.** `python catalogo.py scan` caía con un
  `TypeError` si la emisora todavía no tenía audio. Ahora avisa y sale, como ya hacía el ciclo. Los
  comandos `build`, `afinar` y `caducar` ya respondían bien. También probé con 20 000 casos al azar
  las funciones que deciden dónde cortar un bloque (`consenso`, `cortes_confirmados` y `pausas`): no
  hubo ningún fallo.
- Vuelta 13: **si un clip no se podía guardar, se paraba el servicio entero.** Bastaba con que el ciclo
  tuviera `modelo.db` bloqueada más de 5 s (por ejemplo, al borrar clips viejos), con que faltara la
  carpeta de clips o con que se llenara el disco. Ahora se pierde solo ese clip, se avisa en el log y
  la radio sigue sonando; si alguien borró la carpeta, se vuelve a crear. La prueba nueva
  `pruebas/prueba_grabador.py` falla en 5 comprobaciones con el código viejo y pasa con el nuevo.
- Vuelta 14: **abrir en Excel el CSV de silencios paraba el servicio.** Al acabar cada silencio, el
  servicio lo apunta en `silencios_<radio>.csv`. Si el archivo estaba abierto en Excel (Windows lo
  bloquea) o el disco lleno, el error paraba la radio. Ahora deja la línea en el log y sigue. La prueba
  nueva `pruebas/prueba_registro.py` falla con el código viejo y pasa con el nuevo. El codificador MP3
  ya se relanzaba solo si su ffmpeg moría.
- Vuelta 15: **revisión sin cambios.** Si una vuelta del ciclo falla a medias, la siguiente arranca
  limpia; que el error salga con más detalle ya estaba apuntado en IDEAS. La web solo sirve rutas fijas,
  así que no se puede pedir otro archivo del disco. Un oyente lento no frena a los demás. Que el
  servicio lea el catálogo tampoco bloquea al ciclo: la lectura tiene la base ocupada 0,1 s.
- Vuelta 16: **la búsqueda de repeticiones funciona y ahora tiene prueba.** `segments_repeat.py` no
  tenía ninguna. La prueba nueva `pruebas/prueba_repeticion.py` monta 25 minutos de audio sintético: un
  anuncio de 20 s que suena tres veces, dos minutos de silencio y un minuto de clips que faltan. Salen
  los tres anuncios y nada falso, y repetir la búsqueda no los duplica. No cambié el código.
- Vuelta 17: **la huella del audio aguanta entradas raras.** `fingerprint.py` no falla con audio
  vacío, muy corto, mudo, constante, saturado, enorme ni a otra frecuencia de muestreo. Queda como
  prueba fija `pruebas/prueba_huella.py`. Un límite que no afecta: la huella guarda los tiempos en
  16 bits y no sirve para más de unos 50 minutos de audio seguido; lo más largo que se usa son unos
  270 s. No cambié el código.
- Vuelta 18: **un «Sí» del juez podía perderse sin aviso.** Cuando el juez decía «No» a una cuña,
  todas sus copias pasaban a programa en ese momento. Si en la misma tanda había dicho «Sí» a una de
  esas copias y ese «Sí» se aplicaba después, ya no servía de nada. Con el orden contrario, la copia
  se quedaba como anuncio. Ahora primero se aplican todos los veredictos y luego se extienden los «No»
  a las copias que nadie ha juzgado. La prueba nueva `pruebas/prueba_respuestas.py` falla con el código
  viejo y pasa con el nuevo.
- Vuelta 19: **una campaña que vuelve tras más de 30 días sin sonar no se volvería a silenciar.**
  Encontrado y reproducido, pero sin arreglar: depende de una decisión tuya (ver «Bloqueado o pendiente
  de ti»). `heredar` lo revisé y está bien: si una entrada nueva se parece a la vez a un «Sí» y a un
  «No», se queda pendiente para que decida el juez.
- Vuelta 20: **dividir un bloque en sus cuñas funciona.** Lo probé con un bloque de dos cuñas que suena
  entero tres veces y cada cuña suelta dos veces: se corta justo en la pausa y quedan las dos cuñas de
  unos 15 s. Si el bloque siempre suena entero, no se divide, como debe ser. Queda como prueba fija
  `pruebas/prueba_dividir.py`. No cambié el código.

**A medias:** nada.

**Bloqueado o pendiente de ti** (no lo puedo hacer yo)
- La clave gratuita de Gemini en `modelo\data\produccion\juez.env` (`RB_JUEZ_KEY=`). Con ella habría
  que repetir la prueba a ciegas (`pruebas\juez_ciegas.py`).
- Escuchar el servicio unos días (T7-1, T10) y decidir dónde desplegarlo.
- La web en Vercel quedó cancelada a petición tuya: no se ha tocado.
- **Decidir qué pasa con una cuña caducada que vuelve a sonar** (vuelta 19). Cuando una cuña lleva
  30 días sin sonar, se marca como caducada. Si luego vuelve, el ciclo la reconoce como «ya estaba» y
  no la da de alta otra vez, así que no se vuelve a silenciar nunca. La guía dice lo contrario: que
  una caducada «no existe para nadie». Lo puedes ver con `pruebas\caducada_vuelve.py`: sin la cuña
  caducada se crea 1 entrada; con ella, 0. Con la prueba en el PC desde el 3-dic, se notaría como
  pronto a primeros de enero. No lo arreglé porque los bloques ya divididos también quedan como
  caducados, y es justo esa coincidencia la que impide que se vuelvan a crear en cada vuelta.
  Opciones:
  1. **(Recomendada)** Que `dividir` marque sus bloques (por ejemplo, `fuente='dividida'`). En
     `construir`, una caducada sin esa marca que vuelve a repetirse se reactiva como pendiente: el juez
     la vuelve a juzgar y conserva su id, su audio y su transcripción.
  2. Ignorar las caducadas en `construir` (como dice la guía) y que `dividir` compruebe que no existan
     ya los trozos. Es más sencillo, pero un bloque dividido se volvería a crear cada vez que se repite.
  3. Dejarlo así y apuntarlo como límite en la guía (§6.7).

**Sin verificar:** el juez contra el Gemini real; el servicio en directo durante días.

**Decidido por mi cuenta:** no hacer push. Esta tarea lo prohíbe, aunque normalmente todo va a `beta`.
Para integrarlo: `git merge noche/2026-12-09` estando en `beta`.
También decidí que, si el juez contradice a dos copias del mismo audio en la misma tanda, cada una se
queda con su veredicto (vuelta 18). Es lo que ya decía el comentario del código («cada veredicto vale
para su entrada») y no depende del orden. Si prefieres que gane el «No», es un cambio de una línea.

**Sin verificar (vuelta 3):** `arrancar.ps1` no se ha ejecutado de punta a punta. Si algo fallara,
arrancaría el servicio de verdad. Solo se ha probado `comun.ps1`, que es donde estaba el fallo.

**Siguiente paso:** revisar `cobertura.py` y `simular_reglas.py` (las cifras que se dan por buenas en
el README) con un catálogo pequeño hecho a mano cuyas cifras se puedan calcular de antemano.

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
| 4 | El ciclo ante fallos de disco: carpeta de datos vacía (instalación nueva), copia de `base-t0` sin audio | Carpeta vacía: la vuelta termina bien («sin audio todavía»). Sin audio: la vuelta entera fallaba por un solo WAV ausente. Arreglado en `audio.load_range` (clip ilegible = hueco, un aviso por clip). md5 de `load_range` igual que antes en 2026-11-06 08:00 y 2026-11-05 13:00. `prueba_audio` 6/6 (falla con el código viejo); `prueba_motor` correcta. Commit `7ca558b`. |
| 5 | Documentación frente al código y los datos | README raíz y `deteccion-anuncios-test/README.md`: «catálogo nuevo» y «corriendo» no eran ciertos. `data/produccion` tiene A=448, P=1611, N=8 (catálogo de después de T5, registro del 3-dic) y no hay ningún `python.exe` corriendo. Corregido; añadidas las 3 pruebas nuevas y la segunda ubicación de la clave de `juez_ciegas`. Cifras de los comandos repetidas: 33/64/3 %, 98 %, A=1807 P=9218 N=3890 y 70 %, todas iguales. Commit `ab5bc5d`. |
| 6 | Web: accesibilidad y fallos de `estado.json` | Accesibilidad sin fallos claros (botón y volumen con nombre accesible, foco visible, `lang=es`, contraste del texto suave ≈4,5:1 sobre el fondo, el mínimo AA). Fallo: `fetch` sin tiempo máximo. Arreglado con un límite de 8 s; reproducido y comprobado en el navegador con un servidor local colgado y con uno normal. La pausa del sistema queda en IDEAS (riesgo de romper la reconexión). Commit `ef3f1f3`. |
| 7 | Juez con respuestas en otro formato | Fallo: con claves al revés, `n` como texto o mayúsculas se perdía el lote. Arreglado con `leer_veredictos` (JSON primero, expresión de respaldo). `prueba_juez`: 4 fallos con el código anterior, correcta con el nuevo. Fechas de `toca()` comprobadas: las dos en UTC. Commit `6b96c64`. |
| 8 | `ia_transcribir.py` con un wav de entrada roto | Fallo: `av.error.InvalidDataError` paraba el script, y la entrada rota era siempre la primera (ordena por `n_matches`). Arreglado: try por archivo, aviso en el log, sin guardar nada (se reintenta). `prueba_transcribir`: 3 fallos antes y correcta después (modelo `small` de la caché, `HF_HUB_OFFLINE=1`). Commit `9602b3e`. |
| 9 | `reglas.py` con entradas raras | Fuzz de 30 000 casos (hasta 12 detecciones A/P/N, solapadas, desordenadas, de duración cero o negativa): 0 fallos en las 5 propiedades. Sin cambios en el código. Prueba fija `prueba_reglas.py` con semilla 1 y 5000 casos (0,5 s), que también comprueba que detecta un `planificar` roto. Commit `9c50d3e`. |
| 10 | El servicio ante cortes del directo | Medido con un servidor local que manda 4,5 s de MP3 y se calla sin cerrar: con ffmpeg 9 y 7.1 la lectura sigue bloqueada a los 75 s; con `-rw_timeout` ffmpeg reconecta solo, pero sin que el servicio vuelva a anclar el reloj. Arreglado con un hilo `vigilar` (30 s sin audio → mata ese ffmpeg → corte normal de `directo()`). `prueba_corte` falla antes (1 conexión) y pasa después (reconecta a los 10 s con el límite en 5 s); `prueba_motor` y `prueba_http` correctas. La deriva del reloj con `-reconnect` queda en IDEAS. Commit `2c773f1`. |
| 11 | `estado.ps1` y `parar.ps1` en casos límite | `estado.ps1` con una carpeta de datos vacía: correcto. Copiado a una carpeta sin `ciclo.log`: dos errores `PathNotFound` en rojo. Arreglado con `Test-Path`; comprobado sin logs y con los logs del repo, y la sintaxis de los `.ps1` sin errores. `parar.ps1` solo leído (ejecutarlo pararía la instalación de prueba de `data\produccion`): sin procesos termina con «quedan corriendo: 0», sin fallos a la vista. Commit `1532a51`. |
| 12 | `catalogo.py` en casos límite | Los 4 comandos con `RB_DATA` vacío: `build`, `afinar` y `caducar` correctos; `scan` → `TypeError` (`radio_span` devuelve None). Arreglado con aviso y salida. Fuzz de 20 000 casos de `consenso`/`cortes_confirmados` (rangos al revés, negativos, vacíos) y `pausas` (audio vacío, mudo, constante, ruido, rangos invertidos): 0 fallos; una pausa sembrada a 4 s se detecta en 4,05 s. Commit `d1f59e4`. |
| 13 | Bases bloqueadas y fallos de disco entre ciclo y servicio | El ciclo usa su propia `catalogo.db` y es el único que escribe en ella (transcripción y juez la abren en solo lectura). Pero el `Grabador` del servicio escribe en `modelo.db` con 5 s de espera (`store.conn`), y el ciclo la adjunta y borra clips en ella; cualquier excepción del grabador salía de `directo()`, que solo captura `KeyboardInterrupt`, y `arrancar.ps1` no lo vuelve a levantar. Arreglado: se captura `OSError`/`sqlite3.Error` al guardar un clip, con rollback y aviso, y `mkdir` antes de escribir. `prueba_grabador` falla 5/8 antes y pasa 8/8 después; `prueba_http`, `prueba_corte` y `prueba_motor` correctas. Commit `fe1300c`. |
| 14 | Otras excepciones del bucle del directo | `Codificador.escribir` ya capturaba `BrokenPipeError`/`OSError` y relanzaba ffmpeg (no comprobado: un fallo de `Popen` dentro de ese relanzado, si ffmpeg desapareciera del disco, seguiría saliendo; es muy improbable y no se toca). `Registro.al_cambiar` escribía el CSV sin protección, dentro de `motor.procesar()`. Reproducido con la ruta ocupada por una carpeta (`PermissionError`, como un archivo abierto en Excel). Arreglado: se captura `OSError`, se avisa con la línea y se cierra el silencio. `prueba_registro` falla 2/4 antes y pasa 4/4 después; `prueba_http`, `prueba_grabador`, `prueba_corte` y `prueba_motor` correctas. Commit `c0442ca`. |
| 15 | Ciclo que falla a medias y seguridad del HTTP | `main` captura la excepción de la vuelta y sigue; la conexión de esa vuelta se libera al salir del `except` y `ATTACH` tiene `finally: DETACH` (el traceback y el fallo por emisora ya están en IDEAS). Handler: solo rutas fijas (`/`, `/index.html`, `/icono.svg`, `/estado.json`, `/directo.mp3`), sin acceso a ficheros por ruta; cliente lento: cola de 64 que descarta lo viejo. `cargar_indice` sobre una copia de `base-t0` (1953 entradas): 4,8-6,7 s, pero la consulta solo dura 0,1 s y cierra antes de convertir huellas, así que no bloquea al ciclo (espera 5 s). Las 9 `prueba_*.py` correctas. Sin cambios en el código. |
| 16 | `segments_repeat.py` con audio raro | Leído entero. Probado con 25 min sintéticos (anuncio de 20 s en 200/700/1100 s, silencio digital de 400 a 520 s, sin clips de 850 a 910 s): 73 ventanas, 1 grupo, tramos 197,6-221,2 / 697,6-721,2 / 1097,6-1121,2 (márgenes de 2,5 y 1,5 s como dice el código); nada en el silencio ni en el hueco; segunda pasada, 0 nuevos; sin clips, «poco audio» y 0. Queda como `prueba_repeticion.py` (16 s). Sin cambios en el código. Commit `8ae2f30`. |
| 17 | `fingerprint.py` con entradas raras | Fuzz: vacío, 1/100/2000 muestras (solo el aviso de librosa por `n_fft`), silencio, constante, saturado, ×1e6, float64 e int16 sin normalizar: sin excepciones y guardar/leer idéntico. A 11025/44100/48000 Hz alinea 942/923/897 de 942; a 8000 Hz solo 42 (pierde lo de más de 4 kHz, esperado). Límite: `t & 0xFFFF` trunca los tiempos de más de 65535 frames (unos 50 min); comprobado con 52 min, nadie pasa de unos 270 s. Dentro de una ventana, con un desfase que no cae en un frame entero, sobrevive el 27 % de los hashes (notas) o el 9 % (ruido blanco, justo bajo el umbral del 10 %; no se da en la radio). `prueba_huella.py` usa el umbral real del catálogo. Sin cambios en el código. Commit `6a1737a`. |
| 18 | Veredictos sobre copias del mismo audio | `aplicar_respuestas` propagaba cada «No» al momento. Con «No» a A y «Sí» a B (copia de A) en la misma tanda: en el orden A, B → B quedaba (`lista_negra`, 1) y su «Sí» se perdía; en el orden B, A → (`activo`, 1). Arreglado: primero todos los veredictos y después `propagar_negra` de los «No», que solo toca lo no confirmado. `prueba_respuestas` (los dos órdenes; copia sin juzgar C hereda el «No»; otro audio D intacto) falla 1/8 antes y pasa 8/8 después; `prueba_juez` correcta. Decisión anotada en el resumen. Commit `8e3e73d`. |
| 19 | `heredar` y `construir` | `heredar`: solo hereda si todas las coincidencias apuntan al mismo veredicto (`vistos == {...}`); con «Sí» y «No» a la vez se queda pendiente. Correcto. `construir`: `existentes` incluye las `caducado`, y `_misma` contra una de ellas da «ya_estaban» sin reactivarla; el índice solo carga activo y lista_negra. Reproducido con audio sintético (anuncio ×3): sin caducada, nuevas=1 y 1 entrada viva; con la misma cuña caducada (misma duración), nuevas=0 y 0 vivas. Contradice la guía («no existe para nadie»), pero esa coincidencia es la que evita recrear los bloques que `dividir` da de baja como `caducado`. No arreglado: decisión del usuario con 3 opciones en el resumen. Diagnóstico `pruebas/caducada_vuelve.py`. Commit `49a917e`. |
| 20 | `afinar` y `dividir` con audio sintético | Bloque A (15 s) + pausa de 0,4 s + B (15 s), entero en 100/400/700 s, A sola en 1000/1250 y B sola en 1100/1350; la entrada es el bloque con 1 s de margen (32,4 s). `escanear`: 7 detecciones (inliers 197-317, umbral 119). `afinar`: dividido en 16,1 s → cuñas de 15,9 s (desde 99,2) y 15,8 s (desde 115,0), bloque `caducado`. Con el bloque siempre entero (×5): recortado de 32,4 a 31,9 s, sin dividir. Visto de paso: las detecciones de `escanear` extrapolan la duración entera de la entrada (B suelta en 1100 sale como 1083-1117) hasta que `afinar` las rehace; el servicio no las usa (alinea de verdad). Queda como `prueba_dividir.py` (23 s). Sin cambios en el código. Commit `722c99f`. |
