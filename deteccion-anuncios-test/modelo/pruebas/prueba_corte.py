"""Prueba de servicio.directo() con un directo que se atasca: la conexion sigue abierta pero no llega audio.
Sin radio de verdad: un servidor local emite unos segundos de MP3 y se queda callado. Necesita ffmpeg.
No escribe en data/ (sin grabar, sin HTTP, registro de silencios en una carpeta temporal).

  python pruebas/prueba_corte.py

Con el limite bajado a 5 s, en 25 s el servicio tiene que darse cuenta y reconectar al menos una vez
(sin vigilancia la lectura se queda bloqueada para siempre: ffmpeg no tiene tiempo maximo por defecto).
"""
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import types
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import servicio  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def main() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="prueba_corte_"))
    try:
        mp3 = tmp / "tono.mp3"
        subprocess.run([servicio.find_ffmpeg(), "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                        "sine=frequency=440:duration=3", "-ac", "1", "-ar", str(servicio.SR), "-c:a", "libmp3lame",
                        str(mp3)], check=True, timeout=60)
        datos = mp3.read_bytes()
        conexiones = []

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                conexiones.append(time.time())
                self.send_response(200)
                self.send_header("Content-Type", "audio/mpeg")
                self.end_headers()
                self.wfile.write(datos)
                self.wfile.flush()
                time.sleep(120)   # atascada: ni cierra ni manda nada

        srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
        srv.daemon_threads = True
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        radio = "cadena_ser"
        servicio.radios_mod.RADIOS_BY_KEY[radio] = dict(servicio.radios_mod.RADIOS_BY_KEY[radio],
                                                        url=f"http://127.0.0.1:{srv.server_address[1]}/radio")
        if hasattr(servicio, "vigilar"):
            servicio.vigilar.__defaults__ = (5,)
        a = types.SimpleNamespace(radio=radio, bd=str(tmp / "no-existe.db"), retraso=60.0, atenuar=0.0, recargar_min=999,
                                  sin_grabar=True, sin_http=True, csv=str(tmp / "silencios.csv"), host="127.0.0.1", puerto=0)
        threading.Thread(target=servicio.directo, args=(a,), daemon=True).start()
        limite = time.time() + 25
        while time.time() < limite and len(conexiones) < 2:
            time.sleep(0.5)
        ok(len(conexiones) >= 1, "se conecta al directo")
        ok(len(conexiones) >= 2, f"tras el atasco reconecta ({len(conexiones)} conexiones en "
                                 f"{(conexiones[-1] - conexiones[0]) if len(conexiones) > 1 else 0:.0f} s)")
        srv.shutdown()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if FALLOS:
        print(f"prueba_corte: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_corte: correcta", flush=True)


if __name__ == "__main__":
    main()
