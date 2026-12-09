# Ideas (sin implementar)

Anotadas durante el trabajo sin supervisión. Ninguna está hecha; cada una necesita tu visto bueno.

- **Gemini y los tokens de razonamiento.** `juez.py` pide `max_tokens=4096`. Si el modelo Flash gasta
  parte en «pensar», la respuesta puede llegar cortada o vacía. Hoy eso se ve como `respuesta sin ningun
  veredicto valido` en `ciclo.log`. Comprobarlo con la clave real antes de tocar nada; la salida sería
  subir el límite o pedir menos razonamiento.
- **Logs que crecen sin límite.** `ciclo.log` y `servicio_<radio>.log` solo se añaden. En meses pueden
  pesar mucho. Bastaría rotarlos al arrancar (por ejemplo, renombrar el anterior si pasa de 50 MB).
- **Reactivar un catálogo antiguo tarda una vuelta.** El servicio solo carga lo que ha sonado en los
  últimos 7 días (`INDICE_DIAS`). Con un catálogo traído de otra fecha, no silencia nada hasta que el
  ciclo vuelve a encontrar sus entradas (hasta 2 h). Podría lanzarse una vuelta corta al arrancar.
- **Web fuera del equipo (Vercel u otro).** La web tendría que poder apuntar a otro motor (`?motor=`) y el
  motor necesitaría HTTPS (`tailscale serve`). Cancelado por el usuario el 3-dic; queda aquí por si vuelve.
- **Instalador.** Un `instalar.ps1` que cree `..\.venv`, instale `requirements.txt` y compruebe ffmpeg
  dejaría el despliegue en otro equipo en dos comandos.
- **Errores del ciclo más fáciles de diagnosticar.** `ciclo_catalogo.main` solo imprime `error en la vuelta: <error>`,
  sin la línea donde ocurrió; con `traceback.print_exc()` se vería. Además, si una emisora falla, las demás
  se quedan sin esa vuelta (con una sola emisora da igual).
- **Pausa del sistema en la web.** Si el móvil pausa el audio (una llamada, quitar los auriculares), el botón
  sigue en «Parar» y hacen falta dos toques para volver a oír. Arreglarlo con un oyente de `pause` choca con
  la reconexión: el navegador también emite `pause` al cambiar `src` y justo antes de `ended` cuando se corta
  el directo. Habría que distinguir esos casos (por ejemplo, ignorar `pause` si `audio.ended` o si se está
  conectando) y probarlo en un móvil de verdad antes de darlo por bueno.
- **El reloj del servicio se adelanta tras las reconexiones internas de ffmpeg.** Con `-reconnect`,
  si la emisora cierra la conexión, ffmpeg vuelve a conectarse solo y el servicio no se entera. El reloj
  solo se ancla al lanzar ffmpeg, así que la hora de lo grabado se adelanta lo que dure cada hueco. Se
  podría quitar `-reconnect` y dejar que reconecte `directo()`, que vuelve a anclar el reloj. Hay que medir
  antes con cortes reales: cambia cuánto silencio se oye en cada corte.
