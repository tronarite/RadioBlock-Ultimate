# RadioBlock

La radio de siempre, con música suave en vez de anuncios. Vale para cualquier emisora que se pueda
oír por internet y aprende solo: nadie tiene que marcar nada.

## Arrancar

Hace falta Python 3.10 o posterior y ffmpeg (`winget install Gyan.FFmpeg`). En Windows:

```powershell
.\arrancar.ps1                          # Cadena SER, en http://localhost:8070/
.\arrancar.ps1 ser cope los40           # varias a la vez; la web deja elegir
.\arrancar.ps1 https://.../directo.mp3  # cualquier otra emisora, por su dirección
.\arrancar.ps1 ser --host 0.0.0.0       # para oírla también desde el móvil
```

La primera vez instala lo necesario y descarga los modelos (unos 600 MB). Se para con Ctrl+C.
En otros sistemas: `pip install -r requirements.txt` y `python -m radioblock ser`.

- `http://<equipo>:8070/`: la web, con el botón de escuchar.
- `http://<equipo>:8070/ser/directo.mp3`: lo mismo para VLC o una app de radio.

Emisoras con nombre propio: `ser`, `cope`, `ondacero`, `los40`, `dial` y `kiss`
(`radioblock/emisoras.json`). `--host 0.0.0.0` la abre a toda la red: no hay contraseña, así que
úsalo solo en casa o dentro de una red privada.

## Cómo funciona

La radio suena con un minuto de retraso. En ese minuto:

1. **Oye** lo que se dice (faster-whisper, en el propio equipo).
2. **Puntúa** cada 5 segundos cuánto suena a anuncio, por el sentido del texto y no por una lista
   de marcas: por eso reconoce anuncios que nunca ha oído y sirve para otras emisoras.
3. **Recuerda**: compara el sonido con la huella de los anuncios que ya quitó.
4. **Decide** por bloques enteros, no por frases sueltas, y ajusta el corte a la pausa más cercana.
5. **Cambia** el bloque por la sintonía, que se genera por código (no hay ningún archivo de música).
6. **Aprende**: guarda la huella de lo que ha quitado. Si más tarde eso mismo suena en mitad de un
   programa, le baja la nota y acaba olvidándolo.

Si algo falla o el equipo no da abasto, la radio suena tal cual; nunca se queda muda. Y si se
pasara de 8 minutos seguidos de música, o de 25 en una hora, vuelve la radio.

No usa servicios de pago, claves ni internet, salvo para recibir la emisora.

## Qué hay en `radioblock/`

| Archivo | Para qué |
|---|---|
| `motor.py` | El motor: retraso, decisión, música y aprendizaje |
| `oido.py` | De audio a palabras |
| `clasificador.py`, `pesos.npz` | De palabras a «suena a anuncio» |
| `huella.py`, `memoria.py` | Huella del sonido y lo aprendido (un SQLite por emisora en `datos/`) |
| `servidor.py`, `web/`, `__main__.py` | Recibir la emisora, emitir el MP3, la página y el arranque |
| `probar.py` | Pasar una grabación por el motor y ver qué quita |
| `pruebas.py` | Pruebas automáticas, medio minuto |
| `entrenar.py` | Rehacer `pesos.npz` (no hace falta para usarlo) |

```
python -m unittest radioblock.pruebas
python -m radioblock.probar grabacion.mp3 --texto --salida limpia.mp3
```

## Qué tal lo hace

Medido el 2026-12-21 con el motor completo y sin memoria previa, comparando con anuncios marcados
leyendo la transcripción (la referencia puede tener algún fallo de unos segundos):

- **Cadena SER**, cuatro horas que no se usaron para entrenar: calla el 88 % del tiempo de anuncios
  (los otros son sobre todo el principio o el final de un bloque) y, por error, cerca de 1 minuto
  de programa por hora. Las autopromociones de la emisora a veces caen y a veces no.
- **Otras emisoras** (25 minutos de noche de cada una): en COPE y Onda Cero calló los tres bloques,
  salvo algún trozo. En Dial, Kiss y LOS40 no calló canciones, solo una promoción.
- **Coste**: dos emisoras a la vez gastan un núcleo de CPU y unos 850 MB de memoria. No hace falta
  gráfica; si hay una NVIDIA, la usa (ver `requirements.txt`).

## Licencia

MIT (`LICENSE`).
