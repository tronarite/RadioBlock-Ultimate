"""Pruebas del juez (juez.py) sin conexion: un servidor falso compatible con OpenAI hace de Gemini.
No usa ninguna clave real ni escribe en data/: trabaja sobre una copia temporal de data/base-t0.

  python pruebas/prueba_juez.py

Comprueba: (1) la peticion (ruta, clave, modelo por defecto) y la lectura de la respuesta, limpia, entre
texto o con palabras que no son veredictos; (2) que una respuesta sin veredictos o un error HTTP lanzan una
excepcion (el juez entonces no guarda nada); (3) de punta a punta con main(): sin clave no hace nada, con el
servidor falso guarda un veredicto por entrada, y las 'dudosa' no se vuelven a juzgar si su texto no cambio.
"""
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MODELO_DIR = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(MODELO_DIR))
import juez  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


class Falso:
    """Servidor /chat/completions. `modo` decide la respuesta: una funcion casos -> (codigo, texto)."""

    def __init__(self):
        self.peticiones = []
        self.modo = lambda casos: (200, json.dumps([{"n": c["n"], "v": "anuncio"} for c in casos]))
        falso = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                cuerpo = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                texto = cuerpo["messages"][0]["content"]
                casos = json.loads(texto.split("Casos:\n", 1)[1])
                falso.peticiones.append({"ruta": self.path, "auth": self.headers.get("Authorization"),
                                         "modelo": cuerpo.get("model"), "casos": casos})
                codigo, contenido = falso.modo(casos)
                if codigo != 200:
                    self.send_error(codigo)
                    return
                datos = json.dumps({"choices": [{"message": {"content": contenido}}]}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(datos)))
                self.end_headers()
                self.wfile.write(datos)

        self.srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.srv.server_address[1]}/v1"


def prueba_preguntar(f: Falso) -> None:
    print("1. peticion y lectura de la respuesta", flush=True)
    for k in ("RB_JUEZ_URL", "RB_JUEZ_KEY", "RB_JUEZ_MODELO", "GEMINI_API_KEY"):
        os.environ.pop(k, None)
    os.environ["RB_JUEZ_URL"] = f.url
    os.environ["GEMINI_API_KEY"] = "clave-de-prueba"
    casos = [{"n": 1, "texto": "a"}, {"n": 2, "texto": "b"}, {"n": 3, "texto": "c"}]
    res = juez.preguntar(casos)
    p = f.peticiones[-1]
    ok(p["ruta"] == "/v1/chat/completions", f"ruta {p['ruta']}")
    ok(p["auth"] == "Bearer clave-de-prueba", "la clave sale de GEMINI_API_KEY si no hay RB_JUEZ_KEY")
    ok(p["modelo"] == juez.MODELO_GEMINI, f"modelo por defecto {p['modelo']}")
    ok(res == {1: "anuncio", 2: "anuncio", 3: "anuncio"}, f"respuesta limpia -> {res}")

    os.environ["RB_JUEZ_KEY"] = "otra"
    f.modo = lambda casos: (200, 'Claro, aqui va:\n```json\n[{"n": 1, "v": "programa"}, {"n":2,"v":"dudosa"},'
                                 ' {"n": 3, "v": "quizas"}]\n```\nEspero que sirva.')
    res = juez.preguntar(casos)
    ok(f.peticiones[-1]["auth"] == "Bearer otra", "RB_JUEZ_KEY manda sobre GEMINI_API_KEY")
    ok(res == {1: "programa", 2: "dudosa"}, f"respuesta entre texto, con un veredicto desconocido -> {res}")

    for nombre, txt in (("claves al reves", '[{"v": "anuncio", "n": 1}, {"v": "programa", "n": 2}]'),
                        ("n como texto", '[{"n": "1", "v": "anuncio"}, {"n": "2", "v": "programa"}]'),
                        ("mayusculas", '[{"n": 1, "v": "Anuncio"}, {"n": 2, "v": "PROGRAMA"}]'),
                        ("con otro campo en medio", '[{"n": 1, "motivo": "marca", "v": "anuncio"}, {"n": 2, "v": "programa"}]'),
                        ("dos arrays en el texto", '[{"n":1,"v":"anuncio"},{"n":2,"v":"programa"}] y luego [nota]')):
        f.modo = lambda casos, txt=txt: (200, txt)
        try:
            res = juez.preguntar(casos)
        except Exception as e:
            res = f"lanza {type(e).__name__}"
        ok(res == {1: "anuncio", 2: "programa"}, f"{nombre} -> {res}")

    print("2. respuestas que no sirven", flush=True)
    for nombre, modo in (("sin veredictos", lambda c: (200, "No puedo ayudar con eso.")),
                         ("HTTP 429", lambda c: (429, "")), ("HTTP 500", lambda c: (500, ""))):
        f.modo = modo
        try:
            juez.preguntar(casos)
            ok(False, f"{nombre}: deberia lanzar una excepcion")
        except Exception as e:
            ok(True, f"{nombre}: lanza {type(e).__name__}")
    os.environ.pop("RB_JUEZ_KEY", None)
    os.environ.pop("GEMINI_API_KEY", None)


def correr_main(data: Path, env_extra: dict, *args) -> subprocess.CompletedProcess:
    env = {k: v for k, v in os.environ.items() if not k.startswith("RB_JUEZ") and k != "GEMINI_API_KEY"}
    env.update(env_extra)
    return subprocess.run([sys.executable, str(MODELO_DIR / "juez.py"), "--data", str(data), "--lote", "1000", *args],
                          env=env, capture_output=True, text=True, timeout=300)


def filas(data: Path) -> list:
    c = sqlite3.connect(str(data / "respuestas.db"))
    r = c.execute("SELECT id, catalog_id, resp, fuente FROM respuestas ORDER BY id").fetchall()
    c.close()
    return r


def prueba_main(f: Falso) -> None:
    print("3. de punta a punta (main) sobre una copia de data/base-t0", flush=True)
    origen = MODELO_DIR / "data" / "base-t0"
    if not (origen / "catalogo.db").exists():
        print("  [salta] no hay data/base-t0", flush=True)
        return
    tmp = Path(tempfile.mkdtemp(prefix="prueba_juez_"))
    try:
        for n in ("catalogo.db", "transcripciones.db", "respuestas.db"):
            shutil.copy(origen / n, tmp / n)
        antes = filas(tmp)

        r = correr_main(tmp, {})
        ok(r.returncode == 0 and "falta la clave de Gemini" in r.stdout, "sin clave ni URL: avisa y sale")
        ok(filas(tmp) == antes, "sin clave no guarda nada")

        f.peticiones.clear()
        f.modo = lambda casos: (200, json.dumps([{"n": c["n"], "v": "dudosa"} for c in casos]))
        r = correr_main(tmp, {"RB_JUEZ_URL": f.url, "RB_JUEZ_KEY": "x"}, "--n", "60")
        nuevas = filas(tmp)[len(antes):]
        ia = [x for x in nuevas if x[3] == "ia"]
        ok(r.returncode == 0, f"primera pasada sin error ({r.stdout.strip().splitlines()[-1] if r.stdout.strip() else r.stderr[-200:]})")
        ok(len(ia) > 0 and all(x[2] == "dudosa" for x in ia), f"guarda las dudosas del modelo ({len(ia)})")
        ok(all(x[3] in ("ia", "regla") for x in nuevas), "cada veredicto dice quien lo dio (ia o regla)")
        ok(len({x[1] for x in nuevas}) == len(nuevas), "un solo veredicto por entrada")

        hechas = {x[1] for x in nuevas}
        f.peticiones.clear()
        f.modo = lambda casos: (200, json.dumps([{"n": c["n"], "v": "anuncio"} for c in casos]))
        r = correr_main(tmp, {"RB_JUEZ_URL": f.url, "RB_JUEZ_KEY": "x"}, "--n", "60")
        otra = filas(tmp)[len(antes) + len(nuevas):]
        ok(r.returncode == 0, "segunda pasada sin error")
        ok(not ({x[1] for x in otra} & hechas), "las dudosas con el mismo texto no se vuelven a juzgar")

        f.modo = lambda casos: (500, "")
        n0 = len(filas(tmp))
        r = correr_main(tmp, {"RB_JUEZ_URL": f.url, "RB_JUEZ_KEY": "x"}, "--n", "60")
        ia_nuevas = [x for x in filas(tmp)[n0:] if x[3] == "ia"]
        ok(r.returncode == 0 and "el modelo no responde" in r.stdout, "con el modelo caido avisa y no se rompe")
        ok(not ia_nuevas, "con el modelo caido no guarda veredictos de la IA")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def main() -> None:
    f = Falso()
    prueba_preguntar(f)
    prueba_main(f)
    f.srv.shutdown()
    if FALLOS:
        print(f"prueba_juez: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_juez: correcta", flush=True)


if __name__ == "__main__":
    main()
