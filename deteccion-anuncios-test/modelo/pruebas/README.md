# Pruebas sin conexión

Comprobaciones que se ejecutan desde `modelo/` sobre datos ya guardados. Ninguna escribe en las
bases. Uso y criterio de cada una en su cabecera y en `docs/GUIA_IA.md`.

| Script | Qué comprueba |
|---|---|
| `simular_reglas.py` | Aplica las reglas de silenciado (`reglas.py`) a las detecciones de un catálogo: minutos mudos por hora, cuánto de los bloques reales sale mudo y cuánto programa conocido se silencia. `--ocultar F` mide las reglas con parte de las etiquetas escondidas. |
| `prueba_registro.py` | El `Registro` de `servicio.py` cuando no puede apuntar un silencio en el CSV (abierto en Excel, disco lleno): avisa con la línea perdida y sigue, sin tumbar el directo. |
| `prueba_grabador.py` | El `Grabador` de `servicio.py` cuando no puede guardar un clip (`modelo.db` bloqueada, carpeta borrada o imposible de crear): avisa y sigue grabando, sin tumbar el directo. Tarda unos 6 s. |
| `prueba_corte.py` | `servicio.directo()` con un directo local que se atasca (conexión abierta sin audio): tiene que darse cuenta y reconectar. Necesita ffmpeg; tarda unos 15 s. |
| `prueba_respuestas.py` | `ciclo_catalogo.aplicar_respuestas` con veredictos del juez sobre copias del mismo audio: un «No» pasa a las copias sin juzgar, pero una copia con su propio «Sí» lo conserva, en cualquier orden. |
| `prueba_dividir.py` | `catalogo.escanear` + `afinar`/`dividir` con audio sintético: un bloque de dos cuñas que también suenan sueltas se divide en la pausa en las dos cuñas; si siempre suena entero, solo se recorta. Tarda unos 25 s. |
| `prueba_huella.py` | `fingerprint.py` con audio sintético: vacío, muy corto y silencio dan huella vacía; guardar y leer la huella (formato nuevo y viejo); el mismo audio se alinea en su sitio dentro de una ventana y a 44100 Hz, con el umbral real del catálogo; audio distinto no. |
| `prueba_repeticion.py` | `segments_repeat.find_segments` con 25 min de audio sintético: un anuncio de 20 s que suena 3 veces, silencio digital y clips que faltan. Salen los 3 tramos en un grupo, sin falsos en el silencio, sin duplicar en una segunda pasada. Tarda unos 15 s. |
| `prueba_reglas.py` | `reglas.py` con 5000 casos de detecciones al azar (semilla fija): tramos ordenados y sin solapes, todo anuncio mudo, mismo resultado en cualquier orden, una P solo se silencia entre anuncios y `limitar` respeta el máximo. |
| `prueba_motor.py` | El motor de `servicio.py` con audio real: anuncios y promo intercalados, una entrada larga y, con `--comparar`, lo que silenció el servicio frente a lo que dicen las reglas. |
| `prueba_transcribir.py` | `ia_transcribir.py` con el wav de una entrada roto: las demás se transcriben igual y se avisa en el log. Necesita el modelo `small` de faster-whisper ya descargado. |
| `prueba_audio.py` | `audio.load_range` con un clip cuyo archivo falta y otro roto: no debe lanzar (perdería la vuelta del ciclo); el bueno sale tal cual y los otros como silencio, con un solo aviso por clip. |
| `prueba_http.py` | El servidor HTTP de `servicio.py` sin radio ni ffmpeg: rutas y su tipo, 404, CORS de `estado.json`, cuentas del día (silencios del CSV, silencio en curso, CSV de más de 64 KB) y `/directo.mp3` con un oyente que entra y se va. |
| `prueba_juez.py` | El juez sin conexión ni clave: un servidor falso compatible con OpenAI hace de Gemini. Petición (ruta, clave, modelo), lectura de respuestas limpias o entre texto, errores HTTP y, de punta a punta sobre una copia temporal de `data/base-t0`, que sin clave no hace nada, que las `dudosa` no se repiten y que con el modelo caído no guarda nada. |
| `juez_ciegas.py` | El juez (`juez.py`) con textos de entradas ya contestadas, sin enseñarle la respuesta; compara con la verdad del 6-nov. Necesita la clave del modelo de lenguaje. |
| `caducada_vuelve.py` | Diagnóstico, no es una prueba que pase: una cuña caducada que vuelve a sonar no se da de alta otra vez (`construir` la cuenta como «ya estaba»). Pendiente de decisión (NOCHE.md, vuelta 19). |
