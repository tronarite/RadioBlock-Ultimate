# deteccion-anuncios-test

Aquí está el código que reconoce y silencia los bloques de anuncios (`modelo/`), sus pruebas sin
conexión (`modelo/pruebas/`) y el plan de trabajo (`docs/GUIA_IA.md`). Qué es el producto y cómo
se opera asuka: [README raíz](../README.md).

## Estado a 26-nov-2026

Resumen de la sección 9 de la guía (registro de avance), que manda si algo no coincide.

| Tarea | Estado |
|---|---|
| T0-T5 | Hechas: banco de pruebas en el PC, vuelta del ciclo medida y aligerada, transcripción completa, juez (prueba a ciegas 88 % de los anuncios), caducidad y varias emisoras. Tras T4/T5 los confirmados tapan el 98 % del tiempo de los bloques. |
| T6 Motor | Pruebas sintéticas y velocidad pasan (3 h en 2,4 min). La comparación de 3 h reales no llega al 90 % pedido (75,7 %): el escaneo sin conexión apunta cada detección con la duración entera de la entrada aunque solo suene un trozo; del audio que coincide de verdad, el servicio deja mudo el 94 %. Se decide al escuchar (T7-1). |
| T7 Servicio | Hecho en `servicio.py` (ingesta, grabación, MP3, HTTP). En el PC: directo real, clips cada 10,000 s, recuperación tras cortar la entrada, dos oyentes a la vez y memoria estable (~191 MB en 34 min). Falta la comprobación 1: que el usuario lo escuche diez minutos. |
| T8 Autocorrección | La salud ya va en cada vuelta. La regla de conducta no se llama: degrada 79 anuncios en el catálogo de después de T4 (máximo pedido, 5); contando las promos (P) como vecinas, 0. Pendiente de decisión del usuario. |
| T9 Despliegue | Scripts de asuka preparados, sin ejecutar. Falta el permiso del usuario, arrancar asuka y la clave gratuita de Gemini. |
| T10 Escuchar | Pendiente (tres días con el usuario). |
| T11 Cierre | Pendiente. Adelantado: retirada de `backend/`, de la revisión manual y del piloto `en_vivo.py`. También `capture.py` (su `find_ffmpeg` está ya en `servicio.py`). Queda el arranque automático y el merge a `main`. |

## Lo que tiene que hacer el usuario para seguir

1. **Decidir la regla de conducta** (T8): dejarla fuera, o contar las promos como vecinas (degrada 0).
2. **Crear la clave gratuita** en Google AI Studio y ponerla él mismo en
   `deteccion-anuncios-test\modelo\data\juez.env` de asuka (guía, 6.6):
   ```
   RB_JUEZ_URL=https://generativelanguage.googleapis.com/v1beta/openai
   RB_JUEZ_KEY=
   RB_JUEZ_MODELO=gemini-3.8-flash
   ```
3. **Dar permiso para arrancar asuka** (T9). Ojo: la primera vuelta con retención de 3 días borra
   los clips antiguos de asuka (unos 53 GB; hay copia de 2 días en el PC).
4. **Escuchar**: diez minutos de la prueba con clips grabados (T7-1) y tres días de uso normal (T10).

## Archivos de `modelo/`

| Archivo | Qué hace |
|---|---|
| `servicio.py` | Un proceso por emisora: graba, reconoce, silencia con 60 s de retraso y sirve `/directo.mp3` y la página de estado. |
| `ciclo_catalogo.py` | Vuelta cada 2 h: repetición, catálogo, escaneo, afinado, herencia, transcripción, juez, caducidad, poda y salud. |
| `catalogo.py` | Catálogo: construir, escanear, afinar, heredar, caducar, podar (y `revisar_conducta`, sin llamar). |
| `reglas.py` | Reglas de silenciado (de las detecciones a los tramos mudos) y regla del reloj. |
| `juez.py` | Decide si cada entrada transcrita es anuncio (reloj + modelo de lenguaje gratuito). |
| `ia_transcribir.py` | Transcribe las entradas pendientes con faster-whisper; lo llama el ciclo. |
| `fingerprint.py` | Huella acústica tipo Shazam. |
| `segments_repeat.py` | Encuentra audio que se repite en momentos distintos. |
| `store.py` | Bases SQLite de clips y tramos. |
| `audio.py` | Lectura de audio continuo a partir de los clips. |
| `radios.py` | Emisoras: clave, nombre, URL y puerto. |
| `cobertura.py` | Mide cuánto de cada bloque tapan los anuncios confirmados. |
| `asuka_arrancar.ps1` | Arranca en asuka lo que falte (servicio por emisora y ciclo, con prioridades). |
| `asuka_estado.ps1` | Parte de estado de asuka: procesos, disco y logs. |
| `asuka_parar.ps1` | Para todo en asuka. |
| `pruebas/simular_reglas.py` | Aplica las reglas a las detecciones de un catálogo y mide el resultado. |
| `pruebas/prueba_motor.py` | Prueba el motor de `servicio.py`; con `--comparar`, frente a las reglas. |
| `pruebas/juez_ciegas.py` | Prueba a ciegas del juez contra las respuestas del 6-nov. |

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
```

El CSV de silencios se añade al final: bórralo antes de repetir la comparación. `juez_ciegas.py`
no es sin conexión: en el PC usa OmniRoute y en asuka, Gemini (`data\juez.env`).

## Datos

- Todo lo privado vive en `modelo/data/`, que git ignora (repo público: nada de audio, bases ni claves).
- `modelo/data/archivo-2026-11-06/` es la copia completa del 6-nov (bases, entradas y grabación
  del 4 al 6-nov): **solo lectura**. Se trabaja sobre copias (`data/base-t0/`, `data/despues-t4/`).
- Copia de seguridad en el repo privado `tronarite/RadioBlock-datos`.
