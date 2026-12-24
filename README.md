# RadioBlock

La radio de siempre, con música suave en vez de anuncios. Vale para cualquier emisora que se pueda
oír por internet y aprende solo: nadie tiene que marcar nada.

## Arrancar

En Windows 10 u 11, desde la carpeta del proyecto:

```powershell
.\arrancar.ps1                          # Cadena SER, en http://localhost:8070/
.\arrancar.ps1 ser cope los40           # varias a la vez; la web deja elegir
.\arrancar.ps1 https://.../directo.mp3  # cualquier otra emisora, por su dirección
.\arrancar.ps1 ser --host 0.0.0.0       # para oírla también desde el móvil
```

Si Windows no deja ejecutar scripts:
`powershell -ExecutionPolicy Bypass -File .\arrancar.ps1 ser`.

La primera vez instala lo que falte (ffmpeg, Rust y el compilador MinGW-w64), descarga los modelos
(unos 600 MB, y otros 650 MB si hay gráfica NVIDIA) y compila, así que tarda un rato. No pide
administrador, salvo en el caso raro de que falte Microsoft Visual C++ Redistributable. Las veces
siguientes arranca al momento. Se para con Ctrl+C.

- `http://<equipo>:8070/`: la web, con el botón de escuchar.
- `http://<equipo>:8070/ser/directo.mp3`: lo mismo para VLC o una app de radio.

Emisoras con nombre propio: `ser`, `cope`, `ondacero`, `los40`, `dial` y `kiss`
(`recursos/emisoras.json`). `--host 0.0.0.0` la abre a toda la red: no hay contraseña, así que
úsalo solo en casa o dentro de una red privada.

Otras opciones: `--puerto 8070`, `--datos datos` (donde se guarda lo aprendido),
`--modelo small` (`base` es más ligero) y `--dispositivo auto|cpu|cuda`.

## Cómo funciona

La radio suena con un minuto de retraso. En ese minuto:

1. **Oye** lo que se dice (whisper.cpp, en el propio equipo).
2. **Puntúa** cada 5 segundos cuánto suena a anuncio, por el sentido del texto y no por una lista
   de marcas: por eso reconoce anuncios que nunca ha oído y sirve para otras emisoras.
3. **Recuerda**: compara el sonido con la huella de los anuncios que ya quitó.
4. **Decide** por bloques enteros, no por frases sueltas, y ajusta el corte a la pausa más cercana.
5. **Cambia** el bloque por la sintonía, que se genera por código (no hay ningún archivo de música).
6. **Aprende**: guarda la huella de lo que ha quitado. Si más tarde eso mismo suena en mitad de un
   programa, le baja la nota y acaba olvidándolo.

Si algo falla o el equipo no da abasto, la radio suena tal cual; nunca se queda muda. Y si se
pasara de 8 minutos seguidos de música, o de 25 en una hora, vuelve la radio.

No usa servicios de pago ni claves; después de la primera vez, de internet solo necesita la emisora.

## Qué hay dentro

Un solo programa en Rust.

| Archivo | Para qué |
|---|---|
| `src/motor.rs` | El motor: retraso, decisión, música y aprendizaje |
| `src/oido.rs`, `src/nativo.rs`, `nativo/` | De audio a palabras (whisper.cpp) y dónde están las DLL y los modelos |
| `src/clasificador.rs`, `recursos/pesos.npz` | De palabras a «suena a anuncio» |
| `src/huella.rs`, `src/memoria.rs` | Huella del sonido y lo aprendido (un SQLite por emisora en `datos/`) |
| `src/servidor.rs`, `src/main.rs`, `recursos/web/`, `recursos/emisoras.json` | Recibir la emisora, emitir el MP3, la página y el arranque |
| `src/probar.rs` | Pasar una grabación por el motor y ver qué quita |
| `src/entrenar.rs` | Rehacer `pesos.npz` (no hace falta para usarlo) |
| `preparar.ps1`, `arrancar.ps1` | Descargar lo que falta; compilar y arrancar |

`recursos/` se incluye dentro del ejecutable al compilar.

Las pruebas y la medida de una grabación (después de haber arrancado una vez):

```powershell
cargo test --release
.\arrancar.ps1 probar grabacion.mp3 --texto --salida limpia.mp3
```

## Qué tal lo hace

Medido el 2026-12-24 con el motor completo y sin memoria previa, comparando con anuncios marcados
leyendo la transcripción (la referencia puede tener algún fallo de unos segundos):

- **Cadena SER**, cuatro horas de una tarde: calla el 97 % del tiempo de anuncios y, por error, cerca
  de medio minuto de programa por hora. Las autopromociones de la emisora casi siempre suenan. Se
  midió con unos pesos entrenados sin esas cuatro horas; los que van en el programa sí las incluyen.
- **Otras emisoras**: solo se midieron con la versión anterior (2026-12-21, 25 minutos de noche de
  cada una). En COPE y Onda Cero calló los tres bloques, salvo algún trozo; en Dial, Kiss y LOS40
  no calló canciones, solo una promoción.
- **Coste** con dos emisoras a la vez: sin gráfica, 1,7 núcleos de CPU y 1,2 GB de memoria; con una
  NVIDIA (RTX 5060), 0,2 núcleos, 1 GB de memoria y otro tanto en la gráfica.

## Licencia

MIT (`LICENSE`); whisper.cpp tiene la suya en `nativo/LICENSE-whisper.cpp`.
