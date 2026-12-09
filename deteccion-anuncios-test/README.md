# deteccion-anuncios-test

Aquí está el código que reconoce y silencia los bloques de anuncios (`modelo/`), sus pruebas sin
conexión (`modelo/pruebas/`) y el plan de trabajo (`docs/GUIA_IA.md`). Qué es el producto y cómo
se opera asuka: [README raíz](../README.md).

## Estado a 3-dic-2026

Resumen de la sección 9 de la guía (registro de avance), que manda si algo no coincide.

| Tarea | Estado |
|---|---|
| T0-T5 | Hechas: banco de pruebas en el PC, vuelta del ciclo medida y aligerada, transcripción completa, juez (prueba a ciegas 88 % de los anuncios), caducidad y varias emisoras. Tras T4/T5 los confirmados tapan el 98 % del tiempo de los bloques. |
| T6 Motor | Pruebas sintéticas y velocidad pasan (3 h en 2,4 min). La comparación de 3 h reales no llega al 90 % pedido (75,7 %): el escaneo sin conexión apunta cada detección con la duración entera de la entrada aunque solo suene un trozo; del audio que coincide de verdad, el servicio deja mudo el 94 %. Se decide al escuchar (T7-1). |
| T7 Servicio | Hecho en `servicio.py` (ingesta, grabación, MP3, HTTP). En el PC: directo real, clips cada 10,000 s, recuperación tras cortar la entrada, dos oyentes a la vez y memoria estable (~191 MB en 34 min). Falta la comprobación 1: que el usuario lo escuche diez minutos. |
| T8 Autocorrección | Hecho. La salud y la regla de conducta van en cada vuelta; la conducta cuenta las promos (P) como vecinas (degrada 0 anuncios buenos en los dos catálogos de prueba; sin ellas, 79). |
| T9 Despliegue | Montado en el PC shinji el 3-dic (datos en `data\produccion\`, catálogo de después de T5 con el ffmpeg 7.1 de asuka); parado ese día a petición del usuario. El juez va con Gemini por defecto: falta que el usuario ponga la clave. asuka, más adelante y con su permiso. |
| T10 Escuchar | Pendiente (tres días con el usuario). |
| T11 Cierre | Pendiente. Adelantado: retirada de `backend/`, de la revisión manual y del piloto `en_vivo.py`. También `capture.py` (su `find_ffmpeg` está ya en `servicio.py`). Queda el arranque automático y el merge a `main`. |

## Lo que tiene que hacer el usuario para seguir

1. **Crear la clave gratuita** en Google AI Studio (https://aistudio.google.com/apikey) y ponerla
   él mismo en `deteccion-anuncios-test\modelo\data\produccion\juez.env` del PC, en la línea
   `RB_JUEZ_KEY=`. La URL y el modelo (`gemini-3.8-flash`) ya son los de por defecto.
2. **Escuchar** `http://100.78.74.20:8070/` unos días (T7-1 y T10), tras encenderlo con `modelo\arrancar.ps1`.
3. **Más adelante, asuka** (T9): permiso para arrancarla. Ojo: la primera vuelta con retención de
   3 días borra los clips antiguos de asuka (unos 53 GB; hay copia de 2 días en el PC).

## Archivos de `modelo/`

| Archivo | Qué hace |
|---|---|
| `servicio.py` | El backend: un proceso por emisora que graba, reconoce, silencia con 60 s de retraso y sirve la web, `/directo.mp3` y `/estado.json`. |
| `web/index.html` | La web para escuchar: play, volumen, aviso de anuncios silenciados, cifras del día y selector de emisoras. |
| `ciclo_catalogo.py` | Vuelta cada 2 h: repetición, catálogo, escaneo, afinado, herencia, transcripción, juez, caducidad, poda y salud. |
| `catalogo.py` | Catálogo: construir, escanear, afinar, heredar, revisar la conducta, caducar, podar. |
| `reglas.py` | Reglas de silenciado (de las detecciones a los tramos mudos) y regla del reloj. |
| `juez.py` | Decide si cada entrada transcrita es anuncio (reloj + Gemini por la API gratuita de Google). |
| `ia_transcribir.py` | Transcribe las entradas pendientes con faster-whisper; lo llama el ciclo. |
| `fingerprint.py` | Huella acústica tipo Shazam. |
| `segments_repeat.py` | Encuentra audio que se repite en momentos distintos. |
| `store.py` | Bases SQLite de clips y tramos. |
| `audio.py` | Lectura de audio continuo a partir de los clips. |
| `radios.py` | Emisoras: clave, nombre, URL y puerto. |
| `cobertura.py` | Mide cuánto de cada bloque tapan los anuncios confirmados. |
| `arrancar.ps1` | Arranca lo que falte (servicio por emisora y ciclo, con prioridades) en cualquier equipo; opciones `-Datos`, `-Ip`, `-Ffmpeg`, `-EsperaIp`. |
| `estado.ps1` | Parte de estado: procesos, disco y logs. |
| `parar.ps1` | Para todo. |
| `comun.ps1` | Lo que usan `arrancar.ps1` y `estado.ps1` para encontrar Python, ffmpeg, la IP y la carpeta de datos en cualquier equipo. |
| `pruebas/simular_reglas.py` | Aplica las reglas a las detecciones de un catálogo y mide el resultado. |
| `pruebas/prueba_motor.py` | Prueba el motor de `servicio.py`; con `--comparar`, frente a las reglas. |
| `pruebas/juez_ciegas.py` | Prueba a ciegas del juez contra las respuestas del 6-nov. |
| `pruebas/prueba_juez.py` | El juez sin conexión ni clave, con un servidor falso en lugar de Gemini. |
| `pruebas/prueba_http.py` | Las rutas HTTP del servicio y las cifras de `estado.json`. |
| `pruebas/prueba_audio.py` | La lectura de audio con clips que faltan o están rotos. |
| `pruebas/prueba_transcribir.py` | La transcripción con el audio de una entrada roto. |
| `pruebas/prueba_reglas.py` | Las reglas de silenciado con miles de casos al azar. |
| `pruebas/prueba_repeticion.py` | La búsqueda de lo que se repite, con audio sintético. |
| `pruebas/prueba_huella.py` | La huella del audio: entradas raras, guardado y alineación. |
| `pruebas/prueba_respuestas.py` | Los veredictos del juez sobre copias del mismo audio. |
| `pruebas/prueba_dividir.py` | El escaneo y la división de un bloque en sus cuñas. |
| `pruebas/prueba_corte.py` | El directo que se atasca sin cerrarse: el servicio reconecta. |
| `pruebas/prueba_grabador.py` | Un clip que no se puede guardar no tumba el directo. |
| `pruebas/prueba_registro.py` | Un silencio que no se puede apuntar en el CSV tampoco. |

Detalle de las pruebas en `modelo/pruebas/README.md`.

## Repetir las pruebas en el PC

Desde `deteccion-anuncios-test\modelo`, con el Python de `deteccion-anuncios-test\.venv`
(instalado con `..\requirements.txt`). `data\base-t0\` es el catálogo del 6-nov y `data\catalogo.db`
el de después de T5.

```
..\.venv\Scripts\python.exe reglas.py                                          # reglas: autoprueba correcta
..\.venv\Scripts\python.exe cobertura.py --bd data\base-t0\catalogo.db          # 33 % / 64 % / 3 %
..\.venv\Scripts\python.exe pruebas\simular_reglas.py --bd data\base-t0\catalogo.db --ocultar 0.5
                                                                                # A=1807 P=9218 N=3890; 70 %
..\.venv\Scripts\python.exe cobertura.py                                        # catálogo actual: 98 %
..\.venv\Scripts\python.exe pruebas\prueba_motor.py                             # pruebas sintéticas del motor
..\.venv\Scripts\python.exe servicio.py --radio cadena_ser --fuente data\clips\cadena_ser --desde 20261106_080000 --hasta 20261106_110000 --sin-http --sin-grabar --csv data\pruebas\silencios_t6.csv
..\.venv\Scripts\python.exe pruebas\prueba_motor.py --comparar data\pruebas\silencios_t6.csv
..\.venv\Scripts\python.exe pruebas\juez_ciegas.py                              # necesita modelo de lenguaje
..\.venv\Scripts\python.exe pruebas\prueba_juez.py                              # juez sin conexion
..\.venv\Scripts\python.exe pruebas\prueba_http.py                              # rutas y estado.json
..\.venv\Scripts\python.exe pruebas\prueba_audio.py                             # clips que faltan o rotos
..\.venv\Scripts\python.exe pruebas\prueba_transcribir.py                       # wav de entrada roto
..\.venv\Scripts\python.exe pruebas\prueba_reglas.py                            # reglas con casos al azar
..\.venv\Scripts\python.exe pruebas\prueba_repeticion.py                        # repeticiones en audio sintetico
..\.venv\Scripts\python.exe pruebas\prueba_huella.py                            # huella del audio
..\.venv\Scripts\python.exe pruebas\prueba_respuestas.py                        # veredictos sobre copias
..\.venv\Scripts\python.exe pruebas\prueba_dividir.py                           # dividir un bloque en sus cunas
..\.venv\Scripts\python.exe pruebas\prueba_corte.py                             # directo atascado
..\.venv\Scripts\python.exe pruebas\prueba_grabador.py                          # clip que no se puede guardar
..\.venv\Scripts\python.exe pruebas\prueba_registro.py                          # CSV de silencios bloqueado
```

El CSV de silencios se añade al final: bórralo antes de repetir la comparación. `juez_ciegas.py`
no es sin conexión: usa Gemini con la clave de `data\juez.env` o de `data\produccion\juez.env` (o cualquier API compatible con
OpenAI fijando `RB_JUEZ_URL`, `RB_JUEZ_KEY` y `RB_JUEZ_MODELO`).

## Datos

- Todo lo privado vive en `modelo/data/`, que git ignora (repo público: nada de audio, bases ni claves).
- `modelo/data/produccion/` (solo en el PC) son los datos del servicio y el ciclo que corren de
  verdad; el resto de `data/` es el banco de pruebas. Cualquier programa usa otra carpeta de datos
  si se define `RB_DATA`.
- `modelo/data/archivo-2026-11-06/` es la copia completa del 6-nov (bases, entradas y grabación
  del 4 al 6-nov): **solo lectura**. Se trabaja sobre copias (`data/base-t0/`, `data/despues-t4/`).
- Copia de seguridad en el repo privado `tronarite/RadioBlock-datos`.
