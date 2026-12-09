"""Pruebas del servidor HTTP de servicio.py (/, /icono.svg, /estado.json, /directo.mp3) sin radio ni ffmpeg.
No escribe en data/: el registro de silencios va a una carpeta temporal.

  python pruebas/prueba_http.py

Comprueba: (1) cada ruta responde con su tipo, estado.json lleva CORS y una ruta desconocida da 404;
(2) estado.json cuenta los silencios de hoy del CSV (que no tiene cabecera), el silencio en curso y no se
rompe con lineas rotas ni con un CSV de mas de 64 KB; (3) /directo.mp3 recibe lo que se reparte y, al
cortar el oyente, deja de contarse.
"""
import json
import shutil
import sys
import tempfile
import time
import types
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import servicio  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def pedir(base: str, ruta: str):
    try:
        with urllib.request.urlopen(base + ruta, timeout=10) as r:
            return r.status, dict(r.headers), r.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), b""


def main() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="prueba_http_"))
    try:
        hoy = time.mktime(time.localtime()[:3] + (0, 0, 0, 0, 0, -1))
        ahora = hoy + 12 * 3600   # lo que suena es de mediodia: la prueba no depende de la hora a la que se corre
        reloj = servicio.Reloj()
        reloj.anclar(0, ahora)
        registro = servicio.Registro(tmp / "silencios.csv", reloj)
        motor = types.SimpleNamespace(pos=0, mudo=False, indice=types.SimpleNamespace(
            entradas={1: (None, 30.0, "A"), 2: (None, 20.0, "A"), 3: (None, 40.0, "P")}))
        a = types.SimpleNamespace(radio="cadena_ser", retraso=60.0, bd=str(tmp / "no-existe.db"))
        reparto = servicio.AudioBroadcaster()
        estado = servicio.Estado(a, motor, registro, reparto)
        srv = servicio.servir_http("127.0.0.1", 0, reparto, estado)
        base = f"http://127.0.0.1:{srv.server_address[1]}"

        print("1. rutas", flush=True)
        for ruta, tipo in (("/", "text/html"), ("/index.html", "text/html"), ("/icono.svg", "image/svg+xml"),
                           ("/estado.json?t=1", "application/json")):
            cod, cab, cuerpo = pedir(base, ruta)
            ok(cod == 200 and cab.get("Content-Type", "").startswith(tipo) and len(cuerpo) > 0, f"{ruta} -> {cod} {tipo}")
        cod, cab, _ = pedir(base, "/estado.json")
        ok(cab.get("Access-Control-Allow-Origin") == "*", "estado.json con CORS para las otras emisoras")
        for ruta in ("/nada", "/../servicio.py", "/data/catalogo.db"):
            ok(pedir(base, ruta)[0] == 404, f"{ruta} -> 404")

        print("2. estado.json", flush=True)
        e = json.loads(pedir(base, "/estado.json")[2])
        ok(e["bloques_hoy"] == 0 and e["minutos_mudos_hoy"] == 0 and e["mudo_desde_s"] is None, "sin CSV: nada silenciado")
        ok(e["indice"] == {"A": 2, "P": 1, "N": 0}, f"indice {e['indice']}")
        ok(e["veredictos"] == [], "sin bases de respuestas: lista vacia, sin error")

        # dos silencios de hoy (60 s y 120 s) y una linea rota; el CSV no tiene cabecera
        filas = [(hoy + 60, hoy + 120, "11 12"), (hoy + 600, hoy + 720, "13")]
        with open(registro.ruta, "w", encoding="utf-8") as f:
            for x, y, ids in filas:
                f.write(f"{x:.1f},{y:.1f},{y - x:.1f},{ids}\n")
            f.write("esto,no,es,un,silencio\n")
        e = json.loads(pedir(base, "/estado.json")[2])
        ok(e["bloques_hoy"] == 2, f"los dos silencios de hoy cuentan (bloques_hoy={e['bloques_hoy']})")
        ok(e["minutos_mudos_hoy"] == 3.0, f"3 min mudos hoy (minutos_mudos_hoy={e['minutos_mudos_hoy']})")
        ok(len(e["silencios"]) == 2 and e["silencios"][0]["ids"] == "13", "lista de silencios, el mas reciente primero")

        # silencio en curso desde hace 30 s
        motor.mudo = True
        registro.ini = -30.0
        e = json.loads(pedir(base, "/estado.json")[2])
        ok(e["suena"] == "silencio" and e["mudo_desde_s"] == 30, f"silencio en curso (mudo_desde_s={e['mudo_desde_s']})")
        ok(e["bloques_hoy"] == 3 and e["minutos_mudos_hoy"] == 3.5, f"el silencio en curso cuenta ({e['bloques_hoy']}, {e['minutos_mudos_hoy']})")
        motor.mudo, registro.ini = False, None

        # CSV grande: solo se leen los ultimos 64 KB; la primera linea leida puede estar cortada
        with open(registro.ruta, "w", encoding="utf-8") as f:
            for k in range(3000):
                x = hoy - 3 * 86400 + k * 10
                f.write(f"{x:.1f},{x + 5:.1f},5.0,{k}\n")
            for x, y, ids in filas:
                f.write(f"{x:.1f},{y:.1f},{y - x:.1f},{ids}\n")
        ok(registro.ruta.stat().st_size > 65536, f"CSV de {registro.ruta.stat().st_size} bytes")
        cod, _, cuerpo = pedir(base, "/estado.json")
        e = json.loads(cuerpo) if cod == 200 else {}
        ok(cod == 200 and e.get("bloques_hoy") == 2, f"CSV grande: responde y cuenta los de hoy ({e.get('bloques_hoy')})")

        print("3. directo.mp3", flush=True)
        r = urllib.request.urlopen(base + "/directo.mp3", timeout=10)
        for _ in range(50):
            if reparto.n_clients == 1:
                break
            time.sleep(0.05)
        ok(reparto.n_clients == 1, "el oyente cuenta")
        reparto.broadcast(b"ID3" + b"x" * 997)
        ok(r.read(1000) == b"ID3" + b"x" * 997, "llega lo que se reparte")
        ok(json.loads(pedir(base, "/estado.json")[2])["oyentes"] == 1, "estado.json cuenta el oyente")
        r.close()
        for _ in range(100):   # el corte se nota al escribir el siguiente trozo
            reparto.broadcast(b"y" * 4096)
            if reparto.n_clients == 0:
                break
            time.sleep(0.05)
        ok(reparto.n_clients == 0, "al cortar, deja de contarse")
        srv.shutdown()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if FALLOS:
        print(f"prueba_http: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_http: correcta", flush=True)


if __name__ == "__main__":
    main()
